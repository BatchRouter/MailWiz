# MailWiz security and privacy

MailWiz 0.1.0 is a developer preview. Test with disposable accounts and copies of messages. Report suspected security defects through GitHub private vulnerability reporting when available. Do not attach real mail, login credentials, sensitive screenshots or tokens to a public issue.

## Opening mail

1. A local file or IMAP response enters a bounded worker. Raw MIME goes to an embedded Rust decoder compiled to WebAssembly. A message cannot choose the module.
2. The host checks the module's imports and instantiates a fresh Wasmi store with no imports, no WASI, no filesystem, network, OS handles or credentials. Linear memory is capped at 64 MiB with a separate instruction fuel limit. One mbox file shares one invocation. Input is limited to 4 MiB, and JSON output to 6 MiB.
3. The host validates the returned memory range and decodes a typed result. A failure stops this read. There is no fallback to a native MIME decoder, HTML webview or external attachment viewer.
4. The UI displays selectable text. Sender HTML, CSS, fonts, scripts and image URLs never enter an active renderer. Attachment names and MIME types are untrusted metadata. The preview does not extract or execute files. Calendar imports are a separate bounded native parser with no alarm, RSVP or remote-resource execution.
5. The modules in the repository are built from the accompanying source. The build checksum detects mismatched artifacts. The independently rebuilt decoder also runs the test corpus in CI. A hash in the same repository cannot establish the trustworthiness of a compromised build.

This isolates the MIME and HTML decoder within the application process. MailWiz is not an antivirus scanner or an operating-system virtual machine. Bugs in the runtime, platform font stack, TLS and protocol libraries, native calendar parser, UI, operating system or storage code are still possible. The limits reduce exposure to resource exhaustion. They cannot promise immunity from malicious mail. The app does not verify DKIM, SPF, S/MIME or OpenPGP, authenticate sender names or detect all phishing. Even copying text or following a link in another application may expose information.

## Server and local boundaries

Provider access happens outside the decoder, only for explicit account and send operations. Browser OAuth uses PKCE and state with a loopback callback. The mail preview uses read-only IMAP commands, even when the provider requires broad permissions. There is no refresh-token store. A session can expire. SMTP submission needs a separate review action. TLS protects transport to a configured server, not end-to-end content. Only use mail servers you trust. A malicious configured server can see the credentials supplied to it.

Windows uses per-user DPAPI for the local snapshot. Credentials are excluded from serialization. No plaintext fallback is used if protection fails. Memory, crash dumps, clipboard, file exports, screenshots, OS backups and other software running under your login are outside this guarantee. The preview does not erase the provider's copy when you delete local mail.

Review [research and hardening priorities](docs/research.md), [reader limits](docs/reader.md) and [provider setup](docs/providers.md) before connecting any account.
