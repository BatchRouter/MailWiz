# Local mailbox protection

## Linux and macOS

When MailWiz opens, choose how you want to work.

- **Create encrypted profile** saves local mail, draft and attachment copies, contacts, calendar, preferences and account settings. Confirm a unique passphrase of 12 to 512 characters. Store it separately in a password manager. Losing it means losing access to this local copy.
- **Unlock** opens an existing profile with the same passphrase. Closing the application ends the unlocked session. Connect to a mail provider separately to fetch or send.
- **Use a temporary session** opens an empty mailbox and leaves the saved profile alone. Everything in this session disappears when the app closes. Export important work before exiting.

The passphrase protects files on this device. Choose a long random one and keep it separate from email credentials. MailWiz never sends it to your provider. Remembering a provider sign-in is currently a [Windows option](providers.md#remember-a-sign-in-on-windows).

### Finding and recovering the profile

| System | Default mailbox file |
| --- | --- |
| Linux | `$XDG_CONFIG_HOME/MailWiz/mailbox.v1` or `~/.config/MailWiz/mailbox.v1` |
| macOS | `~/Library/Application Support/MailWiz/mailbox.v1` |
| Windows | `%LOCALAPPDATA%\MailWiz\mailbox.v1` |

An absolute `MAILWIZ_HOME` overrides the folder. Use a private, local directory under your control. Windows continues to protect its profile with the current user's DPAPI. The Windows and passphrase formats are separate.

Close MailWiz before backing up or restoring the mailbox file. Use a separate folder and an absolute `MAILWIZ_HOME` to test a restored copy. Keep the current copy until you have verified the backup. If unlocking fails, check the exact passphrase, file permissions, available memory and other MailWiz windows. Never delete the lock while MailWiz runs. Wrong passphrases, damaged files and competing windows prevent normal access. A temporary session remains available. Older session-only releases have no local mailbox to migrate.

## Protection and limits

The Linux and macOS v1 file begins with the nine bytes `MailWiz 00 01` (the final two bytes are hexadecimal), a 16-byte random salt, a 24-byte random nonce, then the encrypted JSON with a 16-byte authentication tag. Each save draws a fresh nonce from the system random generator. Version 1 fixes the key derivation parameters in the application. Argon2id version 19 uses 64 MiB, three passes and four lanes to produce 32 bytes. XChaCha20-Poly1305 authenticates the version and salt as associated data. A failed authentication stops the load before JSON parsing. The worker clears its passphrase, derived key and working buffers on drop. The active application retains its session key to save changes. [Argon2 recommendations](https://www.rfc-editor.org/rfc/rfc9106.html#section-7.4) · [RustCrypto Argon2](https://docs.rs/argon2/0.6.0/argon2/) · [RustCrypto XChaCha20-Poly1305](https://docs.rs/chacha20poly1305/0.11.0/chacha20poly1305/)

Keep the device and login secure. Local protection covers data at rest. The file's size and modification time remain visible. Copies of the encrypted file can be used to guess a weak passphrase offline. Someone who can replace files can restore a previous valid copy. An unlocked app, captured input, memory dumps, clipboard data, swap, exports and other software running under your login are outside this protection. The local mailbox uses the same [storage and message limits](../SECURITY.md) as the Windows profile.

## Synthetic checks

On Linux or macOS run `cargo test --locked portable_store`. The fixtures cover new profile creation, ordinary save, restart, exclusive access, incorrect passphrase, truncated headers, changed bytes, randomized nonces and temporary sessions. Use a fresh private folder for each manual check. Launch `mailwiz` with that disposable `MAILWIZ_HOME`, create a profile and edit a synthetic draft. Close and reopen it. Check the draft, retry with an incorrect passphrase, and choose a temporary session in a second window. Restart once more and confirm the original draft is intact. The demo and self-check bypass the profile chooser.

## Thunderbird settings

MailWiz lists standard local profiles only when you choose **Find profiles**. It reads a selected folder’s `prefs.js` as text. External profiles can be chosen manually. Discovery is limited to 128 KiB per `profiles.ini`, 64 profiles and 4 MiB of settings per profile. Review shows up to 128 identities. Choose a trusted local folder for manual review.

MailWiz reads literal preferences, including settings after block comments. If the file contains ambiguous syntax or duplicate account settings, review the account manually. Verify both server names and the sign-in method before connecting.

Supported settings include an IMAP host using implicit TLS and an SMTP host using TLS on port 465 or mandatory STARTTLS on 587. Both must use the same login. Browser authentication needs an exact supported Gmail or Microsoft configuration. POP, ambiguous mappings and unsupported transports require manual setup with a supported IMAP service.

**Import selected** writes only the selected account settings to your existing protected MailWiz profile. Addresses are checked again before saving. Existing accounts keep their configuration. An unsuccessful save removes the proposed additions from memory. Open a saved, writable profile to retry. Local mail files can be opened separately using [Open](guide.md#start-with-a-file).
