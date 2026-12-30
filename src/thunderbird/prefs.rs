//! Thunderbird serializes a user_pref per line. Parse only literal values
//! for the account graph. Unknown keys never reach a value decoder.
use super::BAD;
use std::collections::BTreeMap;

pub(super) fn valid_id(key: &str, prefix: &str) -> bool {
    key.strip_prefix(prefix)
        .is_some_and(|n| (1..=9).contains(&n.len()) && n.bytes().all(|b| b.is_ascii_digit()))
}

fn allowed(key: &str) -> bool {
    if matches!(
        key,
        "mail.accountmanager.accounts" | "mail.smtp.defaultserver" | "mail.smtpservers"
    ) {
        return true;
    }
    let Some(rest) = key.strip_prefix("mail.") else {
        return false;
    };
    let mut parts = rest.split('.');
    let (Some(kind), Some(id), Some(field), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return false;
    };
    match kind {
        "account" => valid_id(id, "account") && matches!(field, "server" | "identities"),
        "identity" => valid_id(id, "id") && matches!(field, "useremail" | "smtpServer"),
        "server" => {
            (id == "default" || valid_id(id, "server"))
                && matches!(
                    field,
                    "type" | "hostname" | "userName" | "socketType" | "port" | "authMethod"
                )
        }
        "smtpserver" => {
            (id == "default" || valid_id(id, "smtp"))
                && matches!(
                    field,
                    "type" | "hostname" | "username" | "try_ssl" | "port" | "authMethod"
                )
        }
        _ => false,
    }
}

// Mozilla also supports \xHH byte escapes. Decode them before JSON's
// standard escapes, preserving literal \\x sequences and UTF-16 pairs.
fn string(src: &str) -> Result<String, String> {
    let mut bytes = src.bytes();
    let mut out = Vec::with_capacity(src.len());
    while let Some(b) = bytes.next() {
        if b != b'\\' {
            out.push(b);
            continue;
        }
        let escaped = bytes.next().ok_or(BAD)?;
        if escaped == b'x' {
            let pair = [bytes.next().ok_or(BAD)?, bytes.next().ok_or(BAD)?];
            let value = u8::from_str_radix(std::str::from_utf8(&pair).map_err(|_| BAD)?, 16)
                .map_err(|_| BAD)?;
            match value {
                b'"' | b'\\' => out.extend([b'\\', value]),
                _ => out.push(value),
            }
        } else {
            out.extend([b'\\', escaped]);
        }
    }
    let value: String = serde_json::from_slice(&out).map_err(|_| BAD)?;
    if value.len()>4096 || value.chars().any(|c| c.is_control() || matches!(c,'\u{ad}'|'\u{61c}'|'\u{200b}'..='\u{200f}'|'\u{202a}'..='\u{202e}'|'\u{2060}'..='\u{206f}'|'\u{feff}')) {
        return Err(BAD.into());
    }
    Ok(value)
}

// Consume comments between preferences without losing the next setting.
// Only find string boundaries here. Unknown values must stay undecoded.
fn statement<'a>(input: &mut &'a str) -> Result<Option<&'a str>, String> {
    loop {
        *input = input.trim_start();
        if input.is_empty() {
            return Ok(None);
        }
        if input.starts_with("//") || input.starts_with('#') {
            *input = input.split_once(['\r', '\n']).map_or("", |(_, tail)| tail);
        } else if let Some(comment) = input.strip_prefix("/*") {
            *input = comment.split_once("*/").ok_or(BAD)?.1;
        } else {
            break;
        }
    }

    let mut quoted = false;
    let mut chars = input.char_indices();
    while let Some((i, c)) = chars.next() {
        match c {
            '\r' | '\n' => return Err(BAD.into()),
            '\\' if quoted => {
                chars.next().ok_or(BAD)?;
            }
            '"' => quoted = !quoted,
            ';' if !quoted => {
                let (line, tail) = input.split_at(i + 1);
                *input = tail;
                return Ok(Some(line));
            }
            // Do not guess what an unsupported inline comment or quote hides.
            '/' | '#' | '\'' if !quoted => return Err(BAD.into()),
            _ => {}
        }
    }
    Err(BAD.into())
}

pub(super) struct Prefs<'a>(BTreeMap<&'a str, String>);
impl<'a> Prefs<'a> {
    pub(super) fn get(&self, key: &str) -> Option<&str> {
        self.0.get(key).map(String::as_str)
    }

    pub(super) fn parse(text: &'a str) -> Result<Self, String> {
        let mut values = BTreeMap::new();
        let mut input = text.trim_start_matches('\u{feff}');
        while let Some(line) = statement(&mut input)? {
            let call = line.strip_prefix("user_pref").ok_or(BAD)?;
            let Some((raw, rest)) = call
                .trim_start()
                .strip_prefix('(')
                .and_then(|v| v.split_once(','))
            else {
                return Err(BAD.into());
            };
            let key = raw
                .trim()
                .strip_prefix('"')
                .and_then(|k| k.strip_suffix('"'))
                .ok_or(BAD)?;
            if key.contains('\\') {
                return Err(BAD.into());
            }
            if !allowed(key) {
                continue;
            }
            if values.len() >= 4096 || rest.len() > 32768 || values.contains_key(key) {
                return Err(BAD.into());
            }
            let raw = rest
                .trim()
                .strip_suffix(';')
                .and_then(|v| v.trim_end().strip_suffix(')'))
                .ok_or(BAD)?
                .trim();
            let value = if key.ends_with(".port")
                || key.ends_with(".authMethod")
                || key.ends_with(".socketType")
                || key.ends_with(".try_ssl")
            {
                serde_json::from_str::<i32>(raw)
                    .map_err(|_| BAD)?
                    .to_string()
            } else {
                string(raw)?
            };
            values.insert(key, value);
        }
        Ok(Self(values))
    }
}
