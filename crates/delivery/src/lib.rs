#![forbid(unsafe_code)]
//! TLS-only delivery. These calls block. Run them on a worker with ephemeral credentials.

mod files;
mod inbox;
pub mod outgoing;

pub use files::{OutgoingFile, validate_files};
pub use inbox::{InboxFlag, InboxId, InboxMessage, InboxPage};

use lettre::{
    Address, Message, SmtpTransport, Transport,
    message::{MultiPart, SinglePart, header::ContentType},
    transport::smtp::authentication::{Credentials, Mechanism},
};
use serde::{Deserialize, Serialize};
use std::time::Duration;

const TIMEOUT: Duration = Duration::from_secs(20);
const MAX_MESSAGE: usize = 4 * 1024 * 1024;
const MAX_BATCH: usize = 16 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Account {
    pub email: String,
    /// Leave empty to use the email address as the login.
    pub username: String,
    pub imap_host: String,
    pub imap_port: u16,
    pub smtp_host: String,
    pub smtp_port: u16,
    /// Pass an access token for XOAUTH2. Other accounts use an app password.
    pub oauth: bool,
}

impl Default for Account {
    fn default() -> Self {
        Self {
            email: String::new(),
            username: String::new(),
            imap_host: String::new(),
            imap_port: 993,
            smtp_host: String::new(),
            smtp_port: 465,
            oauth: false,
        }
    }
}

impl Account {
    /// Keep the browser credential destinations identical in setup and delivery.
    pub fn browser(microsoft: bool, email: &str) -> Self {
        let (imap, smtp, port) = if microsoft {
            let domain = email.rsplit('@').next().unwrap_or("").to_ascii_lowercase();
            let consumer = matches!(
                domain.split('.').next(),
                Some("hotmail" | "live" | "outlook" | "msn")
            );
            (
                "outlook.office365.com",
                if consumer {
                    "smtp-mail.outlook.com"
                } else {
                    "smtp.office365.com"
                },
                587,
            )
        } else {
            ("imap.gmail.com", "smtp.gmail.com", 465)
        };
        Self {
            email: email.into(),
            imap_host: imap.into(),
            smtp_host: smtp.into(),
            smtp_port: port,
            oauth: true,
            ..Default::default()
        }
    }

    /// Validate both endpoints before requesting or using a credential.
    pub fn validate(&self) -> Result<(), String> {
        validate_mailbox(&self.email)?;
        check_host(&self.imap_host, self.imap_port)?;
        check_host(&self.smtp_host, self.smtp_port)?;
        if !matches!(self.smtp_port, 465 | 587) {
            return Err("Use SMTP port 465 for TLS or 587 for required STARTTLS.".into());
        }
        if self.oauth
            && ![false, true]
                .into_iter()
                .any(|ms| *self == Self::browser(ms, &self.email))
        {
            return Err("Choose Gmail or Outlook again to use browser sign-in.".into());
        }
        Ok(())
    }
}

/// A bounded snapshot of the latest 25 messages. MIME bytes remain untrusted.
#[derive(Default)]
pub struct Preview {
    pub messages: Vec<Vec<u8>>,
    pub skipped: usize,
}

fn login<'a>(account: &'a Account, secret: &str) -> Result<&'a str, String> {
    account.validate()?;
    let username = if account.username.is_empty() {
        &account.email
    } else {
        &account.username
    };
    if username.trim().is_empty()
        || username.len() > 512
        || username.chars().any(char::is_control)
        || secret.is_empty()
        || secret.len() > 8192
        || secret.chars().any(char::is_control)
    {
        return Err("Check the username and app password or access token.".into());
    }
    Ok(username)
}

fn check_host(host: &str, port: u16) -> Result<(), String> {
    let valid = host.len() <= 253
        && host.split('.').all(|label| {
            (1..=63).contains(&label.len())
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || c == b'-')
        });
    if !valid || port == 0 {
        return Err("Enter a server name without a URL, and a valid port.".into());
    }
    Ok(())
}

/// Fetch the most recent previews, newest first. Each message goes through the reader sandbox.
pub fn fetch(account: &Account, secret: &str) -> Result<Vec<Vec<u8>>, String> {
    Ok(fetch_with_stats(account, secret)?.messages)
}

/// Include the number of messages skipped due to size or mailbox changes.
pub fn fetch_with_stats(account: &Account, secret: &str) -> Result<Preview, String> {
    let page = fetch_page(account, secret, None)?;
    Ok(Preview {
        messages: page
            .messages
            .into_iter()
            .map(|message| message.bytes)
            .collect(),
        skipped: page.skipped,
    })
}

