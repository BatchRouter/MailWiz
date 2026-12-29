use super::{Account, MAX_BATCH, MAX_MESSAGE, TIMEOUT};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use native_tls::{Protocol, TlsConnector};
use serde::{Deserialize, Serialize};
use std::cmp::Reverse;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::{Duration, Instant};
use zeroize::Zeroizing;

const COUNT: u32 = 25;
const MAX_LINE: u64 = 16 * 1024;
const MAX_METADATA: usize = 512 * 1024;
const SESSION_LIMIT: Duration = Duration::from_secs(120);
const PROTOCOL: &str = "The IMAP server returned an unexpected or oversized response.";
const AUTH: &str = "IMAP sign-in failed. Check the username, credential type and IMAP permissions.";
const IO: &str = "The IMAP connection stopped. Check the network and try again.";

/// Scope this identifier to the exact account and INBOX that returned it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct InboxId {
    pub uid_validity: u32,
    pub uid: u32,
}

impl InboxId {
    fn validate(self) -> Result<(), String> {
        if self.uid == 0 || self.uid_validity == 0 {
            return Err(CHANGED.into());
        }
        Ok(())
    }
}

pub struct InboxPage {
    pub uid_validity: u32,
    pub messages: Vec<InboxMessage>,
    pub skipped: usize,
    /// Exclusive upper bound for the next page, including any skipped UIDs.
    pub next: Option<InboxId>,
}

pub struct InboxMessage {
    pub id: InboxId,
    pub seen: bool,
    pub flagged: bool,
    pub modseq: Option<u64>,
    pub bytes: Vec<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InboxFlag {
    Seen,
    Flagged,
}

impl InboxFlag {
    fn wire(self) -> &'static str {
        match self {
            Self::Seen => r"\Seen",
            Self::Flagged => r"\Flagged",
        }
    }
}

const CHANGED: &str = "The inbox changed. Check for new mail before trying again.";
const CONFLICT: &str = "The message changed or disappeared. Refresh the inbox to check its flags.";
const READ_ONLY: &str = "The server did not allow a permanent change to this inbox flag.";
// A peer can trickle a single TLS record or message literal across many socket
// reads. Enforce the remaining budget below TLS, including during the handshake.
#[derive(Debug)]
struct TimedSocket {
    tcp: TcpStream,
    started: Instant,
}

fn remaining(elapsed: Duration) -> std::io::Result<Duration> {
    let left = SESSION_LIMIT.saturating_sub(elapsed);
    if left.is_zero() {
        return Err(std::io::ErrorKind::TimedOut.into());
    }
    Ok(TIMEOUT.min(left))
}

impl Read for TimedSocket {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        self.tcp
            .set_read_timeout(Some(remaining(self.started.elapsed())?))?;
        self.tcp.read(buf)
    }
}

impl Write for TimedSocket {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.tcp
            .set_write_timeout(Some(remaining(self.started.elapsed())?))?;
        self.tcp.write(bytes)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.tcp.flush()
    }
}

pub(super) fn fetch(
    account: &Account,
    user: &str,
    secret: &str,
    before: Option<InboxId>,
) -> Result<InboxPage, String> {
    if let Some(cursor) = before {
        cursor.validate()?;
    }
    let mut session = connect(account, user, secret)?;
    let result = session.page(before)?;
    let _ = session.command("M LOGOUT");
    Ok(result)
}

pub(super) fn set_flag(
    account: &Account,
    user: &str,
    secret: &str,
    id: InboxId,
    flag: InboxFlag,
    enabled: bool,
    expected_modseq: Option<u64>,
) -> Result<(bool, bool, Option<u64>), String> {
    id.validate()?;
    if expected_modseq == Some(0) {
        return Err(CONFLICT.into());
    }
    let mut session = connect(account, user, secret)?;
    let result = session.store_flag(id, flag, enabled, expected_modseq)?;
    let _ = session.command("M LOGOUT");
    Ok(result)
}

fn connect(
    account: &Account,
    user: &str,
    secret: &str,
) -> Result<Session<native_tls::TlsStream<TimedSocket>>, String> {
    let host = account.imap_host.as_str();
    let addresses = (host, account.imap_port)
        .to_socket_addrs()
        .map_err(|_| "Cannot find the IMAP server. Check its hostname.")?;
    let connect_start = Instant::now();
    let tcp = addresses
        .take(8)
        .find_map(|addr| {
            let time = TIMEOUT.checked_sub(connect_start.elapsed())?;
            TcpStream::connect_timeout(&addr, time.min(Duration::from_secs(8))).ok()
        })
        .ok_or("Cannot reach IMAP. Check the host, TLS port and network.")?;
    let tls = TlsConnector::builder()
        .min_protocol_version(Some(Protocol::Tlsv12))
        .build()
        .map_err(|_| "Could not initialize IMAP TLS.")?;
    let stream = tls
        .connect(
            host,
            TimedSocket {
                tcp,
                started: Instant::now(),
            },
        )
        .map_err(|_| "IMAP TLS failed. Check the server name, certificate and TLS port.")?;
    let mut session = Session::new(stream);
    session.authenticate(user, secret, account.oauth)?;
    Ok(session)
}

// One outstanding command at a time. A literal is accepted only within a requested
// FETCH and consumed by byte count, even when its MIME body looks like protocol text.
struct Session<S> {
    io: BufReader<S>,
    control_left: usize,
    payload_left: usize,
    started: Instant,
    selected: bool,
    reading_body: bool,
}

impl<S: Read + Write> Session<S> {
    fn new(stream: S) -> Self {
        Self {
            io: BufReader::new(stream),
            control_left: MAX_METADATA,
            payload_left: MAX_BATCH,
            started: Instant::now(),
            selected: false,
            reading_body: false,
        }
    }

