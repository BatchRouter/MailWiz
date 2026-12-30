# MailWiz security and privacy

MailWiz 0.2.1 is a developer preview. Test with disposable accounts and copies of messages. Report suspected security defects through GitHub private vulnerability reporting when available. Do not attach real mail, login credentials, sensitive screenshots or tokens to a public issue.

## Opening mail

1. A local file or IMAP response enters a bounded worker. Raw MIME goes to an embedded Rust decoder compiled to WebAssembly. A message cannot choose the module.
2. The host checks the module's imports and instantiates a fresh Wasmi store with no imports, no WASI, no filesystem, network, OS handles or credentials. Linear memory is capped at 64 MiB with a separate instruction fuel limit. One mbox file shares one invocation. Input is limited to 4 MiB, and JSON output to 6 MiB.
3. The host validates the returned memory range and decodes a typed result. A failure stops this read. There is no fallback to a native MIME decoder, HTML webview or external attachment viewer.
4. The UI displays selectable text. Sender HTML, CSS, fonts, scripts and image URLs never enter an active renderer. Attachment names and MIME types are untrusted metadata. Small text attachments can appear as bounded, inert previews. The preview never runs or opens them as files. Calendar imports are a separate bounded native parser with no alarm, RSVP or remote-resource execution.
5. The modules in the repository are built from the accompanying source. The build checksum detects mismatched artifacts. The independently rebuilt decoder also runs the test corpus in CI. A hash in the same repository cannot establish the trustworthiness of a compromised build.

This isolates the MIME and HTML decoder within the application process. MailWiz is not an antivirus scanner or an operating-system virtual machine. Bugs in the runtime, platform font stack, TLS and protocol libraries, native calendar parser, UI, operating system or storage code are still possible. The limits reduce exposure to resource exhaustion. They cannot promise immunity from malicious mail. The app does not verify DKIM, SPF, S/MIME or OpenPGP, authenticate sender names or detect all phishing. Even copying text or following a link in another application may expose information.

## Calendar access

Opening a file or mail invitation cannot initiate calendar sign-in. Calendar refresh uses an independent browser authorization for the selected provider. The worker checks the signed-in address, limits responses and follows only provider calendar pagination. It requests read access, drops the grant after fetching and sends no event updates. A fresh snapshot replaces only that provider identity’s saved copies after review, including items that have disappeared from the requested period. A file UID cannot claim ownership of a synced item. An older client can lose this distinction. Keep backups before changing versions.

Calendar files, spreadsheets and provider output are untrusted. Calendar exports can include synced events, locations and tasks in plain text. Removing a mail account does not remove copies imported through the separate Calendar connection. Use **Calendar → Sync** to remove those copies. See [calendar limits and permissions](docs/calendar-sync.md).

## Reply and file review

An explicit Reply-To can redirect a reply. The guest supplies separate parsed addresses and display text. A single supported address is checked again by the host. Ambiguous or malformed reply targets require manual entry. Check the recipient even when a draft is prefilled. Cc and Bcc are never copied into a reply.

Received attachment metadata cannot select a local file. Attaching a file uses an explicit picker and a bounded snapshot of its contents. An outgoing draft may contain sensitive bytes, including files selected on mounted shares. Review the name and size before sending. The Windows profile protects the snapshot with the same DPAPI envelope as the message. A filed Sent copy retains attachment details only.

## Submission recovery

The desktop validates addresses and constructs the message locally before review. SMTP runs only after a separate confirmation. The optional Undo send countdown is transient and starts at ten seconds by default. Leaving the composer, cancelling, or an interrupted countdown keeps the draft editable. There is no scheduled send on restart. A durable local profile is saved with a pending marker before the worker starts. Losing the response, closing unexpectedly or failing to persist the final state leaves a conservative delivery check on restart. A temporary session cannot retain the marker after exit. SMTP has no transaction shared with the local profile, so verify delivery with the provider before retrying. Accepted messages awaiting local space have a filing action that never calls SMTP.

The host bounds the file read on the opened handle. A batch that would exceed 2,500 records, the 32 MiB search and calendar budget or the 56 MiB message storage budget is rejected before changing the local list. The serialized profile has a separate 80 MiB cap. Existing data remains available for local cleanup. These limits reduce resource pressure and do not bound total application memory.

## Server and local boundaries

Provider access happens outside the decoder. Account setup uses local domain hints. Sign-in requires an explicit action. Optional timed inbox checks use already connected sessions across views during the current session. They stop after a failed check or a new connection. Browser OAuth uses PKCE and state with a loopback callback. Inbox checks use read-only IMAP. One explicit user action can update a read or star flag. The target must belong to the same account, host, mailbox generation and current session. See [flag checks](docs/imap.md). Browser renewal is off by default. With explicit opt-in, a provider refresh token can be held in memory while connected. The application uses fixed token endpoints and replaces a rotated credential. It never writes the token to the profile. A session can expire. Closing MailWiz can abandon sign-in. Closing the browser alone may leave a pending request until timeout. SMTP submission needs a separate review action. TLS protects transport to a configured server, not end-to-end content. Only use mail servers you trust. A malicious configured server can see the credentials supplied to it.