/// Read up to 25 Inbox entries. Pass the previous page's exclusive cursor for older mail.
pub fn fetch_page(
    account: &Account,
    secret: &str,
    before: Option<InboxId>,
) -> Result<InboxPage, String> {
    let user = login(account, secret)?;
    inbox::fetch(account, user, secret, before)
}

/// Explicitly change one Inbox flag. Bind the ID and its revision to the same account
/// that supplied them. After a network failure refresh before offering another change.
/// Returns the observed seen state, star and message revision in that order.
pub fn set_inbox_flag(
    account: &Account,
    secret: &str,
    id: InboxId,
    flag: InboxFlag,
    enabled: bool,
    expected_modseq: Option<u64>,
) -> Result<(bool, bool, Option<u64>), String> {
    let user = login(account, secret)?;
    inbox::set_flag(account, user, secret, id, flag, enabled, expected_modseq)
}

/// Validate the same bare address used for sign-in and the SMTP envelope.
pub fn validate_mailbox(address: &str) -> Result<(), String> {
    mailbox(address).map(drop)
}

fn mailbox(address: &str) -> Result<Address, String> {
    if address.len() > 254 || address.chars().any(|c| {
        c.is_control() || c.is_whitespace()
            || matches!(c, '\u{ad}' | '\u{61c}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}')
    }) {
        return Err("Enter one email address without a display name.".into());
    }
    address
        .parse()
        .map_err(|_| "Enter a valid email address.".into())
}

fn recipients(input: &str, required: bool) -> Result<Vec<Address>, String> {
    if input.is_empty() && !required {
        return Ok(Vec::new());
    }
    if input.len() > 32 * 1024 || input.chars().any(char::is_control) {
        return Err("Enter a single line of comma-separated email addresses.".into());
    }
    input
        .split(',')
        .map(|value| mailbox(value.trim_matches(' ')))
        .collect()
}

/// Preflight a draft using the same MIME and envelope checks as submission.
pub fn validate_message(
    from: &str,
    to: &str,
    cc: &str,
    bcc: &str,
    subject: &str,
    body: &str,
) -> Result<(), String> {
    validate_with_files(from, to, cc, bcc, subject, body, &[])
}

/// Preflight one immutable draft, including the exact attachment snapshots.
pub fn validate_with_files(
    from: &str,
    to: &str,
    cc: &str,
    bcc: &str,
    subject: &str,
    body: &str,
    files: &[OutgoingFile],
) -> Result<(), String> {
    message(from, to, cc, bcc, subject, body, files).map(drop)
}

fn message(
    from: &str,
    to: &str,
    cc: &str,
    bcc: &str,
    subject: &str,
    body: &str,
    files: &[OutgoingFile],
) -> Result<Message, String> {
    message_with_format(from, to, cc, bcc, subject, body, files, false)
}

#[allow(clippy::too_many_arguments)]
fn message_with_format(
    from: &str,
    to: &str,
    cc: &str,
    bcc: &str,
    subject: &str,
    body: &str,
    files: &[OutgoingFile],
    formatted: bool,
) -> Result<Message, String> {
    validate_files(files)?;
    if subject.len() > 900 || subject.chars().any(char::is_control) {
        return Err("Use a single subject line of up to 900 UTF-8 bytes.".into());
    }
    if body.len() > MAX_MESSAGE || body.contains('\0') {
        return Err("Use plain text up to 4 MiB without null characters.".into());
    }
    let to = recipients(to, true)?;
    let cc = recipients(cc, false)?;
    let bcc = recipients(bcc, false)?;
    if to.len() + cc.len() + bcc.len() > 100 {
        return Err("Use up to 100 recipients in total.".into());
    }
    let mut builder = Message::builder().from(mailbox(from)?.into());
    for address in to {
        builder = builder.to(address.into());
    }
    for address in cc {
        builder = builder.cc(address.into());
    }
    for address in bcc {
        // Lettre adds these addresses to the SMTP envelope and removes the Bcc header.
        builder = builder.bcc(address.into());
    }
    let builder = builder.subject(subject);
    if formatted {
        let alternative = MultiPart::alternative_plain_html(body.to_owned(), outgoing::html(body)?);
        if files.is_empty() {
            builder.multipart(alternative)
        } else {
            let mut mixed = MultiPart::mixed().multipart(alternative);
            for file in files {
                mixed = mixed.singlepart(file.part()?);
            }
            builder.multipart(mixed)
        }
    } else if files.is_empty() {
        builder
            .header(ContentType::TEXT_PLAIN)
            .body(body.to_owned())
    } else {
        let mut mixed = MultiPart::mixed().singlepart(SinglePart::plain(body.to_owned()));
        for file in files {
            mixed = mixed.singlepart(file.part()?);
        }
        builder.multipart(mixed)
    }
    .map_err(|_| "Check the sender, recipient and message text.".into())
}