    fn line(&mut self) -> Result<String, String> {
        if self.started.elapsed() >= SESSION_LIMIT {
            return Err(IO.into());
        }
        let mut line = Vec::new();
        (&mut self.io)
            .take(MAX_LINE)
            .read_until(b'\n', &mut line)
            .map_err(|_| IO)?;
        self.control_left = self.control_left.checked_sub(line.len()).ok_or(PROTOCOL)?;
        if !line.ends_with(b"\r\n") || line.contains(&0) {
            return Err(PROTOCOL.into());
        }
        line.truncate(line.len() - 2);
        if line.contains(&b'\r') {
            return Err(PROTOCOL.into());
        }
        // Only protocol tokens are inspected. Keep raw message bytes out of this path.
        Ok(String::from_utf8_lossy(&line).to_ascii_uppercase())
    }

    fn command(&mut self, command: &str) -> Result<(), String> {
        let wire = self.io.get_mut();
        wire.write_all(command.as_bytes())
            .and_then(|_| wire.write_all(b"\r\n"))
            .and_then(|_| wire.flush())
            .map_err(|_| IO.into())
    }

    // Every response must end in the current tagged OK. Server error text
    // can contain reflected authentication material, so expose only local errors.
    fn responses(
        &mut self,
        error: &str,
        mut on_data: impl FnMut(&mut Self, &str) -> Result<(), String>,
    ) -> Result<String, String> {
        loop {
            let line = self.line()?;
            // Only a requested body may consume a literal. An unexpected one
            // could otherwise masquerade as tagged completion on the next line.
            if line.ends_with('}') && !self.reading_body {
                return Err(PROTOCOL.into());
            }
            if self.selected
                && (line.starts_with("* OK [UIDVALIDITY ")
                    || line.starts_with("* OK [NOMODSEQ]")
                    || line.starts_with("* OK [READ-ONLY]")
                    || line.starts_with("* OK [PERMANENTFLAGS "))
            {
                return Err(CHANGED.into());
            }
            if line == "M OK" || line.starts_with("M OK ") {
                return Ok(line);
            }
            if !line.starts_with("* ") || line.starts_with("* BYE") {
                return Err(error.into());
            }
            on_data(self, &line)?;
        }
    }

    fn authenticate(&mut self, user: &str, secret: &str, oauth: bool) -> Result<(), String> {
        let greeting = self.line()?;
        if greeting != "* OK" && !greeting.starts_with("* OK ") {
            return Err("The server did not greet MailWiz as an IMAP client.".into());
        }
        self.command("M CAPABILITY")?;
        let mut capabilities = String::new();
        self.responses(PROTOCOL, |_, line| {
            if let Some(value) = line.strip_prefix("* CAPABILITY ") {
                capabilities = value.into();
            }
            Ok(())
        })?;
        let supports = |name| {
            capabilities
                .split_ascii_whitespace()
                .any(|token| token == name)
        };
        if oauth || supports("AUTH=PLAIN") {
            let (mechanism, raw) = if oauth {
                if !supports("AUTH=XOAUTH2") {
                    return Err("This server did not advertise IMAP XOAUTH2.".into());
                }
                (
                    "XOAUTH2",
                    Zeroizing::new(format!("user={user}\x01auth=Bearer {secret}\x01\x01")),
                )
            } else {
                ("PLAIN", Zeroizing::new(format!("\0{user}\0{secret}")))
            };
            let encoded = Zeroizing::new(STANDARD.encode(raw.as_bytes()));
            if supports("SASL-IR") {
                let initial =
                    Zeroizing::new(format!("M AUTHENTICATE {mechanism} {}", encoded.as_str()));
                self.command(&initial)?;
            } else {
                self.command(&format!("M AUTHENTICATE {mechanism}"))?;
                let line = self.line()?;
                if !matches!(line.as_str(), "+" | "+ ") {
                    return Err(AUTH.into());
                }
                self.command(&encoded)?;
            }
        } else {
            if supports("LOGINDISABLED") || !user.is_ascii() || !secret.is_ascii() {
                return Err("This server requires a different IMAP sign-in method.".into());
            }
            let mut quoted = Zeroizing::new(String::from("M LOGIN"));
            for field in [user, secret] {
                quoted.push_str(" \"");
                for c in field.chars() {
                    if matches!(c, '\\' | '"') {
                        quoted.push('\\');
                    }
                    quoted.push(c);
                }
                quoted.push('"');
            }
            self.command(&quoted)?;
        }
        // A SASL failure challenge ends this session. It never prompts for another secret.
        self.responses(AUTH, |_, _| Ok(())).map(drop)
    }

    fn select(&mut self, write: Option<InboxFlag>) -> Result<Selection, String> {
        // Authentication can change a server's capability list.
        self.command("M CAPABILITY")?;
        let mut condstore = None;
        self.responses(PROTOCOL, |_, line| {
            if let Some(value) = line.strip_prefix("* CAPABILITY ") {
                set_once(
                    &mut condstore,
                    value
                        .split_ascii_whitespace()
                        .any(|token| matches!(token, "CONDSTORE" | "QRESYNC")),
                )?;
            }
            Ok(())
        })?;
        let condstore = condstore.ok_or(PROTOCOL)?;
        let verb = if write.is_some() { "SELECT" } else { "EXAMINE" };
        let option = if condstore { " (CONDSTORE)" } else { "" };
        self.command(&format!("M {verb} INBOX{option}"))?;
        let mut count = None;
        let mut validity = None;
        let mut permanent = None;
        let mut versioned = None;
        let status = self.responses("Could not open the inbox.", |_, line| {
            if let Some(n) = line
                .strip_prefix("* ")
                .and_then(|part| part.strip_suffix(" EXISTS"))
            {
                set_once(&mut count, decimal(n)?)?;
            } else if let Some(code) = line.strip_prefix("* OK [") {
                let (code, _) = code.split_once(']').ok_or(PROTOCOL)?;
                if let Some(value) = code.strip_prefix("UIDVALIDITY ") {
                    set_once(&mut validity, positive(value)?)?;
                } else if let Some(flags) = code.strip_prefix("PERMANENTFLAGS ") {
                    set_once(&mut permanent, Flags::parse(flags)?)?;
                } else if let Some(value) = code.strip_prefix("HIGHESTMODSEQ ") {
                    let _: u64 = positive(value)?;
                    set_once(&mut versioned, true)?;
                } else if code == "NOMODSEQ" {
                    set_once(&mut versioned, false)?;
                } else if code == "UIDNOTSTICKY" || code == "READ-ONLY" && write.is_some() {
                    return Err(READ_ONLY.into());
                }
            }
            Ok(())
        })?;
        if let Some(flag) = write
            && (!status.starts_with("M OK [READ-WRITE]") || !permanent.is_some_and(|p| p.has(flag)))
        {
            return Err(READ_ONLY.into());
        }
        if !condstore && versioned == Some(true) {
            return Err(PROTOCOL.into());
        }
        let uid_validity = validity.ok_or(PROTOCOL)?;
        self.selected = true;
        Ok(Selection {
            count: count.ok_or(PROTOCOL)?,
            uid_validity,
            versioned: condstore && versioned.ok_or(PROTOCOL)?,
        })
    }

