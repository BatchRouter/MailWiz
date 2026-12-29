# Inbox history and flag changes

The delivery adapter opens a fresh TLS connection for each operation. The [connection guide](delivery.md) covers hosts, account setup, timeouts and test commands. All messages and server replies are untrusted.

## Read a page

Call `fetch_page(account, secret, None)` for the latest 25 entries in INBOX. Each page carries the server's `UIDVALIDITY`. Each message carries its UID, read and star flags, an optional revision and unparsed MIME bytes. Send the bytes through the existing reader sandbox. Scope every message ID and page cursor to the original account, including its endpoint and login.

For older mail, pass the previous page's `next` as the exclusive upper bound. Stop at `None`. An empty result can have a cursor when every message in that window exceeded a size limit or disappeared. When an otherwise eligible message would exceed the remaining payload budget, the page ends early and the next request starts with that message. Use the cursor supplied by the page even when local decoding skips messages. If the server replaces the mailbox identity, refresh from the beginning and retire the old server references.

`EXAMINE` opens a read-only view. A cursor lookup by UID finds the current position even after earlier entries disappear. If the cursor itself has gone, at most 32 individual sequence probes locate the boundary in a sparse 32-bit UID space. Any expunge during those probes or ambiguous summary data aborts the page. A size and flag summary precedes UID-based `BODY.PEEK` requests. Reading preserves unread state. The 4 MiB per-message, 16 MiB per-page, 16 KiB protocol-line and 512 KiB metadata limits apply across the request. The API returns results in descending UID order. A refresh repeats the newest window. Older cached flags require another read of their page.

## Apply a single flag

Call `set_inbox_flag(account, secret, id, flag, enabled, expected_modseq)` for an explicit change to a single server message. The two permitted flags are Seen and Flagged. Use the saved revision of that exact entry. The result gives the observed read state, star and updated revision in that order. Store them together and discard any worker result that belongs to a different account.

1. `SELECT INBOX` must confirm read-write access, matching `UIDVALIDITY` and permanent permission for the chosen flag.
2. The client reads the target UID and flags first. If the state is already correct and the revision matches, the operation succeeds immediately.
3. When the mailbox supports persistent revisions, the client uses `UNCHANGEDSINCE` with the observed message revision. A stale revision or a conditional-store refusal requires a fresh read. MailWiz never retries as an unconditional write. Servers without per-message revisions only support preflight and read-back checks. Another device can change the same flag between those requests.
4. A single `UID STORE` adds or removes only the requested flag. MailWiz queries that UID again to confirm the new state. A vanished UID, a rejected operation or an ambiguous response produces an error. A broken connection can leave the outcome unknown. Refresh before retrying.

The adapter exposes no command to delete, move, expunge or replace the entire flag list. It covers INBOX only. Sequence numbers stay inside their original connection. Use a new account binding when changing provider settings.

## Verification

The delivery crate uses scripted responses for sparse and vanished UIDs, flag keywords, cursor invalidation, maximum sizes, rejected writes, concurrent revisions, missing read-back, safe literal framing and exact wire commands. These run without a provider account.

[IMAP identifiers and mailbox validity](https://www.rfc-editor.org/rfc/rfc9051.html#section-2.3.1.1) · [UID commands](https://www.rfc-editor.org/rfc/rfc9051.html#section-6.4.8) · [Conditional flag updates](https://www.rfc-editor.org/rfc/rfc7162.html#section-3.1.3)
