# MailWiz security and privacy

MailWiz 0.1.2 is a developer preview. Test with disposable accounts and copies of messages. Report suspected security defects through GitHub private vulnerability reporting when available. Do not attach real mail, login credentials, sensitive screenshots or tokens to a public issue.

## Opening mail

1. A local file or IMAP response enters a bounded worker. Raw MIME goes to an embedded Rust decoder compiled to WebAssembly. A message cannot choose the module.
2. The host checks the module's imports and instantiates a fresh Wasmi store with no imports, no WASI, no filesystem, network, OS handles or credentials. Linear memory is capped at 64 MiB with a separate instruction fuel limit. One mbox file shares one invocation. Input is limited to 4 MiB, and JSON output to 6 MiB.
3. The host validates the returned memory range and decodes a typed result. A failure stops this read. There is no fallback to a native MIME decoder, HTML webview or external attachment viewer.
4. The UI displays selectable text. Sender HTML, CSS, fonts, scripts and image URLs never enter an active renderer. Attachment names and MIME types are untrusted metadata. The preview does not extract or execute files. Calendar imports are a separate bounded native parser with no alarm, RSVP or remote-resource execution.
5. The modules in the repository are built from the accompanying source. The build checksum detects mismatched artifacts. The independently rebuilt decoder also runs the test corpus in CI. A hash in the same repository cannot establish the trustworthiness of a compromised build.

This isolates the MIME and HTML decoder within the application process. MailWiz is not an antivirus scanner or an operating-system virtual machine. Bugs in the runtime, platform font stack, TLS and protocol libraries, native calendar parser, UI, operating system or storage code are still possible. The limits reduce exposure to resource exhaustion. They cannot promise immunity from malicious mail. The app does not verify DKIM, SPF, S/MIME or OpenPGP, authenticate sender names or detect all phishing. Even copying text or following a link in another application may expose information.

## Submission recovery

The desktop validates addresses and constructs the message locally before review. SMTP runs only after a separate confirmation. A durable Windows profile is saved with a pending marker before the worker starts. Losing the response, closing unexpectedly or failing to persist the final state leaves a conservative delivery check on restart. The marker is session-only on other platforms. SMTP has no transaction shared with the local profile, so verify delivery with the provider before retrying. Accepted messages awaiting local space have a filing action that never calls SMTP.

The host bounds the file read on the opened handle. A batch that would exceed 2,500 records, the 32 MiB search and calendar budget or the 56 MiB message storage budget is rejected before changing the local list. The serialized profile has a separate 80 MiB cap. Existing data remains available for local cleanup. These limits reduce resource pressure and do not bound total application memory.

## Server and local boundaries

Provider access happens outside the decoder. Account setup uses local domain hints. Sign-in requires an explicit action. Optional timed inbox checks use already connected sessions while viewing mail. They stop after a failed check or a new connection. Browser OAuth uses PKCE and state with a loopback callback. The mail preview uses read-only IMAP commands, even when the provider requires broad permissions. There is no refresh-token store. A session can expire. SMTP submission needs a separate review action. TLS protects transport to a configured server, not end-to-end content. Only use mail servers you trust. A malicious configured server can see the credentials supplied to it.

When you select a Google Desktop JSON file, MailWiz reads up to 64 KiB plus one byte for overflow detection. It accepts installed-app registrations with loopback redirects and fixed service metadata. It never uses an imported URL to authorize, exchange a token or deliver mail. Use a file you trust and protect the original separately. A manually supplied public ID can be saved with the connected account. Forget removes that ID. Application secrets and the original JSON stay outside the profile.

Windows uses per-user DPAPI for the local snapshot. Credentials are excluded from serialization. No plaintext fallback is used if protection fails. Memory, crash dumps, clipboard, file exports, screenshots, OS backups and other software running under your login are outside this guarantee. The preview does not erase the provider's copy when you delete local mail.

Review [research and hardening priorities](docs/research.md), [reader limits](docs/reader.md) and [provider setup](docs/providers.md) before connecting any account.