People is local to the current profile and shared by its mailboxes. The app never builds a contact list from incoming mail. Saving a sender requires review and uses the parsed From address. Recipient suggestions come from explicitly saved contacts. Deleting a contact leaves completed drafts and messages unchanged.

Microsoft desktop manifest import reads at most 64 KiB plus one overflow byte. The public client section must include the supported localhost redirect. Only the application ID is used, never a tenant, server, redirect or permission taken from the file. Verify the registration owner before consenting. An accepted file proves neither provider approval nor ownership.

When you select a Google Desktop JSON file, MailWiz reads up to 64 KiB plus one byte for overflow detection. It accepts installed-app registrations with loopback redirects and fixed service metadata. It never uses an imported URL to authorize, exchange a token or deliver mail. Use a file you trust and protect the original separately. A manually supplied public ID can be saved with the connected account. Forget removes that ID. Application secrets and the original JSON stay outside the profile.

Windows uses per-user DPAPI for the local snapshot. Linux and macOS offer [passphrase-protected local profiles](docs/storage.md). A lost passphrase cannot be recovered. Credentials are excluded from serialization. No plaintext fallback is used if protection fails. Memory, crash dumps, clipboard, file exports, screenshots, OS backups and other software running under your login are outside this guarantee. The preview does not erase the provider's copy when you delete local mail.

## Remembering access on Windows

A separate confirmation after a successful connection can store one provider app password or renewable browser grant in [Windows Credential Manager](https://learn.microsoft.com/en-us/windows/win32/api/wincred/ns-wincred-credentialw). The generic entry is local to this Windows user and computer. Its random target starts with `MailWiz/SignIn/v1/`. Other programs running as this user can read generic credentials. Session-only access remains the default. Temporary profiles, custom server configurations, demo mode, macOS and Linux have no credential storage fallback.

The encrypted mailbox contains a random reference. The vault record binds the service configuration, mailbox, credential type and original registration. Browser records contain the refresh credential and necessary desktop client details. The current access token stays in memory. Loading a profile never fetches a credential or reconnects in the background. The person using MailWiz must choose the saved account explicitly.

To avoid reusing a rotated grant, MailWiz removes the stored refresh credential before redemption and stores the replacement on success. A crash, failed exchange or oversized replacement can leave an unusable reference. Remove it and reconnect interactively. Sign out or forget the account before deleting the profile, uninstalling or downgrading. Those operations outside MailWiz can leave orphaned entries. Remove any such entries in Windows Credential Manager and revoke provider access separately. [Microsoft token lifetime and rotation](https://learn.microsoft.com/en-us/entra/identity-platform/refresh-tokens) · [Google token handling](https://developers.google.com/identity/protocols/oauth2/resources/best-practices)

## December 2026 review

MailWiz 0.2.1 updates the Linux desktop accessibility stack to zbus 5.19.2 and zvariant 5.15.2. These versions address local denial-of-service risks in D-Bus message handling and decoding. The update also pins the matching zbus macros and zvariant utilities. [RUSTSEC-2026-0740](https://rustsec.org/advisories/RUSTSEC-2026-0740.html) · [RUSTSEC-2026-0741](https://rustsec.org/advisories/RUSTSEC-2026-0741.html)

The 0.2.0 review covered inbox identity and stale changes, attachment preview limits, profile migration, temporary-session recovery warnings, local rules and scheduled delivery. On servers without CONDSTORE, a competing update can occur between a check and a write. No flag changes are made automatically. An interrupted update must be checked against the provider before retrying. [Protocol details](docs/imap.md)

The 0.1.5 review adds opt-in storage, rotation and removal checks to the 0.1.3 review of the decoder interface, reply addressing, credential handling, file snapshots, send state and dependency lockfiles. The regression suites use synthetic input. They cannot establish real provider interoperability or replace an independent security assessment.

The dependency scan flagged maintenance advisories for [chrono](https://rustsec.org/advisories/RUSTSEC-2026-0543.html), [chrono-tz](https://rustsec.org/advisories/RUSTSEC-2026-0555.html), [zbus_names](https://rustsec.org/advisories/RUSTSEC-2026-0371.html), [zvariant](https://rustsec.org/advisories/RUSTSEC-2026-0370.html) and [zvariant_derive](https://rustsec.org/advisories/RUSTSEC-2026-0372.html). No patched versions were listed at review time. Track the calendar and desktop dependency paths separately. Recheck all five lockfiles before a release.

Review [research and hardening priorities](docs/research.md), [reader limits](docs/reader.md) and [provider setup](docs/providers.md) before connecting any account.