    // UIDs may have arbitrarily large gaps. Search by sequence in this read-only
    // session, then use UIDs for every body. A lost cursor takes at most 32 probes.
    fn older_end(&mut self, count: u32, before: u32) -> Result<u32, String> {
        if count == 0 || before <= 1 {
            return Ok(0);
        }
        // In the usual case the cursor still exists. Its current sequence
        // number gives the boundary in one round-trip, even after expunges.
        self.command(&format!("M UID FETCH {before} (UID)"))?;
        let mut position = None;
        self.responses(CHANGED, |_, line| {
            if line.ends_with(" EXPUNGE") {
                return Err(CHANGED.into());
            }
            if let Some((seq, args)) = fetch_fields(line)
                && Fields::parse(args)?.uid == Some(before)
            {
                if seq > count {
                    return Err(PROTOCOL.into());
                }
                set_once(&mut position, seq)?;
            }
            Ok(())
        })?;
        if let Some(seq) = position {
            return Ok(seq - 1);
        }
        let mut low = 0;
        let mut high = count;
        while low < high {
            let probe = low + (high - low).div_ceil(2);
            self.command(&format!("M FETCH {probe} (UID)"))?;
            let mut found = None;
            self.responses(CHANGED, |_, line| {
                if line.ends_with(" EXPUNGE") {
                    return Err(CHANGED.into());
                }
                if let Some((seq, args)) = fetch_fields(line)
                    && seq == probe
                    && let Some(uid) = Fields::parse(args)?.uid
                {
                    set_once(&mut found, uid)?;
                }
                Ok(())
            })?;
            let uid = found.ok_or(CHANGED)?;
            match uid.cmp(&before) {
                std::cmp::Ordering::Less => low = probe,
                std::cmp::Ordering::Equal => return Ok(probe - 1),
                std::cmp::Ordering::Greater => high = probe - 1,
            }
        }
        Ok(low)
    }

    fn page(&mut self, before: Option<InboxId>) -> Result<InboxPage, String> {
        let selected = self.select(None)?;
        let uid_validity = selected.uid_validity;
        let end = if let Some(cursor) = before {
            if cursor.uid_validity != uid_validity {
                return Err(CHANGED.into());
            }
            self.older_end(selected.count, cursor.uid)?
        } else {
            selected.count
        };
        let mut out = InboxPage {
            uid_validity,
            next: None,
            skipped: 0,
            messages: Vec::new(),
        };
        if end == 0 {
            return Ok(out);
        }
        let start = end.saturating_sub(COUNT - 1).max(1);
        let version = if selected.versioned { " MODSEQ" } else { "" };
        self.command(&format!(
            "M FETCH {start}:{end} (UID RFC822.SIZE FLAGS{version})"
        ))?;
        let mut items = Vec::new();
        self.responses("Could not read the inbox summary.", |_, line| {
            if line.ends_with(" EXPUNGE") {
                return Err(CHANGED.into());
            }
            let Some((seq, args)) = fetch_fields(line) else {
                return Ok(());
            };
            let fields = Fields::parse(args)?;
            // Other clients can trigger unsolicited flag-only notifications.
            if let Some(size) = fields.size {
                let uid = fields.uid.ok_or(PROTOCOL)?;
                let flags = fields.flags.ok_or(PROTOCOL)?;
                if !(start..=end).contains(&seq)
                    || items.len() >= COUNT as usize
                    || before.is_some_and(|cursor| uid >= cursor.uid)
                    || selected.versioned != fields.modseq.is_some()
                {
                    return Err(PROTOCOL.into());
                }
                items.push((seq, uid, flags, fields.modseq, size));
            }
            Ok(())
        })?;
        // Never advance the cursor past an ambiguous or missing summary row.
        items.sort_unstable_by_key(|item| Reverse(item.0));
        if items.len() != (end - start + 1) as usize
            || items
                .windows(2)
                .any(|pair| pair[0].0 == pair[1].0 || pair[0].1 <= pair[1].1)
        {
            return Err(CHANGED.into());
        }
        let mut last_visited = None;
        for (_, uid, flags, modseq, size) in items {
            let id = InboxId { uid_validity, uid };
            let size = size as usize;
            // Keep this entry for a fresh payload budget. Even the final
            // sequence window can span multiple pages of message bodies.
            if size <= MAX_MESSAGE && size > self.payload_left {
                out.next = last_visited;
                break;
            }
            last_visited = Some(id);
            if start > 1 {
                out.next = last_visited;
            }
            if size > 0
                && size <= MAX_MESSAGE
                && let Some(bytes) = self.body(uid, size)?
            {
                out.messages.push(InboxMessage {
                    id,
                    seen: flags.seen,
                    flagged: flags.flagged,
                    modseq,
                    bytes,
                });
            } else {
                out.skipped += 1;
            }
        }
        Ok(out)
    }

