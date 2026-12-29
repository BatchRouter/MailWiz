#![deny(unsafe_code)]

//! Isolated, one-shot message decoding. The host owns the lifetime of the instance.
mod html;

use mail_parser::{
    Address, AddressList, Header, HeaderName, Message, MessageParser, MessagePart, PartFlags,
    PartKind, mailbox::mbox,
};
use serde::Serialize;
use std::io::{self, Write};

const MAX_INPUT: usize = 4 * 1024 * 1024;
const MAX_OUTPUT: usize = 6 * 1024 * 1024;
const MAX_MESSAGES: usize = 256;
const MAX_ATTACHMENTS: usize = 128;
const MAX_CALENDAR: usize = 256 * 1024;
type Result<T> = std::result::Result<T, &'static str>;

#[derive(Serialize, Default, Debug)]
struct Letter {
    subject: String,
    from: String,
    from_addr: Option<String>,
    reply_to: Option<String>,
    to: String,
    cc: String,
    date: String,
    body: String,
    html: bool,
    attachments: Vec<Attachment>,
    calendar: String,
    id: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    in_reply_to: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    references: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    blocks: Vec<html::Block>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    links: Vec<html::Link>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    previews: Vec<Preview>,
}

#[derive(Serialize, Debug)]
struct Preview {
    part: usize,
    text: String,
}

#[derive(Serialize, Debug)]
struct Attachment {
    name: String,
    mime: String,
    size: u64,
}

