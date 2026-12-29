//! One new memory, fuel counter and empty linker per untrusted input.
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::sync::OnceLock;
use wasmi::{Config, Engine, Linker, Module, Store, StoreLimitsBuilder};

pub const INPUT: usize = 4 * 1024 * 1024;
const OUTPUT: usize = 6 * 1024 * 1024;
const FUEL: u64 = 450_000_000;
const WASM: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/reader.wasm"));

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct Letter {
    pub subject: String,
    pub from: String,
    pub to: String,
    pub date: String,
    pub body: String,
    pub html: bool,
    pub attachments: Vec<Attachment>,
    pub calendar: String,
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from_addr: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reply_to: Option<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub cc: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub in_reply_to: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub references: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub blocks: Vec<Block>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub links: Vec<Link>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub previews: Vec<Preview>,
}

// Ranges address UTF-8 bytes in the decoded body. The desktop validates
// boundaries before handing text to the native layout engine.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Block {
    pub start: usize,
    pub end: usize,
    pub style: Style,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Style {
    Heading,
    Subheading,
    Quote,
    Code,
    Strong,
    Emphasis,
    Destination,
    Cell,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Link {
    pub label: usize,
    pub start: usize,
    pub end: usize,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Preview {
    pub part: usize,
    pub text: String,
}

impl Letter {
    /// Keep the field order, names and omissions of the 0.1.5 mailbox key.
    /// Presentation metadata can change without creating another local copy.
    pub fn identity_bytes(&self, account: &str) -> Vec<u8> {
        #[derive(Serialize)]
        struct Identity<'a> {
            subject: &'a str,
            from: &'a str,
            to: &'a str,
            date: &'a str,
            body: &'a str,
            html: bool,
            attachments: &'a [Attachment],
            calendar: &'a str,
            id: &'a str,
            #[serde(skip_serializing_if = "Option::is_none")]
            from_addr: Option<&'a str>,
            #[serde(skip_serializing_if = "Option::is_none")]
            reply_to: Option<&'a str>,
            #[serde(skip_serializing_if = "str::is_empty")]
            cc: &'a str,
        }
        let fields = Identity {
            subject: &self.subject,
            from: &self.from,
            to: &self.to,
            date: &self.date,
            body: &self.body,
            html: self.html,
            attachments: &self.attachments,
            calendar: &self.calendar,
            id: &self.id,
            from_addr: self.from_addr.as_deref(),
            reply_to: self.reply_to.as_deref(),
            cc: &self.cc,
        };
        serde_json::to_vec(&(account, fields)).expect("serializable letter")
    }

    fn validate_preview(&self) -> Result<()> {
        ensure!(
            self.blocks.len() <= 1024 && self.links.len() <= 64 && self.previews.len() <= 8,
            "Too many preview elements"
        );
        let mut last = 0;
        for b in &self.blocks {
            ensure!(
                last <= b.start && b.start < b.end && self.body.get(b.start..b.end).is_some(),
                "Invalid text styling"
            );
            last = b.end;
        }
        last = 0;
        for l in &self.links {
            ensure!(
                last <= l.label
                    && l.label <= l.start
                    && l.start < l.end
                    && l.end - l.start <= 2048
                    && self.body.is_char_boundary(l.label)
                    && self.body.get(l.start..l.end).is_some(),
                "Invalid link annotation"
            );
            last = l.end;
        }
        let mut total = 0;
        for p in &self.previews {
            ensure!(
                p.text.len() <= 12 * 1024
                    && self
                        .attachments
                        .get(p.part)
                        .is_some_and(
                            |a| a.mime.eq_ignore_ascii_case("text/plain") && a.size <= 12 * 1024
                        ),
                "Invalid text attachment preview"
            );
            total += p.text.len();
        }
        ensure!(total <= 32 * 1024, "Too much attachment preview text");
        ensure!(
            self.references.len() <= 32
                && self
                    .references
                    .iter()
                    .chain([&self.in_reply_to])
                    .all(|id| id.len() <= 512
                        && id
                            .bytes()
                            .all(|b| b.is_ascii_graphic() && b != b'<' && b != b'>')),
            "Invalid conversation identifiers"
        );
        Ok(())
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Attachment {
    pub name: String,
    pub mime: String,
    pub size: u64,
}

pub struct Reader {
    engine: Engine,
    module: Module,
}
impl Reader {
    fn new(bytes: &[u8]) -> Result<Self> {
        let mut config = Config::default();
        config.consume_fuel(true);
        let engine = Engine::new(&config);
        let module = Module::new(&engine, bytes)?;
        ensure!(
            module.imports().next().is_none(),
            "Reader tried to request host access"
        );
        Ok(Self { engine, module })
    }
    fn run(&self, input: &[u8], fuel: u64) -> Result<Vec<Letter>> {
        ensure!(
            !input.is_empty() && input.len() <= INPUT,
            "Choose a non-empty message or mailbox up to 4 MiB"
        );
        let limit = StoreLimitsBuilder::new()
            .memory_size(64 * 1024 * 1024)
            .instances(1)
            .memories(1)
            .tables(2)
            .trap_on_grow_failure(true)
            .build();
        let mut store = Store::new(&self.engine, limit);
        store.limiter(|s| s);
        store.set_fuel(fuel)?;
        let instance = Linker::new(&self.engine).instantiate_and_start(&mut store, &self.module)?;
        let memory = instance
            .get_memory(&store, "memory")
            .context("Reader memory unavailable")?;
        let len = input.len() as u32;
        let ptr = instance
            .get_typed_func::<u32, u32>(&store, "allocate")?
            .call(&mut store, len)?;
        ensure!(ptr != 0, "Reader could not allocate input");
        memory.write(&mut store, ptr as usize, input)?;
        let result = instance
            .get_typed_func::<(u32, u32), u64>(&store, "decode")?
            .call(&mut store, (ptr, len))?;
        let size = result as u32 as usize;
        ensure!(
            (1..=OUTPUT).contains(&size),
            "Message exceeded the safe reader limit"
        );
        let mut out = vec![0u8; size];
        memory.read(&store, (result >> 32) as usize, &mut out)?;
        if out.first() == Some(&b'"') {
            let reason: String = serde_json::from_slice(&out)?;
            anyhow::bail!(
                "{}",
                reason
                    .chars()
                    .filter(|x| !x.is_control())
                    .take(140)
                    .collect::<String>()
            )
        }
        let rows: Vec<Letter> = serde_json::from_slice(&out)?;
        ensure!(
            !rows.is_empty() && rows.len() <= 256,
            "Invalid mailbox size"
        );
        for r in &rows {
            r.validate_preview()?;
            ensure!(
                r.attachments.len() <= 128 && r.calendar.len() <= 256 * 1024,
                "Too many parts"
            );
        }
        Ok(rows)
    }
}
pub fn parse(input: &[u8]) -> Result<Vec<Letter>> {
    static MODULE: OnceLock<Result<Reader, String>> = OnceLock::new();
    let r = MODULE
        .get_or_init(|| Reader::new(WASM).map_err(|e| e.to_string()))
        .as_ref()
        .map_err(|_| anyhow::anyhow!("Isolated reader unavailable"))?;
    r.run(input, FUEL)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preview_additions_preserve_previous_mailbox_identity() {
        let d = Letter {
            subject: "Hello".into(),
            from_addr: Some("example@example.test".into()),
            reply_to: Some("reply@example.test".into()),
            cc: "cc@example.test".into(),
            body: "Grön".into(),
            ..Default::default()
        };
        let expected = serde_json::to_vec(&("local", &d)).unwrap();
        let mut with_metadata = d;
        with_metadata.references.push("a@example.test".into());
        with_metadata.in_reply_to = "b@example.test".into();
        with_metadata.blocks.push(Block {
            start: 0,
            end: 5,
            style: Style::Strong,
        });
        assert_eq!(expected, with_metadata.identity_bytes("local"));
        let legacy = serde_json::to_vec(&("", &Letter::default())).unwrap();
        assert_eq!(legacy, Letter::default().identity_bytes(""));
    }

    #[test]
    fn reject_invalid_annotation_ranges_and_mislabeled_previews() {
        let mut d = Letter {
            body: "💚 test".into(),
            ..Default::default()
        };
        d.blocks.push(Block {
            start: 1,
            end: 4,
            style: Style::Quote,
        });
        assert!(d.validate_preview().is_err());
        d.blocks[0].start = 0;
        assert!(d.validate_preview().is_ok());
        d.links.push(Link {
            label: 0,
            start: 7,
            end: usize::MAX,
        });
        assert!(d.validate_preview().is_err());
        d.links.clear();
        d.previews.push(Preview {
            part: 0,
            text: "hello".into(),
        });
        assert!(d.validate_preview().is_err());
        d.attachments.push(Attachment {
            name: "sample".into(),
            mime: "text/html".into(),
            size: 5,
        });
        assert!(d.validate_preview().is_err());
        d.attachments[0].mime = "text/plain".into();
        assert!(d.validate_preview().is_ok());
    }

    #[test]
    fn rich_ranges_and_plain_files_cross_the_embedded_boundary() {
        let msg = parse("Subject: Field notes\r\nIn-Reply-To: <first@example.test>\r\nReferences: <first@example.test>\r\nContent-Type: multipart/mixed; boundary=a\r\n\r\n\
            --a\r\nContent-Type: text/html; charset=utf-8\r\n\r\n<h1>Hej ö!</h1>\
            <a href='https://real.example.test/next'>https://other.example.test/</a>\r\n\
            --a\r\nContent-Type: text/plain\r\nContent-Disposition: attachment; filename=demo.txt\r\n\r\nNotes\r\n--a--\r\n".as_bytes()).unwrap();
        let d = &msg[0];
        assert_eq!(d.in_reply_to, "first@example.test");
        assert_eq!(d.references, ["first@example.test"]);
        assert_eq!(d.blocks[0].style, Style::Heading);
        assert_eq!(
            &d.body[d.links[0].start..d.links[0].end],
            "https://real.example.test/next"
        );
        assert_eq!(d.previews[0].text, "Notes");
    }
    const EX:&[u8]=b"From: Tester <t@example.invalid>\r\nSubject: Welcome\r\nContent-Type: text/html; charset=utf-8\r\n\r\n<p>Hello</p><script>bad()</script><img src='https://tracker.invalid/px'>";
    #[test]
    fn no_imports_and_inert() {
        let msgs = parse(EX).unwrap();
        assert_eq!(msgs[0].subject, "Welcome");
        assert!(msgs[0].body.contains("Hello"));
        assert!(!msgs[0].body.contains("bad()"));
        assert!(!msgs[0].body.contains("tracker.invalid"));
    }
    #[test]
    fn bound_and_recover() {
        let r = Reader::new(WASM).unwrap();
        assert!(r.run(EX, 1).is_err());
        assert!(r.run(&vec![1; INPUT + 1], FUEL).is_err());
        assert!(parse(&[]).is_err());
        assert_eq!(parse(EX).unwrap().len(), 1);
    }
    #[test]
    fn reject_capabilities() {
        assert!(Reader::new(br#"(module (import "env" "open" (func)))"#).is_err());
    }
    #[test]
    fn cap_memory() {
        let r = Reader::new(br#"(module (memory (export "memory") 1060))"#).unwrap();
        assert!(r.run(EX, FUEL).unwrap_err().to_string().contains("memory"));
    }
    #[test]
    fn separate_inputs() {
        let _ = parse(EX).unwrap();
        assert!(
            !parse(b"Subject: Two\r\n\r\nPrivate").unwrap()[0]
                .body
                .contains("Hello")
        );
    }
}
