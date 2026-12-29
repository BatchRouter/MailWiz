# MailWiz preview guide

Open MailWiz normally to use your own mail. Run `mailwiz --demo` for eight invented messages that never ask for credentials. The demo has no network sign-in or sending and does not save to a mailbox. Run `mailwiz --self-check` for a non-interactive check of the reader, calendar and attachment metadata.

## Start with a file

Use **Open** or Ctrl+O and choose an EML, Apple EMLX, mbox or ICS file. You can also drop one file on the window or pass its path as the first argument. Try a copy first. A mailbox must fit in 4 MiB and contain no more than 256 messages. Export Outlook MSG or PST items to EML before opening them. See [message formats and limits](reader.md).

MailWiz keeps a readable local representation. It discards the original MIME bytes, attachment data and remote images. Keep your original emails. A local copy cannot restore them.

## Connect an account

Choose **Accounts** in the header or **Add account** in the sidebar. Type an address for a local suggestion. Check the selection or choose Gmail, Outlook, iCloud, Yahoo, Fastmail or Custom. The preview does not include Google or Microsoft application credentials. Browser sign-in requires a registered desktop application. Follow the [provider guide](providers.md). For accounts that support app passwords, generate a dedicated one through the provider. Never put a personal password, access token or app secret into an issue.

A successful sign-in reads up to 25 recent messages from INBOX. Select an account and choose **Check inbox** to refresh it. Each connection is explicit. Use the unified inbox to search across downloaded messages. Under **All accounts**, **Check inbox** checks all signed-in accounts in sequence. An unavailable account does not block the rest. The reader keeps your current selection. **On this device** shows imported messages. Sign out from Accounts to drop a local session. Forgetting the account removes its settings and leaves downloaded mail available. Use the provider's own security page to revoke a grant.

Checks are manual by default. Once connected, open **Accounts** and choose **5 min**, **15 min** or **30 min** under **Check all connected inboxes**. MailWiz starts a timed check only while you are viewing mail. The check covers all signed-in accounts even when you are looking at just one. Missed intervals coalesce into one check. Select **Manual** to stop. A failed check, a new connection, signing out of every account or closing MailWiz resets this preference.

The [network adapter](delivery.md) uses IMAP over TLS and sends plain text through TLS-protected SMTP. Local read, snooze, archive, tag and trash actions do not change the provider's mailbox. This preview has no background server sync, push, server-side deletion or Sent-folder upload. A removed local message can return on the next refresh.

## Find and organize

Search applies to the current account and folder. Select **All mail** to include archived items. **Trash** has a separate search scope. Combine words, or prefix one with a minus for exclusion.

| Search | Matches |
| --- | --- |
| `from:mira subject:coast` | Both conditions |
| `is:unread -has:attachment` | Unread, without an attachment |
| `is:starred has:invite` | Starred invitations |
| `tag:travel after:2026-01-01` | Labeled items after the specified date |
| `to:alex before:2027-01-01` | To field and message date |

Date filters use the date in the message header and exclude the stated boundary. Sorting uses the complete timestamp including its UTC offset. The displayed time is local. The To filter excludes Cc and Bcc.

Choose the filter icon next to **Check inbox** to save a search, show unread messages, require an attachment or sort by message date. Messages without usable dates appear last in either direction. A saved search stores the text alone. Reopen it from the sidebar to search **All mail** within your current account selection. The unread preference still applies. Clear filters when mail seems missing. Use the pin to star a message. **More** contains read status, find in message, copy, snooze and a local label. Snoozing hides a message from Inbox for 24 hours. Trash is restorable. Permanent removal requires confirmation and only affects the local copy.

## Read and reply

Inspect the full address. Display names, dates, links and attachment labels come from the sender and can be deceptive. A pin, avatar or familiar name does not verify identity. The reader prefers plain text, or shows text extracted from HTML. It never follows a link or displays an attachment. Use **Copy message** to copy the text of a long letter when the on-screen preview is shortened. Treat pasted content with care.

**Compose** reopens the current draft. Enter bare email addresses separated by commas. Use **Cc / Bcc** for additional recipients. Select a connected sender. **Edit signature** changes your saved text, and **Signature** inserts it. Review recipients and choose **Send now** to submit. SMTP acceptance cannot guarantee delivery. Check the provider before retrying an ambiguous timeout. Reply and forward quote short messages as text. MailWiz omits originals longer than 48,000 bytes or 500 lines. Check the recipient and quotation carefully. Long originals may be omitted. This preview does not upload attachments, generate formatted email or support server drafts.

### If sending stops

Choose **Review & send** to check the address list locally, then **Send now** to contact the server. On Windows the app must be able to save the profile before starting the submission. A locked, damaged or unwritable profile prevents sending. Do not remove the lock or the profile file.

If the connection drops or the application closes during submission, confirm the outcome with your provider. The absence of a local Sent copy does not establish that the message failed. **I checked · return to draft** allows editing and a new send review. If the server accepted the message but the mailbox has no room, clear space and choose **Save to Sent**. That button only stores a local copy. You may instead discard the retained draft after checking the outcome.

The marker survives restarts on Windows. Session-only platforms lose it on close. A 0.1.0 draft has no marker. Enter Cc or Bcc via the recipient switch and clear both fields to hide them again. A new draft has its own editing history.

## Plan your day

Choose **Calendar**, then **New event**, or open an ICS file. For a received invitation, choose **Review invitation**. Check the proposed times, places and event titles before confirming. Opening an ICS file uses the same review. Cancel or leave Calendar to discard the proposal. Imported events stay local. No RSVP, alarm or external request is sent. **Export .ics** writes a new, unencrypted calendar file. Choose a private folder and a new filename. Read [calendar support](calendar.md) before importing recurring meetings or cancellation notices.

## Appearance and shortcuts

Use **Settings** to choose English or Swedish, follow the shared Wiz theme, switch to a high-contrast palette, hide avatars or snippets, change density, or adjust the reader. A small window switches from side-by-side panes to list and reader navigation. Use Back to return to the list. Some shared prompts and technical errors remain in English. See [all appearance options](appearance.md).

| Action | Windows and Linux |
| --- | --- |
| Mail / Calendar | Ctrl+1 / Ctrl+2 |
| Open file | Ctrl+O |
| Compose or reopen draft | Ctrl+N |
| Reply | Ctrl+R |
| Search mail or settings | Ctrl+F |
| Settings | Ctrl+, |
| Return or cancel | Escape |

Use Command in place of Ctrl on macOS.

## Where the data lives

Windows uses the signed-in user's DPAPI protection for the local mailbox, account server settings, appearance, calendar and draft under `%LOCALAPPDATA%\MailWiz`. Other programs running as the same Windows user may still be able to access it. Only one window can own a profile. A locked or unreadable profile opens in a temporary session and the existing file is preserved. Use an absolute `MAILWIZ_HOME` to choose another folder for testing. Demo data and all credentials are session-only. On macOS and Linux the entire mailbox, settings, calendar and draft are session-only in this release. Export calendar changes and keep important draft text elsewhere before closing.

See the [security model](../SECURITY.md), [feature inventory](features.md) and [design research](research.md).