// Hide directional formatting that can reverse filename extensions or domains.
// Keep ordinary RTL characters and the joiners used in natural language and emoji.
fn visible(c: char) -> bool {
    !c.is_control()
        && !matches!(c, '\u{61c}' | '\u{200b}' | '\u{200e}' | '\u{200f}'
        | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{feff}')
}

fn line(value: &str, chars: usize) -> String {
    value
        .chars()
        .filter(|&c| visible(c))
        .take(chars)
        .collect::<String>()
        .trim()
        .to_string()
}

fn addresses(list: Option<AddressList<'_>>) -> String {
    let Some(list) = list else {
        return String::new();
    };
    let mut fields = Vec::new();
    for mailbox in list.mailboxes().take(32) {
        let address = line(mailbox.address().unwrap_or_default(), 320);
        let name = line(mailbox.name().unwrap_or_default(), 160).replace(['<', '>'], "");
        if !address.is_empty() {
            if name.is_empty() {
                fields.push(address);
            } else {
                fields.push(format!("{name} <{address}>"));
            }
        }
    }
    fields.join(", ")
}

// Distinguish an absent Reply-To (fall back to From) from a header requiring
// manual entry. A permissive parser may repair or discard damaged input.
fn recipient(msg: &Message<'_>, name: HeaderName<'_>) -> Option<String> {
    let mut headers = msg.headers().all(name);
    let header = headers.next()?;
    let address = if headers.next().is_none() {
        single_address(header)
    } else {
        None
    };
    Some(address.unwrap_or_default().to_owned())
}

fn single_address(header: Header<'_>) -> Option<&str> {
    let list = header.value().as_address()?;
    let mut entries = list.iter();
    let (Some(Address::Mailbox(mailbox)), None) = (entries.next(), entries.next()) else {
        return None;
    };
    let address = mailbox.address()?;
    let (local, domain) = address.split_once('@')?;
    if address.len() > 254
        || local.len() > 64
        || local.split('.').any(str::is_empty)
        || !local.bytes().all(|b| b.is_ascii_graphic())
        || local.contains([',', ';', '<', '>', '"', '(', ')', '\\', ':', '[', ']'])
        || domain.split('.').any(|label| {
            !(1..=63).contains(&label.len())
                || label.starts_with('-')
                || label.ends_with('-')
                || !label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
    {
        return None;
    }

    // Match the exact mailbox bytes before any display filtering or truncation.
    // Unusual syntax remains readable and requires explicit recipient selection.
    let raw = std::str::from_utf8(header.raw_value()).ok()?.trim_ascii();
    if raw == address {
        return Some(address);
    }
    let (label, enclosed) = raw.strip_suffix('>')?.split_once('<')?;
    if enclosed != address || label.contains(['>', '@', ';', ':']) {
        return None;
    }
    let label = label.trim_ascii();
    let quoted = label.starts_with('"') && label.ends_with('"') && label.matches('"').count() == 2;
    if !quoted && label.contains([',', '"']) {
        return None;
    }
    Some(address)
}

fn attachment(part: MessagePart<'_>) -> Attachment {
    let mime = part
        .content_type()
        .and_then(|kind| {
            Some(format!(
                "{}/{}",
                line(kind.ctype(), 80),
                line(kind.subtype()?, 80)
            ))
        })
        .unwrap_or_else(|| "application/octet-stream".into());
    let name = line(part.attachment_name().unwrap_or_default(), 255).replace(['/', '\\', ':'], "_");
    Attachment {
        name: if matches!(name.as_str(), "" | "." | "..") {
            "Attachment".into()
        } else {
            name
        },
        mime,
        size: part.decoded_len() as u64,
    }
}

// Only allow short, explicitly declared plain text. A text declaration on
// a program or an HTML file still produces inert, selectable characters.
fn files(msg: &Message<'_>) -> (Vec<Attachment>, Vec<Preview>) {
    let mut budget = 32 * 1024;
    let mut previews = Vec::new();
    let mut attachments = Vec::new();
    for (part, file) in msg.attachments().enumerate() {
        let info = attachment(file);
        if previews.len() < 8
            && file.is_content_type("text", "plain")
            && (1..=12 * 1024).contains(&info.size)
            && let Some(decoded) = file.text()
            && decoded.len() <= budget.min(12 * 1024)
        {
            let text: String = decoded
                .chars()
                .filter(|&c| visible(c) || matches!(c, '\n' | '\t'))
                .collect();
            if !text.trim().is_empty() {
                budget -= text.len();
                previews.push(Preview { part, text });
            }
        }
        attachments.push(info);
    }
    (attachments, previews)
}

// These fields are hints for grouping within an account. Do not repair,
// truncate or use a header as an authorization or mailbox identifier.
fn thread_id(value: &str) -> bool {
    value.len() <= 512
        && value
            .bytes()
            .all(|b| b.is_ascii_graphic() && b != b'<' && b != b'>')
        && value.split_once('@').is_some_and(|(local, host)| {
            !local.is_empty() && !host.is_empty() && !host.contains('@')
        })
}

fn display_body(msg: &Message<'_>) -> Result<Letter> {
    // mail-parser mirrors a missing alternative into the other list. Inspect
    // the actual MIME type before choosing the preview path.
    for want_html in [false, true] {
        let mut letter = Letter::default();
        for part in msg
            .text_body()
            .chain(msg.html_body().filter(|p| !p.in_text_body()))
        {
            if part.is_attachment() || part.is_content_type("text", "calendar") {
                continue;
            }
            if matches!(part.kind(), PartKind::Html) != want_html {
                continue;
            }
            let Some(text) = part.text() else { continue };
            if want_html {
                html::extract(&text, &mut letter)?;
                continue;
            }
            let text: String = text
                .replace("\r\n", "\n")
                .replace('\r', "\n")
                .chars()
                .filter(|&c| visible(c) || matches!(c, '\n' | '\t'))
                .collect();
            let body = &mut letter.body;
            let preview = text.trim_matches('\n');
            if preview.trim().is_empty() {
                continue;
            }
            if !body.is_empty() {
                body.push_str("\n\n");
            }
            if body.len() + preview.len() > MAX_OUTPUT {
                return Err("The decoded message is too large to display.");
            }
            body.push_str(preview);
        }
        if !letter.body.is_empty() {
            letter.html = want_html;
            return Ok(letter);
        }
    }
    Ok(Letter::default())
}

fn read(parser: &MessageParser, raw: &[u8]) -> Result<Letter> {
    let msg = parser
        .parse(raw)
        .ok_or("Expected an email with message headers.")?;
    if !msg.headers().iter().any(|header| !header.name().is_other()) {
        return Err("Missing message headers.");
    }
    if msg.parts().any(|part| {
        part.flags().intersects(
            PartFlags::LIMIT_REACHED | PartFlags::NESTING_LIMIT | PartFlags::HEADER_LIMIT,
        )
    }) {
        return Err("This message exceeds the header or MIME complexity limits.");
    }
    if msg.attachments().len() > MAX_ATTACHMENTS {
        return Err("A message can have at most 128 attachments.");
    }
    let displayed = display_body(&msg)?;
    let (attachments, previews) = files(&msg);
    // Calendar text stays inert until the user reviews the event. Never act
    // on a nested forwarded message's invitation as the sender's own.
    let mut calendar = String::new();
    for part in msg.root().parts() {
        if part.is_content_type("text", "calendar")
            || part.is_content_type("application", "ics")
            || part
                .attachment_name()
                .is_some_and(|n| n.to_ascii_lowercase().ends_with(".ics"))
        {
            if part.decoded_len() > MAX_CALENDAR {
                return Err("Calendar data exceeds 256 KiB.");
            }
            let raw = match part.text() {
                Some(text) => text.into_owned(),
                None => String::from_utf8_lossy(&part.decoded()).into_owned(),
            };
            // Charset conversion and lossy UTF-8 replacement can expand the part.
            if raw.len() > MAX_CALENDAR {
                return Err("Calendar data exceeds 256 KiB.");
            }
            if raw
                .trim_start_matches(['\u{feff}', ' ', '\r', '\n', '\t'])
                .get(..15)
                .is_some_and(|p| p.eq_ignore_ascii_case("BEGIN:VCALENDAR"))
            {
                calendar = raw;
                break;
            }
        }
    }
    Ok(Letter {
        subject: line(msg.subject().unwrap_or_default(), 1024),
        from: addresses(msg.from()),
        from_addr: Some(recipient(&msg, HeaderName::From).unwrap_or_default()),
        reply_to: recipient(&msg, HeaderName::ReplyTo),
        to: addresses(msg.to()),
        cc: addresses(msg.cc()),
        date: msg
            .date()
            .filter(|date| date.is_valid())
            .map(|date| date.to_rfc3339())
            .unwrap_or_default(),
        id: line(msg.message_id().unwrap_or_default(), 512),
        in_reply_to: msg
            .in_reply_to()
            .filter(|ids| ids.len() == 1)
            .and_then(|ids| ids.first())
            .filter(|id| thread_id(id))
            .unwrap_or_default()
            .to_owned(),
        references: msg
            .references()
            .map(|ids| {
                ids.iter()
                    .skip(ids.len().saturating_sub(32))
                    .filter(|id| thread_id(id))
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default(),
        calendar,
        attachments,
        previews,
        ..displayed
    })
}

struct Output(Vec<u8>);

impl Write for Output {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if self.0.len() + buf.len() > MAX_OUTPUT {
            return Err(io::ErrorKind::FileTooLarge.into());
        }
        self.0.extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

// Apple Mail stores the decimal byte count on the first line and a property
// list after the RFC message. The plist is outside the trusted input slice.
fn message_bytes(input: &[u8]) -> Result<&[u8]> {
    if input.starts_with(b"!BDN") {
        return Err(
            "Outlook PST/OST archive detected. Export messages to EML or mbox before opening.",
        );
    }
    if input.starts_with(b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1") {
        return Err(
            "Outlook MSG or another compound file detected. Export the message to EML first.",
        );
    }
    if !input[0].is_ascii_digit() {
        return Ok(input);
    }
    // A numeric extension field name is a legal RFC 5322 header.
    let prefix = &input[..input.len().min(32)];
    if prefix
        .iter()
        .take_while(|&&b| b != b'\n')
        .any(|&b| b == b':')
    {
        return Ok(input);
    }
    let end = prefix
        .iter()
        .position(|&b| b == b'\n')
        .ok_or("Malformed Apple Mail length line.")?;
    let field = prefix[..end].trim_ascii();
    if field.is_empty() || !field.iter().all(u8::is_ascii_digit) {
        return Err("Expected a decimal Apple Mail message length.");
    }
    let size = std::str::from_utf8(field)
        .ok()
        .and_then(|s| s.parse::<usize>().ok())
        .filter(|&n| n > 0 && n <= MAX_INPUT)
        .ok_or("Invalid Apple Mail message size.")?;
    input[end + 1..]
        .get(..size)
        .ok_or("This Apple Mail message is truncated.")
}

fn validate_headers(raw: &[u8]) -> Result<()> {
    for (i, line) in raw.split(|&v| v == b'\n').enumerate() {
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        if line.is_empty() {
            break;
        }
        if line.iter().any(|&b| b.is_ascii_control() && b != b'\t') {
            return Err("Unexpected binary data in message headers.");
        }
        if i > 0 && matches!(line.first(), Some(b' ' | b'\t')) {
            continue;
        }
        let name = line.iter().position(|&b| b == b':').map(|i| &line[..i]);
        if !name.is_some_and(|s| !s.is_empty() && s.iter().all(u8::is_ascii_graphic)) {
            return Err("Malformed email header. Open an EML, EMLX or mbox file.");
        }
    }
    Ok(())
}
fn parse(input: &[u8]) -> Result<Vec<u8>> {
    if input.is_empty() || input.len() > MAX_INPUT {
        return Err("Open a nonempty message or mailbox up to 4 MiB.");
    }
    let parser = MessageParser::new()
        .max_depth(16)
        .max_encoded_nesting(3)
        .max_parts(256)
        .max_headers(2048)
        .max_header_size(128 * 1024)
        .max_header_values(4096);
    let mut out = Output(vec![b'[']);
    let mut count = 0;
    let mut append = |raw: &[u8]| -> Result<()> {
        if count == MAX_MESSAGES {
            return Err("Split this mailbox into batches of up to 256 messages.");
        }
        if count != 0 {
            out.0.push(b',');
        }
        validate_headers(raw)?;
        let letter = read(&parser, raw)?;
        serde_json::to_writer(&mut out, &letter).map_err(|_| "Decoded mail exceeds 6 MiB.")?;
        count += 1;
        Ok(())
    };
    if input.starts_with(b"From ") {
        for entry in mbox::MessageIterator::new(input) {
            let item = entry.map_err(|_| "Unable to read this mailbox.")?;
            append(item.contents())?;
        }
    } else {
        append(message_bytes(input)?)?;
    }
    if count == 0 {
        return Err("No messages found in this mailbox.");
    }
    if out.0.len() >= MAX_OUTPUT {
        return Err("Decoded mail exceeds 6 MiB.");
    }
    out.0.push(b']');
    Ok(out.0)
}

pub fn decode_json(input: &[u8]) -> Vec<u8> {
    parse(input).unwrap_or_else(|error| serde_json::to_vec(error).expect("constant error text"))
}

#[cfg(target_arch = "wasm32")]
mod guest {
    use super::{MAX_INPUT, decode_json};
    use std::cell::RefCell;

    thread_local! {
        static BUFFER:RefCell<Vec<u8>> = const {RefCell::new(Vec::new())};
    }

    #[allow(unsafe_code)]
    #[unsafe(no_mangle)]
    pub extern "C" fn allocate(len: u32) -> u32 {
        if len == 0 || len as usize > MAX_INPUT {
            return 0;
        }
        BUFFER.with_borrow_mut(|b| {
            b.resize(len as usize, 0);
            b.as_mut_ptr() as u32
        })
    }

    #[allow(unsafe_code)]
    #[unsafe(no_mangle)]
    pub extern "C" fn decode(ptr: u32, len: u32) -> u64 {
        BUFFER.with_borrow_mut(|b| {
            if b.as_ptr() as u32 != ptr || b.len() != len as usize || len == 0 {
                return 0;
            }
            *b = decode_json(b);
            ((b.as_ptr() as u64) << 32) | (b.len() as u64)
        })
    }
}
