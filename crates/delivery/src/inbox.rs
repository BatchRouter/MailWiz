use super::{Account, MAX_BATCH, MAX_MESSAGE, Preview, TIMEOUT};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use native_tls::{Protocol, TlsConnector};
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

pub(super) fn fetch(account: &Account, user: &str, secret: &str) -> Result<Preview, String> {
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
    let result = session.preview(user, secret, account.oauth)?;
    // Close even if the server doesn't send its final BYE. No mailbox writes are outstanding.
    let _ = session.command("M LOGOUT");
    Ok(result)
}

// One outstanding command at a time. A literal is accepted only within a requested
// FETCH and consumed by byte count, even when its MIME body looks like protocol text.
struct Session<S> {
    io: BufReader<S>,
    control_left: usize,
    payload_left: usize,
    started: Instant,
}

impl<S: Read + Write> Session<S> {
    fn new(stream: S) -> Self {
        Self {
            io: BufReader::new(stream),
            control_left: MAX_METADATA,
            payload_left: MAX_BATCH,
            started: Instant::now(),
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
    ) -> Result<(), String> {
        loop {
            let line = self.line()?;
            if line == "M OK" || line.starts_with("M OK ") {
                return Ok(());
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
        self.responses(AUTH, |_, _| Ok(()))
    }

    fn preview(&mut self, user: &str, secret: &str, oauth: bool) -> Result<Preview, String> {
        self.authenticate(user, secret, oauth)?;
        self.command("M EXAMINE INBOX")?;
        let mut exists = None;
        self.responses("Cannot examine the inbox in read-only mode.", |_, line| {
            if let Some(count) = line.strip_suffix(" EXISTS") {
                exists = Some(
                    count
                        .strip_prefix("* ")
                        .ok_or(PROTOCOL)?
                        .parse::<u32>()
                        .map_err(|_| PROTOCOL)?,
                );
            }
            Ok(())
        })?;
        let count = exists.ok_or(PROTOCOL)?;
        let mut out = Preview::default();
        if count == 0 {
            return Ok(out);
        }
        let start = count.saturating_sub(COUNT - 1).max(1);
        self.command(&format!("M FETCH {start}:{count} (UID RFC822.SIZE)"))?;
        let mut items = Vec::new();
        self.responses("Could not read the inbox summary.", |_, line| {
            let Some((seq, args)) = fetch_fields(line) else {
                return Ok(());
            };
            if line.ends_with('}') {
                return Err(PROTOCOL.into());
            }
            if let Some(size) = number(args, "RFC822.SIZE") {
                let uid = number(args, "UID").filter(|&n| n != 0).ok_or(PROTOCOL)?;
                if (start..=count).contains(&seq) && items.len() < COUNT as usize {
                    items.push((uid, size));
                }
            }
            Ok(())
        })?;
        // UIDs remain stable when another device expunges mail between the
        // metadata command and a body request. Sequence numbers can shift.
        items.sort_unstable_by_key(|&(uid, _)| std::cmp::Reverse(uid));
        items.dedup_by_key(|item| item.0);
        out.skipped = (count - start + 1) as usize - items.len();
        for (uid, size) in items {
            let size = size as usize;
            if size == 0 || size > MAX_MESSAGE || size > self.payload_left {
                out.skipped += 1;
                continue;
            }
            if let Some(message) = self.body(uid, size)? {
                out.messages.push(message);
            } else {
                out.skipped += 1;
            }
        }
        Ok(out)
    }

    fn body(&mut self, uid: u32, size: usize) -> Result<Option<Vec<u8>>, String> {
        self.command(&format!("M UID FETCH {uid} (BODY.PEEK[]<0.{size}>)"))?;
        let mut message = None;
        self.responses("Could not retrieve an inbox message.", |session, line| {
            let Some(prefix) = line.strip_suffix('}') else {
                if fetch_fields(line).is_some() && line.contains('{') {
                    return Err(PROTOCOL.into());
                }
                return Ok(());
            };
            let (attrs, literal) = prefix.rsplit_once('{').ok_or(PROTOCOL)?;
            let (_, args) = fetch_fields(attrs).ok_or(PROTOCOL)?;
            let n = literal.parse::<usize>().map_err(|_| PROTOCOL)?;
            if message.is_some()
                || n != size
                || !(args.ends_with("BODY[]<0> ") || args.ends_with("BODY[] "))
            {
                return Err(PROTOCOL.into());
            }
            session.payload_left = session.payload_left.checked_sub(n).ok_or(PROTOCOL)?;
            let mut bytes = vec![0; n];
            session.io.read_exact(&mut bytes).map_err(|_| IO)?;
            let tail = session.line()?;
            // UID may follow the literal. Require exactly one UID across both
            // fragments, so conflicting attributes cannot select another message.
            let fields = format!("{args} {tail}");
            if !tail.ends_with(')')
                || fields
                    .split_ascii_whitespace()
                    .filter(|&field| field == "UID")
                    .count()
                    != 1
                || number(&fields, "UID") != Some(uid)
            {
                return Err(PROTOCOL.into());
            }
            message = Some(bytes);
            Ok(())
        })?;
        Ok(message)
    }
}

fn fetch_fields(line: &str) -> Option<(u32, &str)> {
    let (seq, attrs) = line.strip_prefix("* ")?.split_once(" FETCH (")?;
    Some((seq.parse().ok()?, attrs))
}

fn number(fields: &str, key: &str) -> Option<u32> {
    let mut fields = fields.trim_end_matches(')').split_ascii_whitespace();
    fields.find(|field| *field == key)?;
    fields.next()?.parse().ok()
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
            "* OK Hello\r\n* CAPABILITY IMAP4rev1 AUTH=PLAIN\r\nM OK caps\r\n+ \r\nM OK signed in\r\n{input}"
        ))
    }