    fn current_flags(&mut self, uid: u32, versioned: bool) -> Result<(Flags, Option<u64>), String> {
        let version = if versioned { " MODSEQ" } else { "" };
        self.command(&format!("M UID FETCH {uid} (UID FLAGS{version})"))?;
        let mut result = None;
        self.responses(CONFLICT, |_, line| {
            if let Some((_, fields)) = fetch_fields(line) {
                let data = Fields::parse(fields)?;
                if data.uid == Some(uid) {
                    if data.modseq.is_some() != versioned {
                        return Err(CONFLICT.into());
                    }
                    set_once(&mut result, (data.flags.ok_or(PROTOCOL)?, data.modseq))?;
                }
            }
            Ok(())
        })?;
        result.ok_or_else(|| CONFLICT.to_owned())
    }

    fn store_flag(
        &mut self,
        id: InboxId,
        flag: InboxFlag,
        enabled: bool,
        expected_modseq: Option<u64>,
    ) -> Result<(bool, bool, Option<u64>), String> {
        let selected = self.select(Some(flag))?;
        if selected.uid_validity != id.uid_validity {
            return Err(CHANGED.into());
        }
        if selected.versioned != expected_modseq.is_some() {
            return Err(CONFLICT.into());
        }
        let (current, revision) = self.current_flags(id.uid, selected.versioned)?;
        if revision != expected_modseq {
            return Err(CONFLICT.into());
        }
        if current.has(flag) == enabled {
            return Ok((current.seen, current.flagged, revision));
        }
        let guard = expected_modseq
            .map(|m| format!(" (UNCHANGEDSINCE {m})"))
            .unwrap_or_default();
        let change = if enabled { '+' } else { '-' };
        self.command(&format!(
            "M UID STORE {}{guard} {change}FLAGS.SILENT ({})",
            id.uid,
            flag.wire()
        ))?;
        let status = self.responses(CONFLICT, |_, _| Ok(()))?;
        // UID STORE can succeed even when a UID no longer exists. Require an
        // independent read-back before reporting a successful permanent change.
        if status.starts_with("M OK [MODIFIED") {
            return Err(CONFLICT.into());
        }
        let (after, updated) = self.current_flags(id.uid, selected.versioned)?;
        if after.has(flag) != enabled || (selected.versioned && updated <= revision) {
            return Err(CONFLICT.into());
        }
        Ok((after.seen, after.flagged, updated))
    }

    fn body(&mut self, uid: u32, size: usize) -> Result<Option<Vec<u8>>, String> {
        self.command(&format!("M UID FETCH {uid} (BODY.PEEK[]<0.{size}>)"))?;
        let mut message = None;
        self.reading_body = true;
        self.responses("Could not retrieve an inbox message.", |session, line| {
            let Some(prefix) = line.strip_suffix('}') else {
                if fetch_fields(line).is_some() && line.contains('{') {
                    return Err(PROTOCOL.into());
                }
                return Ok(());
            };
            let (attrs, literal) = prefix.rsplit_once('{').ok_or(PROTOCOL)?;
            let (_, args) = fetch_fields(attrs).ok_or(PROTOCOL)?;
            let n: usize = positive(literal)?;
            let attrs = args
                .strip_suffix("BODY[]<0> ")
                .or_else(|| args.strip_suffix("BODY[] "))
                .ok_or(PROTOCOL)?;
            if message.is_some() || n != size {
                return Err(PROTOCOL.into());
            }
            session.payload_left = session.payload_left.checked_sub(n).ok_or(PROTOCOL)?;
            let mut bytes = vec![0; n];
            session.io.read_exact(&mut bytes).map_err(|_| IO)?;
            let tail = session.line()?;
            // UID may follow the literal. Require exactly one UID across both
            // fragments, so conflicting attributes cannot select another message.
            if !tail.starts_with([')', ' '])
                || Fields::parse(&format!("{attrs}{}", tail.trim_start()))?.uid != Some(uid)
            {
                return Err(PROTOCOL.into());
            }
            message = Some(bytes);
            Ok(())
        })?;
        self.reading_body = false;
        Ok(message)
    }
}

fn fetch_fields(line: &str) -> Option<(u32, &str)> {
    let (seq, attrs) = line.strip_prefix("* ")?.split_once(" FETCH (")?;
    Some((positive(seq).ok()?, attrs))
}

struct Selection {
    count: u32,
    uid_validity: u32,
    versioned: bool,
}

#[derive(Default, Clone, Copy)]
struct Flags {
    seen: bool,
    flagged: bool,
}

impl Flags {
    fn parse(list: &str) -> Result<Self, String> {
        let contents = parenthesized(list)?;
        let mut flags = Self::default();
        for token in contents.split_ascii_whitespace() {
            match token {
                r"\SEEN" => flags.seen = true,
                r"\FLAGGED" => flags.flagged = true,
                _ => {}
            }
        }
        Ok(flags)
    }

    fn has(self, flag: InboxFlag) -> bool {
        match flag {
            InboxFlag::Seen => self.seen,
            InboxFlag::Flagged => self.flagged,
        }
    }
}

fn parenthesized(value: &str) -> Result<&str, String> {
    let content = value
        .strip_prefix('(')
        .and_then(|s| s.strip_suffix(')'))
        .ok_or(PROTOCOL)?;
    if content.contains(['(', ')', '{', '"']) {
        return Err(PROTOCOL.into());
    }
    Ok(content)
}

fn set_once<T>(field: &mut Option<T>, value: T) -> Result<(), String> {
    if field.replace(value).is_some() {
        return Err(PROTOCOL.into());
    }
    Ok(())
}

fn decimal<T: std::str::FromStr>(field: &str) -> Result<T, String> {
    if !field.bytes().all(|c| c.is_ascii_digit()) {
        return Err(PROTOCOL.into());
    }
    field.parse().map_err(|_| PROTOCOL.into())
}