fn smtp_builder(
    account: &Account,
    secret: &str,
) -> Result<lettre::transport::smtp::SmtpTransportBuilder, String> {
    let host = &account.smtp_host;
    let user = login(account, secret)?;
    let builder = match account.smtp_port {
        465 => SmtpTransport::relay(host),
        587 => SmtpTransport::starttls_relay(host),
        _ => return Err("Use SMTP port 465 for TLS or 587 for required STARTTLS.".into()),
    }
    .map_err(|_| "Could not initialize SMTP TLS.")?;
    let mechanisms = if account.oauth {
        vec![Mechanism::Xoauth2]
    } else {
        // Lettre chooses one advertised mechanism before sending a credential.
        vec![Mechanism::Plain, Mechanism::Login]
    };
    Ok(builder
        .timeout(Some(TIMEOUT))
        .authentication(mechanisms)
        .credentials(Credentials::new(user.to_owned(), secret.to_owned())))
}

/// Submit one plain-text message. An interrupted submission can have an unknown outcome.
/// Check the provider before retrying to avoid duplicate deliveries.
pub fn send(
    account: &Account,
    secret: &str,
    to: &str,
    subject: &str,
    body: &str,
) -> Result<(), String> {
    mailbox(to)?;
    send_many(account, secret, to, "", "", subject, body)
}

/// Submit one message to up to 100 comma-separated bare addresses across To, Cc and Bcc.
/// At least one To address is required. The envelope includes Bcc, the wire headers omit it.
pub fn send_many(
    account: &Account,
    secret: &str,
    to: &str,
    cc: &str,
    bcc: &str,
    subject: &str,
    body: &str,
) -> Result<(), String> {
    send_with_files(account, secret, to, cc, bcc, subject, body, &[])
}

/// Submit exactly the selected snapshots. No file is reopened at send time.
#[allow(clippy::too_many_arguments)]
pub fn send_with_files(
    account: &Account,
    secret: &str,
    to: &str,
    cc: &str,
    bcc: &str,
    subject: &str,
    body: &str,
    files: &[OutgoingFile],
) -> Result<(), String> {
    let mail = message(&account.email, to, cc, bcc, subject, body, files)?;
    send_mail(account, secret, mail)
}