    #[test]
    fn read_only_binary_preview_skips_oversize_and_preserves_wire_bytes() {
        let first = "* 9 FETCH (UID 12 FLAGS (\\Seen))\r\nM OK fake\r\n";
        let second = "Two";
        let mut s = script(&format!(
            "* 34 EXISTS\r\nM OK [READ-ONLY] ready\r\n\
             * 32 FETCH (RFC822.SIZE {} UID 504)\r\n\
             * 33 FETCH (UID 507 RFC822.SIZE {})\r\n\
             * 34 FETCH (UID 509 RFC822.SIZE {})\r\n\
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
        let preview = s.preview("demo", "password", false).unwrap();
        assert_eq!(preview.messages, [first.as_bytes(), second.as_bytes()]);
        assert_eq!(preview.skipped, 23);
        let sent = String::from_utf8(s.io.into_inner().sent).unwrap();
        assert!(sent.contains("M EXAMINE INBOX\r\nM FETCH 10:34 (UID RFC822.SIZE)\r\n"));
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
            "* 3 EXISTS\r\nM OK ready\r\n* 1 FETCH (UID 9 RFC822.SIZE 7)\r\n\
             * 2 FETCH (UID 10 RFC822.SIZE 3)\r\n* 3 FETCH (UID 11 RFC822.SIZE 3)\r\n\
             M OK seen\r\n* 3 EXPUNGE\r\nM OK body\r\n\
             * 2 FETCH (UID 10 BODY[]<0> {3}\r\nxyz)\r\nM OK body\r\n",
        );
        s.payload_left = 7;
        let result = s.preview("demo", "password", false).unwrap();
        assert_eq!(result.skipped, 2);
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
        let preview = s.preview("demo", "secret", false).unwrap();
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
        assert!(
            script("* EXISTS\r\nM OK read\r\n")
                .preview("demo", "fake", false)
                .is_err()
        );
        let mut limited = session("* OK abc\r\n");
        limited.control_left = 8;
        assert!(limited.line().is_err());
        let mut late = session("* OK ready\r\n");
        late.started -= Duration::from_secs(121);
        assert!(late.line().is_err());
    }
}
