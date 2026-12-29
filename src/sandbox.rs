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
