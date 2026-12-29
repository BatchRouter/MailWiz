# MailWiz delivery preview

Use a separate profile for each mailbox. Enter the provider’s exact IMAP and SMTP hosts, your email address and the provider’s login name. An empty login name uses the email address. Confirm the hosts before entering a secret. The servers receive the credentials for that account. For an internationalized hostname use its ASCII DNS form. A provider can require an app password, an approved OAuth application or administrator permission for IMAP and SMTP.

| Service | Port | Protection |
| --- | ---: | --- |
| IMAP | 993 by default | TLS from the first byte. A custom port must also speak implicit TLS. |
| SMTP submission | 465 | TLS from the first byte |
| SMTP submission | 587 | STARTTLS is required before authentication and message submission |

The operating system checks the certificate chain and hostname. Both connections require TLS 1.2 or newer. A rejected certificate, unavailable STARTTLS or failed sign-in stops the request. MailWiz keeps TLS enabled on retries. Use the provider’s submission service, including when a local mail server also offers port 25. [RFC 8314](https://www.rfc-editor.org/rfc/rfc8314.html) · [Lettre SMTP transport](https://docs.rs/lettre/0.11.27/lettre/struct.SmtpTransport.html) · [Native TLS connector](https://docs.rs/native-tls/latest/native_tls/struct.TlsConnectorBuilder.html)

For password accounts, supply a provider-issued app password if available. The IMAP client chooses SASL PLAIN when advertised. It can use quoted LOGIN for ASCII credentials when the provider permits it. The SMTP library chooses an advertised PLAIN or LOGIN mechanism. For OAuth accounts, pass a current access token authorized for the requested service. Both operations select XOAUTH2 exclusively. Token issuance, refresh and revocation belong to the sign-in flow. The IMAP client checks for SASL-IR before including an initial response. A rejection closes the session. [Gmail XOAUTH2 protocol](https://developers.google.com/workspace/gmail/imap/xoauth2-protocol) · [RFC 4959](https://www.rfc-editor.org/rfc/rfc4959.html) · [Lettre authentication mechanisms](https://docs.rs/lettre/0.11.27/lettre/transport/smtp/authentication/enum.Mechanism.html)

## Read the inbox

Checks are manual by default. Users may [enable timed checks](guide.md#connect-an-account) for the current session. A refresh examines the latest 25 entries of INBOX, newest first. MailWiz opens the mailbox read-only with EXAMINE and requests message size and UID together. The subsequent UID FETCH uses BODY.PEEK to preserve unread state, even when another device deletes a message during refresh. MailWiz skips vanished messages, empty messages, messages over 4 MiB and messages that would exceed the 16 MiB batch limit. A later refresh repeats this window. This preview supports inbox snapshots only. Mailbox history, other folders, server flag edits and background push remain future work. [RFC 9051, EXAMINE](https://www.rfc-editor.org/rfc/rfc9051.html#section-6.3.3) · [FETCH](https://www.rfc-editor.org/rfc/rfc9051.html#section-6.4.5)

The adapter separates protocol responses from literal message bytes. It accepts a body only when the byte count matches the request and exactly one matching UID appears across the fields before and after the literal. Metadata is limited to 16 KiB per line and 512 KiB per session. A malformed or incompatible server response ends the operation. Message bytes remain untrusted through handoff to the reader. TLS protects transport to the configured server. Sender identity, attachments and message content need independent checks.

## Send a message

Enter a sender address on the account and at least one recipient in To. To, Cc and Bcc accept comma-separated email addresses such as `alex@example.invalid, dev@example.invalid`. The current limit is 100 total recipients. Use bare addresses and a single subject line of up to 900 UTF-8 bytes. The plain-text body allows up to 4 MiB. The sender and every field are validated before connecting.

Lettre includes Bcc addresses in the delivery envelope and removes the Bcc header from the submitted MIME bytes. An address also entered in To or Cc remains visible. The SMTP server can see every recipient. Submission success means the server accepted the message. An interrupted submission can have an unknown outcome. Check the provider before retrying to avoid duplicate deliveries. This adapter does not append a copy to Sent. Some providers save it automatically. [Lettre message builder](https://docs.rs/lettre/0.11.27/lettre/message/struct.MessageBuilder.html#method.keep_bcc) · [RFC 5321](https://www.rfc-editor.org/rfc/rfc5321.html)

## Integration and verification

Run the blocking API off the UI thread. Use one immutable account snapshot for a request, bind credentials to that snapshot and discard stale results after switching accounts. Both protocols use a 20-second socket timeout. IMAP also caps socket reads and writes at the time remaining in a two-minute budget starting with the TLS handshake. This includes partial records and message literals. DNS resolution, TCP setup and operating system certificate checks can extend total wall time. SMTP has a per-operation timeout, so slow responses can extend a submission.

- Call `Account::validate()` before sign-in. Delivery checks both hostnames, ports and the sender again before using a credential. Browser sign-in requires a complete Gmail or Microsoft preset, including the default username.
- Use `validate_message(from, to, cc, bcc, subject, body)` before starting submission. It builds the same envelope and MIME message locally as submission. Sender and recipient fields reject invisible direction overrides and zero-width formatting characters.
- `fetch_with_stats(&account, secret)` returns unparsed message bytes and the number skipped. `fetch` returns the message list alone.
- `send_many(&account, secret, to, cc, bcc, subject, body)` submits one message. `send` takes one recipient. Both require an explicit user action.
- The serializable account configuration holds only connection and identity fields. Supply the secret separately and clear the caller’s temporary copy after use. The IMAP authentication buffers use zeroizing wrappers. Library and operating system buffers may hold temporary copies. Errors omit remote response text and credentials.
- Keep provider-supplied diagnostics and raw mail out of logs. Run the synthetic tests below in a new checkout. They use in-memory IMAP transcripts, local SMTP serialization and a disposable loopback SMTP listener. The listener advertises password authentication and refuses TLS. The test rejects any attempt to send credentials or message bytes after the refusal. All account names, addresses, tokens and message bodies are invented.

```sh
cargo fmt --manifest-path crates/delivery/Cargo.toml -- --check
cargo test --locked --manifest-path crates/delivery/Cargo.toml
cargo clippy --locked --manifest-path crates/delivery/Cargo.toml --all-targets -- -D warnings
```

The synthetic tests cover IMAP control and literal limits, socket deadlines, conflicting UIDs, mailbox changes, authentication choices, redacted errors, provider endpoint restrictions, recipient validation and Bcc removal from wire headers. Provider acceptance, certificate-chain interoperability, sent-folder behavior and delivery require separate tests with an authorized disposable account.