fn send_mail(account: &Account, secret: &str, mail: Message) -> Result<(), String> {
    let transport = smtp_builder(account, secret)?.build();
    transport.send(&mail).map_err(|error| {
        if error.is_tls() {
            "SMTP TLS failed. Check the server name, certificate and port."
        } else if error.is_transient() || error.is_permanent() {
            "SMTP rejected this request. Check the account and recipient."
        } else {
            "Could not confirm submission. Check delivery before retrying."
        }
        .to_owned()
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    const FROM: &str = "demo@example.invalid";
    const TO: &str = "reader@example.invalid";

    #[test]
    fn passwords_and_server_names_reject_command_or_endpoint_injection() {
        let account = Account {
            email: FROM.into(),
            imap_host: "imap.example.invalid".into(),
            smtp_host: "smtp.example.invalid".into(),
            ..Default::default()
        };
        assert_eq!(login(&account, "demo").unwrap(), FROM);
        for secret in ["", "bad\r\nM NOOP", "abc\x01extra", &"X".repeat(8193)] {
            assert!(login(&account, secret).is_err());
        }
        for host in [
            "imap://example.invalid",
            "host:443",
            "imap\r\n",
            "a..b",
            "-x",
            "user@host",
        ] {
            assert!(check_host(host, 993).is_err());
        }
        assert!(check_host("imap.example.invalid", 993).is_ok());
        assert!(check_host("imap.example.invalid", 0).is_err());
    }

    #[test]
    fn browser_credentials_require_exact_provider_settings_for_both_protocols() {
        for microsoft in [false, true] {
            let account = Account::browser(microsoft, FROM);
            assert_eq!(login(&account, "synthetic").unwrap(), FROM);
            assert!(smtp_builder(&account, "synthetic").is_ok());
            for change in [
                Account {
                    imap_host: "imap.example.invalid".into(),
                    ..account.clone()
                },
                Account {
                    smtp_host: "smtp.example.invalid".into(),
                    ..account.clone()
                },
                Account {
                    imap_port: 143,
                    ..account.clone()
                },
                Account {
                    smtp_port: if microsoft { 465 } else { 587 },
                    ..account.clone()
                },
                Account {
                    username: "other@example.invalid".into(),
                    ..account.clone()
                },
            ] {
                assert!(login(&change, "synthetic").is_err());
                assert!(smtp_builder(&change, "synthetic").is_err());
            }
        }
    }

    #[test]
    fn preflight_rejects_hidden_address_controls_across_the_envelope() {
        assert!(validate_message(FROM, TO, TO, TO, "Hello", "Hi").is_ok());
        for hidden in [
            '\u{ad}', '\u{61c}', '\u{202e}', '\u{200b}', '\u{2066}', '\u{feff}',
        ] {
            let text = format!("u{hidden}ser@example.invalid");
            assert!(validate_mailbox(&text).is_err());
            assert!(validate_message(&text, TO, "", "", "", "").is_err());
            assert!(validate_message(FROM, &text, "", "", "", "").is_err());
            assert!(validate_message(FROM, TO, &text, "", "", "").is_err());
            assert!(validate_message(FROM, TO, "", &text, "", "").is_err());
        }
    }

    #[test]
    fn submission_rejects_header_and_envelope_injection_before_dialing() {
        for text in [
            "a@example.invalid\r\nBcc: other@example.invalid",
            "a@b\0",
            "x\u{85}y",
        ] {
            assert!(validate_message(FROM, TO, text, "", "", "").is_err());
            assert!(validate_message(FROM, TO, "", text, "", "").is_err());
            assert!(validate_message(FROM, TO, "", "", text, "").is_err());
            assert!(validate_message(text, TO, "", "", "", "").is_err());
        }
        assert!(
            validate_message(FROM, TO, "", "", "subject", &"a".repeat(MAX_MESSAGE + 1)).is_err()
        );
        assert!(validate_message(FROM, TO, "", "", "", "body\0").is_err());
    }

    #[test]
    fn recipients_require_one_to_and_a_bounded_address_list() {
        for invalid in [
            "",
            " ",
            "name <reader@example.invalid>",
            "wrong",
            ",",
            "x@a.test,",
            "a@b.test,,d@test.invalid",
        ] {
            assert!(validate_message(FROM, invalid, TO, TO, "Subject", "").is_err());
        }
        let many = vec![TO; 100].join(",");
        assert!(validate_message(FROM, &many, "", "", "Hello", "Hi").is_ok());
        assert!(validate_message(FROM, &many, "", TO, "Hello", "Hi").is_err());
    }

    #[test]
    fn bcc_stays_in_the_envelope_and_out_of_wire_headers() {
        let msg = message(
            FROM,
            "a@example.invalid, b@example.invalid",
            "c@example.invalid, d@example.invalid",
            "blind@example.invalid, private@example.invalid",
            "Reiseplan – 確認",
            "Hello\r\n.<b>Plain text</b>\r\n",
            &[],
        )
        .unwrap();
        let mut envelope: Vec<String> = msg
            .envelope()
            .to()
            .iter()
            .map(ToString::to_string)
            .collect();
        envelope.sort();
        assert_eq!(
            envelope,
            ["a", "b", "blind", "c", "d", "private"].map(|s| format!("{s}@example.invalid"))
        );
        let wire = String::from_utf8(msg.formatted())
            .unwrap()
            .to_ascii_lowercase();
        let (headers, _) = wire.split_once("\r\n\r\n").unwrap();
        for public in ["a", "b", "c", "d"] {
            assert!(headers.contains(&format!("{public}@example.invalid")));
        }
        for hidden in ["bcc:", "blind@example.invalid", "private@example.invalid"] {
            assert!(!headers.contains(hidden));
        }
        assert!(headers.contains("content-type: text/plain"));
    }

    #[test]
    fn multipart_carries_only_the_selected_bytes_and_keeps_bcc_private() {
        use base64::{Engine, engine::general_purpose::STANDARD};
        let payload = b"\0\xff.\r\nBcc: embedded@example.invalid\r\n--boundary\r\n".repeat(12);
        let picked = OutgoingFile::from_bytes("photo.bin", payload.clone()).unwrap();
        let second =
            OutgoingFile::from_bytes("Öppet möte.txt", b"line 1\nline 2".to_vec()).unwrap();
        let files = [picked, second];
        let hidden = "blind@example.invalid";
        validate_with_files(
            FROM,
            TO,
            "copy@example.invalid",
            hidden,
            "Review",
            "Visible",
            &files,
        )
        .unwrap();
        let msg = message(
            FROM,
            TO,
            "copy@example.invalid",
            hidden,
            "Review",
            "Visible",
            &files,
        )
        .unwrap();
        assert!(msg.envelope().to().iter().any(|a| a.to_string() == hidden));
        let wire = String::from_utf8(msg.formatted()).unwrap();
        assert!(!wire.contains(hidden) && !wire.to_lowercase().contains("bcc:"));
        assert!(wire.contains("Content-Type: multipart/mixed"));
        assert!(wire.contains("Content-Type: text/plain; charset=utf-8"));
        assert!(wire.contains("\r\n\r\nVisible\r\n"));
        assert!(wire.contains("filename=\"photo.bin\""));
        assert!(wire.contains("%C3%96ppet%20m%C3%B6te.txt"));
        assert_eq!(wire.matches("Content-Disposition: attachment;").count(), 2);
        assert_eq!(
            wire.matches("Content-Type: application/octet-stream")
                .count(),
            2
        );
        let encoded = wire
            .split("Content-Transfer-Encoding: base64\r\n\r\n")
            .skip(1);
        let recovered: Vec<_> = encoded
            .map(|part| {
                let (data, _) = part.split_once("\r\n--").unwrap();
                assert!(data.lines().all(|line| line.len() <= 76));
                STANDARD.decode(data.replace("\r\n", "")).unwrap()
            })
            .collect();
        assert_eq!(recovered, [payload, b"line 1\nline 2".to_vec()]);
    }

    #[test]
    fn multipart_preflight_rejects_bad_lists_before_opening_a_connection() {
        let file = OutgoingFile::from_bytes("empty.bin", vec![]).unwrap();
        let files = vec![file; 9];
        assert!(validate_with_files(FROM, TO, "", "", "", "", &files).is_err());
        assert!(validate_with_files(FROM, TO, "", "", "line\nbreak", "", &files[..1]).is_err());
        assert!(validate_with_files(FROM, TO, "", "", "", "bad\0", &files[..1]).is_err());
        let a = Account {
            email: FROM.into(),
            ..Account::default()
        };
        assert_eq!(
            send_with_files(&a, "example", TO, "", "", "", "", &files),
            validate_files(&files)
        );
    }

    #[test]
    fn credentials_and_custom_tls_settings_stay_off_the_wire_for_unsafe_ports() {
        let mut account = Account {
            email: FROM.into(),
            imap_host: "imap.example.invalid".into(),
            smtp_host: "smtp.example.invalid".into(),
            ..Default::default()
        };
        for port in [25, 0, 2525] {
            account.smtp_port = port;
            assert!(smtp_builder(&account, "fake").is_err());
        }
        for port in [465, 587] {
            for oauth in [false, true] {
                account.smtp_port = port;
                account.oauth = oauth;
                // Builder validation only. The transport is dropped before opening any socket.
                assert_eq!(smtp_builder(&account, "fake").is_ok(), !oauth);
            }
        }
    }

    #[test]
    fn refusing_starttls_stops_submission_before_authentication() {
        use std::{
            io::{BufRead, BufReader, Write},
            net::TcpListener,
        };
        // An in-process listener on a disposable port. Only synthetic data.
        let server = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let account = Account {
            email: FROM.into(),
            imap_host: "imap.example.invalid".into(),
            smtp_host: "127.0.0.1".into(),
            smtp_port: 587,
            ..Default::default()
        };
        let transport = smtp_builder(&account, "synthetic-only")
            .unwrap()
            .port(server.local_addr().unwrap().port())
            .timeout(Some(Duration::from_secs(3)))
            .build();
        let peer = std::thread::spawn(move || {
            let (mut socket, _) = server.accept().unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            socket.write_all(b"220 example.invalid ESMTP\r\n").unwrap();
            let mut reader = BufReader::new(socket.try_clone().unwrap());
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            assert!(line.starts_with("EHLO "));
            socket
                .write_all(b"250-example.invalid\r\n250 AUTH PLAIN LOGIN\r\n")
                .unwrap();
            loop {
                line.clear();
                if reader.read_line(&mut line).unwrap_or_default() == 0 {
                    break;
                }
                match line.as_str() {
                    "QUIT\r\n" => break,
                    "STARTTLS\r\n" => socket.write_all(b"454 TLS unavailable\r\n").unwrap(),
                    _ => panic!("unexpected command after TLS refusal"),
                }
            }
        });
        let mail = message(FROM, TO, "", "", "Synthetic", "Preview", &[]).unwrap();
        assert!(transport.send(&mail).is_err());
        peer.join().unwrap();
    }
}