fn positive<T: std::str::FromStr>(field: &str) -> Result<T, String> {
    if field.starts_with('0') {
        return Err(PROTOCOL.into());
    }
    decimal(field)
}

#[derive(Default)]
struct Fields {
    uid: Option<u32>,
    flags: Option<Flags>,
    modseq: Option<u64>,
    size: Option<u32>,
}

impl Fields {
    // Parse only requested attributes. FLAGS can contain user keywords such as
    // "UID" or "RFC822.SIZE". Those must never become top-level attributes.
    fn parse(fields: &str) -> Result<Self, String> {
        let mut rest = fields.strip_suffix(')').ok_or(PROTOCOL)?;
        let mut out = Self::default();
        while !rest.is_empty() {
            let (key, values) = rest.split_once(' ').ok_or(PROTOCOL)?;
            let end = if values.starts_with('(') {
                values.find(')').ok_or(PROTOCOL)? + 1
            } else {
                values.find(' ').unwrap_or(values.len())
            };
            let (value, more) = values.split_at(end);
            match key {
                "UID" => set_once(&mut out.uid, positive(value)?)?,
                "FLAGS" => set_once(&mut out.flags, Flags::parse(value)?)?,
                "MODSEQ" => set_once(&mut out.modseq, positive(parenthesized(value)?)?)?,
                "RFC822.SIZE" => set_once(&mut out.size, decimal(value)?)?,
                _ => return Err(PROTOCOL.into()),
            }
            rest = if more.is_empty() {
                ""
            } else {
                more.strip_prefix(' ').ok_or(PROTOCOL)?
            };
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    /// A synthetic server. The writes record the exact commands available to a peer.
    struct Script {
        replies: Cursor<Vec<u8>>,
        sent: Vec<u8>,
    }

    impl Read for Script {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            self.replies.read(buf)
        }
    }

    impl Write for Script {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.sent.extend_from_slice(buf);
            Ok(buf.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    fn session(input: &str) -> Session<Script> {
        Session::new(Script {
            replies: Cursor::new(input.as_bytes().to_owned()),
            sent: Vec::new(),
        })
    }

    fn script(input: &str) -> Session<Script> {
        session(&format!(
            "* OK Hello\r\n* CAPABILITY IMAP4rev1 AUTH=PLAIN\r\nM OK caps\r\n+ \r\nM OK signed in\r\n* CAPABILITY IMAP4rev1\r\nM OK caps\r\n* OK [UIDVALIDITY 701] stable\r\n{input}"
        ))
    }

    impl Session<Script> {
        fn preview(&mut self) -> Result<super::super::Preview, String> {
            self.authenticate("demo", "password", false)?;
            let page = self.page(None)?;
            Ok(super::super::Preview {
                messages: page
                    .messages
                    .into_iter()
                    .map(|message| message.bytes)
                    .collect(),
                skipped: page.skipped,
            })
        }
    }

    #[test]
    fn read_only_binary_preview_skips_oversize_and_preserves_wire_bytes() {
        let first = "* 9 FETCH (UID 12 FLAGS (\\Seen))\r\nM OK fake\r\n";
        let second = "Two";
        let missing = (10..32)
            .map(|seq| format!("* {seq} FETCH (UID {seq} RFC822.SIZE 0 FLAGS ())\r\n"))
            .collect::<String>();
        let mut s = script(&format!(
            "* 34 EXISTS\r\nM OK [READ-ONLY] ready\r\n{missing}\
             * 32 FETCH (RFC822.SIZE {} UID 504 FLAGS ())\r\n\
             * 33 FETCH (UID 507 RFC822.SIZE {} FLAGS ())\r\n\
             * 34 FETCH (UID 509 RFC822.SIZE {} FLAGS ())\r\n\
             M OK seen\r\n\
             * 34 FETCH (BODY[]<0> {{{}}}\r\n{} UID 509)\r\nM OK body\r\n\
             * 32 FETCH (UID 504 BODY[]<0> {{{}}}\r\n{})\r\nM OK body\r\n",
            second.len(),
            MAX_MESSAGE + 1,
            first.len(),
            first.len(),
            first,
            second.len(),
            second
        ));
        let preview = s.preview().unwrap();
        assert_eq!(preview.messages, [first.as_bytes(), second.as_bytes()]);
        assert_eq!(preview.skipped, 23);
        let sent = String::from_utf8(s.io.into_inner().sent).unwrap();
        assert!(sent.contains("M EXAMINE INBOX\r\nM FETCH 10:34 (UID RFC822.SIZE FLAGS)\r\n"));
        assert!(sent.contains("M UID FETCH 509 (BODY.PEEK[]<0."));
        assert!(sent.contains("M UID FETCH 504 (BODY.PEEK[]<0.3>)\r\n"));
        assert!(!sent.contains("UID FETCH 507"));
        assert!(!sent.contains("SELECT ") && !sent.contains("STORE "));
    }

    #[test]
    fn socket_timeout_shrinks_even_inside_a_literal_or_tls_record() {
        assert_eq!(remaining(Duration::ZERO).unwrap(), TIMEOUT);
        assert_eq!(
            remaining(SESSION_LIMIT - Duration::from_secs(2)).unwrap(),
            Duration::from_secs(2)
        );
        assert_eq!(
            remaining(SESSION_LIMIT).unwrap_err().kind(),
            std::io::ErrorKind::TimedOut
        );
    }

    #[test]
    fn server_cannot_trick_the_parser_into_allocating_a_large_literal() {
        for malformed in [
            "* 1 FETCH (UID 5 BODY[]<0> {999999999})\r\n",
            "* 1 FETCH (UID 5 BODY[]<0> {999999999}\r\n",
            "* 1 FETCH (UID 55 BODY[]<0> {3}\r\nabc)\r\n",
            "* 1 FETCH (UID 5 BODY[]<0> {3}\r\nabc UID 55)\r\n",
            "* 1 FETCH (UID 5 UID 55 BODY[]<0> {3}\r\nabc)\r\n",
            "* 1 FETCH (UID 5 BODY[]<0> {2}\r\nab)\r\n",
            "* 1 FETCH (UID 5 BODY[]<0> {3}\r\nab",
            "* 1 FETCH (UID 5 BODY[]<0> {3}\r\nabc)\r\n* 1 FETCH (UID 5 BODY[]<0> {3}\r\ndef)\r\n",
        ] {
            let mut s = session(&format!("{malformed}M OK body\r\n"));
            assert!(s.body(5, 3).is_err());
        }
    }

    #[test]
    fn mailbox_changes_and_budget_skip_messages_without_expensive_fetches() {
        let mut s = script(
            "* 3 EXISTS\r\nM OK ready\r\n* 1 FETCH (UID 9 RFC822.SIZE 7 FLAGS ())\r\n\
             * 2 FETCH (UID 10 RFC822.SIZE 3 FLAGS ())\r\n* 3 FETCH (UID 11 RFC822.SIZE 3 FLAGS ())\r\n\
             M OK seen\r\n* 3 EXPUNGE\r\nM OK body\r\n\
             * 2 FETCH (UID 10 BODY[]<0> {3}\r\nxyz)\r\nM OK body\r\n",
        );
        s.payload_left = 7;
        let result = s.preview().unwrap();
        assert_eq!(result.skipped, 1);
        assert_eq!(result.messages, [b"xyz".to_vec()]);
        assert!(
            !String::from_utf8(s.io.into_inner().sent)
                .unwrap()
                .contains("UID FETCH 9")
        );
    }

    #[test]
    fn xoauth2_token_is_sent_once_only_with_the_requested_mechanism() {
        let mut s = session(
            "* OK ready\r\n* CAPABILITY AUTH=XOAUTH2 SASL-IR\r\nM OK caps\r\nM OK auth\r\n",
        );
        s.authenticate("u", "tok", true).unwrap();
        let reply = STANDARD.encode("user=u\x01auth=Bearer tok\x01\x01");
        assert_eq!(
            s.io.into_inner().sent,
            format!("M CAPABILITY\r\nM AUTHENTICATE XOAUTH2 {reply}\r\n").as_bytes()
        );
        let mut s = session("* OK ready\r\n* CAPABILITY AUTH=PLAIN\r\nM OK caps\r\n");
        assert!(s.authenticate("u", "tok", true).is_err());
        assert_eq!(s.io.into_inner().sent, b"M CAPABILITY\r\n");
    }

    #[test]
    fn login_escapes_quoted_fields_and_rejects_bad_greetings_and_auth_errors() {
        let mut s = session("* OK hi\r\n* CAPABILITY IMAP4rev1\r\nM OK caps\r\nM OK auth\r\n");
        s.authenticate("user\"", "pass\\word", false).unwrap();
        assert!(
            String::from_utf8(s.io.into_inner().sent)
                .unwrap()
                .contains(r#"M LOGIN "user\"" "pass\\word""#)
        );
        let mut s = session("* PREAUTH access\r\n");
        assert!(s.authenticate("demo", "secret", false).is_err());
        assert!(s.io.into_inner().sent.is_empty());
        let mut s = session(
            "* OK hi\r\n* CAPABILITY AUTH=PLAIN\r\nM OK caps\r\n+ \r\nM NO reflectedsecret\r\n",
        );
        assert_eq!(
            s.authenticate("user", "reflectedsecret", false)
                .unwrap_err(),
            AUTH
        );
    }

    #[test]
    fn no_body_fetch_for_empty_mailbox() {
        let mut s = script("* 0 EXISTS\r\nM OK [READ-ONLY] empty\r\n");
        let preview = s.preview().unwrap();
        assert!(preview.messages.is_empty());
        assert_eq!(preview.skipped, 0);
        assert!(s.io.into_inner().sent.ends_with(b"M EXAMINE INBOX\r\n"));
    }

    #[test]
    fn missing_delimiters_and_server_floods_fail_closed() {
        for line in [
            "",
            "* OK line\n",
            "* OK line\rhidden\r\n",
            "* OK \0\r\n",
            &"X".repeat(MAX_LINE as usize + 8),
        ] {
            assert!(session(line).line().is_err());
        }
        assert!(script("* EXISTS\r\nM OK read\r\n").preview().is_err());
        let mut limited = session("* OK abc\r\n");
        limited.control_left = 8;
        assert!(limited.line().is_err());
        let mut late = session("* OK ready\r\n");
        late.started -= Duration::from_secs(121);
        assert!(late.line().is_err());
    }

    const ID: InboxId = InboxId {
        uid_validity: 71,
        uid: 901,
    };
    const READY: &str =
        "* CAPABILITY IMAP4rev1\r\nM OK caps\r\n* 3 EXISTS\r\n* OK [UIDVALIDITY 71] stable\r\n";
    const WRITE: &str = "* OK [PERMANENTFLAGS (\\Seen \\Flagged \\Deleted)] valid\r\nM OK [READ-WRITE] selected\r\n";
    const VERSIONED: &str = "* CAPABILITY IMAP4rev1 CONDSTORE\r\nM OK caps\r\n* 3 EXISTS\r\n* OK [UIDVALIDITY 71] stable\r\n* OK [HIGHESTMODSEQ 51] version\r\n";

    fn sent(session: Session<Script>) -> String {
        String::from_utf8(session.io.into_inner().sent).unwrap()
    }

    #[test]
    fn cursor_is_exclusive_with_sparse_uids_and_ignores_keyword_names() {
        let mut s = session(&format!(
            "{VERSIONED}M OK [READ-ONLY] ready\r\n\
             * 3 FETCH (UID 901 MODSEQ (45))\r\nM OK position\r\n\
             * 2 FETCH (FLAGS (\\Seen UID RFC822.SIZE \\Flagged) UID 700 RFC822.SIZE 3 MODSEQ (31))\r\n\
             * 1 FETCH (UID 8 MODSEQ (1) FLAGS (UNSEEN \\Answered) RFC822.SIZE 2)\r\nM OK summary\r\n\
             * 2 FETCH (UID 700 BODY[]<0> {{3}}\r\nnew MODSEQ (31))\r\nM OK body\r\n\
             * 1 FETCH (MODSEQ (1) BODY[] {{2}}\r\nok UID 8)\r\nM OK body\r\n"
        ));
        let page = s.page(Some(ID)).unwrap();
        assert_eq!(page.uid_validity, 71);
        assert!(page.next.is_none());
        assert_eq!(page.messages.len(), 2);
        let first = &page.messages[0];
        assert_eq!(first.id.uid, 700);
        assert_eq!(first.modseq, Some(31));
        assert!(first.seen && first.flagged);
        assert_eq!(first.bytes, b"new");
        let last = &page.messages[1];
        assert!(!last.seen && !last.flagged);
        assert_eq!(last.id.uid, 8);
        let wire = sent(s);
        assert!(wire.contains("M EXAMINE INBOX (CONDSTORE)\r\nM UID FETCH 901 (UID)\r\nM FETCH 1:2 (UID RFC822.SIZE FLAGS MODSEQ)\r\n"));
        assert!(!wire.contains("UID STORE"));
    }

    #[test]
    fn cursor_survives_expunge_across_sessions_and_excludes_newer_mail() {
        let mut s = session(&format!(
            "{READY}M OK selected\r\nM OK missing\r\n\
             * 2 FETCH (UID 4000)\r\nM OK middle\r\n\
             * 1 FETCH (UID 7)\r\nM OK first\r\n\
             * 1 FETCH (UID 7 RFC822.SIZE 4 FLAGS (\\Flagged))\r\nM OK summary\r\n\
             * 1 FETCH (UID 7 BODY[] {{4}}\r\nmail)\r\nM OK body\r\n"
        ));
        let page = s.page(Some(ID)).unwrap();
        assert_eq!(page.messages[0].id.uid, 7);
        assert_eq!(page.messages[0].modseq, None);
        assert!(page.next.is_none());
        assert!(
            sent(s).contains(
                "M FETCH 2 (UID)\r\nM FETCH 1 (UID)\r\nM FETCH 1:1 (UID RFC822.SIZE FLAGS)"
            )
        );
    }

    #[test]
    fn partial_last_window_defers_bodies_that_fit_a_fresh_page() {
        let setup = READY.replace("3 EXISTS", "6 EXISTS");
        let rows = (1..=6)
            .map(|seq| {
                format!(
                    "* {seq} FETCH (UID {} RFC822.SIZE 3 FLAGS ())\r\n",
                    seq * 100
                )
            })
            .collect::<Vec<_>>();
        let bodies = (1..=6)
            .rev()
            .map(|seq| {
                format!(
                    "* {seq} FETCH (UID {} BODY[] {{3}}\r\nabc)\r\nM OK body\r\n",
                    seq * 100
                )
            })
            .collect::<Vec<_>>();
        let mut s = session(&format!(
            "{setup}M OK selected\r\n{}M OK summary\r\n{}",
            rows.concat(),
            bodies[..5].concat()
        ));
        s.payload_left = 15;
        let page = s.page(None).unwrap();
        assert_eq!(page.messages.len(), 5);
        assert_eq!(page.skipped, 0);
        assert_eq!(page.next, Some(InboxId { uid: 200, ..ID }));
        assert!(!sent(s).contains("UID FETCH 100 "));
        let mut older = session(&format!(
            "{setup}M OK selected\r\n* 2 FETCH (UID 200)\r\nM OK cursor\r\n{}M OK summary\r\n{}",
            rows[0], bodies[5]
        ));
        let rest = older.page(page.next).unwrap();
        assert_eq!(rest.messages.len(), 1);
        assert_eq!(rest.messages[0].id.uid, 100);
        assert_eq!(rest.skipped, 0);
        assert!(rest.next.is_none());
    }

    #[test]
    fn skipped_window_advances_cursor_even_when_every_message_is_too_large() {
        let rows = (2..=26)
            .map(|seq| {
                format!(
                    "* {seq} FETCH (UID {} RFC822.SIZE {} FLAGS ())\r\n",
                    seq * 100,
                    MAX_MESSAGE + 1
                )
            })
            .collect::<String>();
        let mut s = session(&format!(
            "{}M OK ready\r\n{rows}M OK summary\r\n",
            READY.replace("3 EXISTS", "26 EXISTS")
        ));
        let page = s.page(None).unwrap();
        assert!(page.messages.is_empty());
        assert_eq!(page.skipped, 25);
        assert_eq!(page.next, Some(InboxId { uid: 200, ..ID }));
        assert!(!sent(s).contains("BODY.PEEK"));
    }

    #[test]
    fn bad_validity_and_ambiguous_metadata_never_advance_the_cursor() {
        for input in [
            READY.replace("UIDVALIDITY 71", "UIDVALIDITY 72"),
            READY.replace("UIDVALIDITY 71", "UIDVALIDITY 0"),
            READY.replace("UIDVALIDITY 71", "UIDVALIDITY 4294967296"),
            READY.replace("UIDVALIDITY 71", "UIDNEXT 71"),
            format!("{READY}* OK [UIDVALIDITY 71] duplicate\r\n"),
        ] {
            let mut s = session(&format!("{input}M OK ready\r\n"));
            assert!(s.page(Some(ID)).is_err());
            assert!(!sent(s).contains("FETCH"));
        }
        for row in [
            "* 1 FETCH (UID 10 UID 11 RFC822.SIZE 1 FLAGS ())",
            "* 1 FETCH (UID 10 RFC822.SIZE 0 FLAGS () FLAGS (\\Seen))",
            "* 1 FETCH (FLAGS (KEY UID 10) RFC822.SIZE 1)",
            "* 1 FETCH (UID 10 RFC822.SIZE 1 FLAGS () MODSEQ (9))",
            "* 1 FETCH (UID 10 RFC822.SIZE 1 FLAGS ())\r\n* 1 FETCH (UID 11 RFC822.SIZE 1 FLAGS ())",
            "* 1 EXPUNGE",
            "* 1 FETCH (UID 10 RFC822.SIZE 1 FLAGS () BODY[] {4}",
            "* OTHER {5}",
            "* 1 FETCH (UID 10 RFC822.SIZE 1 FLAGS () RFC822.SIZE 1)",
        ] {
            let mut s = session(&format!(
                "{}M OK ready\r\n{row}\r\nM OK summary\r\n",
                READY.replace("3 EXISTS", "1 EXISTS")
            ));
            assert!(s.page(None).is_err());
            assert!(!sent(s).contains("BODY.PEEK"));
        }
    }

    #[test]
    fn write_preserves_other_flags_and_returns_observed_revision() {
        let mut s = session(&format!(
            "{VERSIONED}{WRITE}\
             * 2 FETCH (UID 901 FLAGS (\\Seen \\Answered) MODSEQ (41))\r\nM OK checked\r\n\
             * 2 FETCH (UID 901 MODSEQ (52))\r\nM OK updated\r\n\
             * 5 FETCH (UID 334 FLAGS ())\r\n\
             * 2 FETCH (MODSEQ (53) UID 901 FLAGS (\\Flagged))\r\nM OK readback\r\n"
        ));
        assert_eq!(
            s.store_flag(ID, InboxFlag::Flagged, true, Some(41))
                .unwrap(),
            (false, true, Some(53))
        );
        let commands = sent(s);
        assert_eq!(commands.matches("STORE ").count(), 1);
        assert!(
            commands.contains("M UID STORE 901 (UNCHANGEDSINCE 41) +FLAGS.SILENT (\\Flagged)\r\n")
        );
        assert!(commands.ends_with("M UID FETCH 901 (UID FLAGS MODSEQ)\r\n"));
        assert!(!commands.contains("\\Deleted") && !commands.contains("EXPUNGE"));
    }

    #[test]
    fn unversioned_server_removes_only_seen_and_checks_the_result() {
        let mut s = session(&format!(
            "{READY}{WRITE}\
             * 1 FETCH (UID 901 FLAGS (\\Seen \\Flagged))\r\nM OK checked\r\nM OK stored\r\n\
             * 1 FETCH (FLAGS (\\Flagged) UID 901)\r\nM OK confirmed\r\n"
        ));
        assert_eq!(
            s.store_flag(ID, InboxFlag::Seen, false, None).unwrap(),
            (false, true, None)
        );
        assert!(sent(s).contains("M UID STORE 901 -FLAGS.SILENT (\\Seen)\r\n"));
    }

    #[test]
    fn updates_require_the_right_mailbox_permission_uid_and_revision() {
        for (setup, revision) in [
            (
                format!(
                    "{}{WRITE}",
                    READY.replace("UIDVALIDITY 71", "UIDVALIDITY 72")
                ),
                None,
            ),
            (
                format!("{READY}{}", WRITE.replace("READ-WRITE", "READ-ONLY")),
                None,
            ),
            (format!("{READY}{}", WRITE.replace("\\Seen ", "")), None),
            (format!("{READY}{WRITE}M OK vanished\r\n"), None),
            (
                format!("{READY}{WRITE}* 1 FETCH (UID 900 FLAGS ())\r\nM OK other\r\n"),
                None,
            ),
            (format!("{READY}{WRITE}"), Some(12)),
            (format!("{VERSIONED}{WRITE}"), None),
            (
                format!(
                    "{VERSIONED}{WRITE}* 2 FETCH (UID 901 FLAGS () MODSEQ (42))\r\nM OK stale\r\n"
                ),
                Some(41),
            ),
            (
                format!("{VERSIONED}{WRITE}* OK [UIDVALIDITY 99] changed\r\nM OK stale\r\n"),
                Some(41),
            ),
        ] {
            let mut s = session(&setup);
            assert!(s.store_flag(ID, InboxFlag::Seen, true, revision).is_err());
            assert!(!sent(s).contains("STORE "));
        }
        let mut s = session(&format!(
            "{READY}{WRITE}* 1 FETCH (UID 901 FLAGS (\\Seen))\r\nM OK already read\r\n"
        ));
        assert_eq!(
            s.store_flag(ID, InboxFlag::Seen, true, None).unwrap(),
            (true, false, None)
        );
        assert!(!sent(s).contains("STORE "));
    }

    #[test]
    fn modified_deleted_and_unconfirmed_changes_are_never_reported_as_success() {
        for reply in [
            "M OK [MODIFIED 901] conflict\r\n",
            "M NO reflectedsecret\r\n",
            "M OK stored\r\nM OK gone\r\n",
            "M OK stored\r\n* 2 FETCH (UID 901 FLAGS () MODSEQ (52))\r\nM OK wrong\r\n",
            "M OK stored\r\n* 2 FETCH (UID 900 FLAGS (\\Seen) MODSEQ (52))\r\nM OK wrong\r\n",
            "M OK stored\r\n* 2 FETCH (UID 901 FLAGS (\\Seen) MODSEQ (41))\r\nM OK stale\r\n",
        ] {
            let mut s = session(&format!(
                "{VERSIONED}{WRITE}* 1 FETCH (UID 901 FLAGS () MODSEQ (41))\r\nM OK found\r\n{reply}"
            ));
            let error = s
                .store_flag(ID, InboxFlag::Seen, true, Some(41))
                .unwrap_err();
            assert!(!error.contains("reflectedsecret"));
            assert_eq!(sent(s).matches("STORE ").count(), 1);
        }
    }
}
