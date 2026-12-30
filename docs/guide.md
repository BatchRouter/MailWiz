# MailWiz preview guide

Open MailWiz normally to use your own mail. Run `mailwiz --demo` for an empty, temporary inbox and calendar. Demo skips startup file arguments. Use **Open** or drop a disposable file to try the reader. The demo has no network sign-in or sending and does not save to a mailbox. Run `mailwiz --self-check` for a non-interactive check of the reader, calendar and attachment metadata.

## Start with a file

Use **Open** or Ctrl+O and choose an EML, Apple EMLX, mbox or [calendar file](calendar-files.md). You can also drop one file on the window or pass its path as the first argument. Try a copy first. A mailbox must fit in 4 MiB and contain no more than 256 messages. Export Outlook MSG or PST items to EML before opening them. See [message formats and limits](reader.md).

Drop one local file at a time. If a task is running, wait for it to finish and try again. A retry notice stays visible until you dismiss it or open a file. During **Undo send** or **Send later**, opening a file leaves your recipients and timer intact. Press Escape or choose **Undo send** or **Cancel schedule** if you want to keep editing before opening the file.

On Linux and macOS, a path passed at launch waits until you unlock the mailbox, create a profile or choose a temporary session. Drop files after that choice. Files opened in a temporary session disappear from MailWiz on close. Windows uses a temporary session if the original profile is busy or damaged.

MailWiz keeps a readable local representation. It discards the original MIME bytes and remote images. Small plain-text attachment previews may remain with a message. Keep your original emails. A local copy cannot restore them.

## Import from Thunderbird

1. Open a writable saved MailWiz profile. Choose **Import from Thunderbird** on the welcome screen or in **Accounts**. Finish or clear a partially completed sign-in form first.
2. **Find profiles** lists local Thunderbird profiles. Choose one by name. If the profile lives elsewhere, use **Choose folder…** and select its folder containing `prefs.js`. Thunderbird shows this folder under **Help → Troubleshooting Information → Profile Folder**. Choosing a profile reads settings locally.
3. Check each address, login name and IMAP and SMTP server pair against your provider’s settings. All boxes start clear. Existing addresses, ambiguous identities and unsupported combinations stay unavailable with an explanation. Select the addresses to add and choose **Import selected**. **Cancel** or Escape exits without saving. Repeat for another profile.
4. Imported accounts appear disconnected under **Accounts**. Choose **Connect** and review the account before entering an app password, or use the displayed browser sign-in button for a supported preset. Each account needs its own sign-in. [Provider setup](providers.md) explains the registration requirements.

The importer copies server settings and addresses only. It leaves Thunderbird files, passwords, tokens, messages, address books, signatures and calendars in place. Saving settings starts no provider connection. [Privacy and supported settings](storage.md#thunderbird-settings)

## Connect an account

Choose **Accounts** in the header or **Add account** in the sidebar. Type an address for a local suggestion. Check the selection or choose Gmail, Outlook, iCloud, Yahoo, Fastmail or Custom. The preview does not include Google or Microsoft application credentials. Browser sign-in requires a registered desktop application. Follow the [provider guide](providers.md). For accounts that support app passwords, generate a dedicated one through the provider. Never put a personal password, access token or app secret into an issue.

On Windows, **Remember on this PC…** is available after a successful connection to a supported provider. Saving is optional. For browser sign-in, request session renewal first. Choose **Connect saved account** on the next launch. Remove saved access before downgrading, uninstalling or deleting the profile. See [saved sign-in and recovery](providers.md#remember-a-sign-in-on-windows).

A successful sign-in reads up to 25 recent messages from INBOX. Select an account and choose **Check inbox** to refresh it. Each connection is explicit. Use the unified inbox to search across downloaded messages. Under **All accounts**, **Check inbox** checks all signed-in accounts in sequence. An unavailable account does not block the rest. The reader keeps your current selection. **On this device** shows imported messages. Sign out from Accounts to drop a local session. Forgetting the account removes its settings and leaves downloaded mail available. Use the provider's own security page to revoke a grant.

Checks are manual by default. Once connected, open **Accounts** and choose **5 min**, **15 min** or **30 min** under **Check all connected inboxes**. The timer works across views during this session. Checks wait for other jobs, confirmations and active send countdowns. Turn on the optional taskbar or Dock signal to request attention when new mail arrives while the window is unfocused. Operating systems can suppress this signal. The check covers all signed-in accounts even when you are looking at just one. Missed intervals coalesce into one check. Select **Manual** to stop. A failed check, a new connection, signing out of every account or closing MailWiz resets this preference.

For older messages, select one connected account and choose **Filter and sort → Load older inbox mail**. Each page contains up to 25 messages. An interrupted or failed check can be retried. The [network adapter](delivery.md) reads via IMAP over TLS and submits through TLS-protected SMTP.

Opening a message changes its local read state. Select **Local changes** to apply a single read or star change to the server. Check the displayed account and server before clicking. Fetch the message again if the server changed or a request failed. [How inbox updates work](imap.md). Snooze, archive, tags and trash stay local. The preview has no push, server-side deletion or Sent-folder upload. A removed local message can return on the next refresh.

## Find and organize

Try <code>subject:"project notes" OR has:followup</code>. Turn on conversation grouping in the filter menu. Choose **Mail rules** for automatic labels or **Follow up** to set a reminder. [Search syntax, rules and reminders](organization.md).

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

Inspect the full address. Display names, dates, links and attachment labels come from the sender and can be deceptive. A pin, avatar or familiar name does not verify identity. The reader prefers plain text and shows HTML-only content using native text styles. It never follows links or opens incoming files. Small text attachments may have inert previews. [Detached reading and summaries](reading-tools.md). Use **Copy message** to copy the text of a long letter when the on-screen preview is shortened. Treat pasted content with care.

**Reply** uses a single checked Reply-To address when present. Otherwise it uses the parsed sender address. Check the recipient, particularly when Reply-To differs from the sender. Enter an address yourself for ambiguous recipients or previously imported mail without parsed address information. Received Cc addresses appear in the reader and stay out of the reply. A reply to a local Sent copy goes to a single To address. Replies and forwards quote short originals as text and omit originals over 48,000 bytes or 500 lines. Files from the original are always omitted.

## People

Open [People](people.md) or start with `mailwiz --people`. To add the sender of a message, choose **More** and **Save sender to People…**. Check the proposed name and the full From address before saving. Reply-To can be different. The app never saves senders automatically.

When composing, click an empty address field or type part of a name in To, Cc or Bcc. Choose a matching contact to insert the bare address. For another person, type a comma and start a new name. Suggestions come only from the local address book. A completed address remains unchanged. If a draft is already in progress, opening a message from People leaves that draft intact.

## Write and send

**Compose** reopens the current draft. Select a connected sender. Enter email addresses separated by commas, without display names. Use **Cc / Bcc** for additional recipients. Each recipient field accepts up to 2,048 characters. If a paste exceeds that limit, check the last address and shorten the list before sending. Under **Sending options**, **Edit signature** changes your saved text. Choose **Signature** to insert it. Drafts are local. Plain text is the default. See [formatting, signatures and scheduled delivery](compose.md).

### Attach a file

Choose **Attach file** and pick one regular file on your computer. Repeat for up to eight files totaling 8 MiB. Choose a simple filename of up to 255 UTF-8 bytes. Shortcuts, symbolic links and special files can fail the file checks. The demo disables the picker. Use **Remove** to detach a file. The original stays on disk.

MailWiz copies the contents into the draft when you attach a file. If you edit the original, remove the old copy and attach it again. Choose **Review & send** to check the recipients, filenames and sizes. Cancel to change the attachment list. Editing the message or its sending options clears the review.

Windows saves copies with the draft in the protected user profile. The local Sent folder keeps file names and sizes only. Keep the originals. On macOS and Linux a passphrase profile saves drafts and file copies. A temporary session loses them on exit. Your mail service may impose its own size limit after encoding.

### Undo send

Open **Sending options** and set **Undo send** to 5, 10, 20 or 30 seconds. The default is 10 seconds. Choose **Review & send** and check the message, then **Send in 10 s** or the interval you selected. MailWiz saves the draft before starting the countdown. You get the full selected interval after that save finishes. During the countdown, choose **Undo send**, press Escape or close MailWiz to cancel. No SMTP request starts until the countdown ends. Closing the app discards session-only drafts. The timer never resumes when you reopen MailWiz.

Choose **Off** to use **Send now** after review. Once submission starts, MailWiz cannot recall the message.

### If sending stops

A saved profile must be writable before starting submission. On Linux and macOS, a temporary session requires separate consent at send review because no recovery record survives closing the app. A locked, damaged or unwritable profile prevents sending. Do not remove the lock or the profile file. SMTP acceptance cannot guarantee delivery.

If the connection drops or the application closes during submission, confirm the outcome with your provider. The absence of a local Sent copy does not establish that the message failed. **I checked · return to draft** allows editing and a new send review. If the server accepted the message but the mailbox has no room, clear space and choose **Save to Sent**. That button only stores a local copy. You may instead discard the retained draft after checking the outcome.

The marker survives restarts in a saved profile. Temporary sessions lose it on close. A 0.1.0 draft has no marker. Enter Cc or Bcc via the recipient switch and clear both fields to hide them again. A new draft has its own editing history.

## Plan your day

Choose **Calendar** and select a date for **New event** or **New task**. On a roomy day cell, hover and choose **+** to start an event directly. Use **Sync** to [review Google or Outlook events](calendar-sync.md) with separate read-only consent. Set a repeat interval and a finite number of copies if needed. Use **Open tasks** to find unfinished work across dates. You can also open an ICS file. For a received invitation, choose **Review invitation**. Check the proposed times, places and event titles before confirming. Opening an ICS file uses the same review. Cancel or leave Calendar to discard the proposal. Imported events stay local. No RSVP, alarm or external request is sent. **Export .ics** writes a new, unencrypted calendar file. Choose a private folder and a new filename. Read [calendar support](calendar.md) before importing recurring meetings or cancellation notices.

## Appearance and shortcuts

Use **Settings** to choose English or Swedish, follow the shared Wiz theme, switch to a high-contrast palette, hide avatars or snippets, change density, or adjust the reader. A small window switches from side-by-side panes to list and reader navigation. Use Back to return to the list. Some shared prompts and technical errors remain in English. See [all appearance options](appearance.md).

| Action | Windows and Linux |
| --- | --- |
| Mail / Calendar / People | Ctrl+1 / Ctrl+2 / Ctrl+3 |
| Open file | Ctrl+O |
| Compose or reopen draft | Ctrl+N |
| Reply | Ctrl+R |
| Search mail, People or settings | Ctrl+F |
| Settings | Ctrl+, |
| Return or cancel | Escape |

Use Command in place of Ctrl on macOS. Press **Ctrl+K** or **Command+K** to find actions. [Customize keyboard shortcuts](commands.md).

## Where the data lives

Windows uses the signed-in user's DPAPI protection for the local mailbox, account server settings, appearance, contacts, calendar and draft under `%LOCALAPPDATA%\MailWiz`. Other programs running as the same Windows user may still be able to access it. Only one window can own a profile. A locked or unreadable profile opens in a temporary session and the existing file is preserved. Use an absolute `MAILWIZ_HOME` to choose another folder for testing. Demo data and credentials are session-only by default. The optional Windows saved sign-in uses Credential Manager, separate from the mailbox. On macOS and Linux, choose a [passphrase-protected mailbox](storage.md) or a temporary session. In a temporary session, export calendar changes and keep important draft text elsewhere before closing.

See the [security model](../SECURITY.md), [feature inventory](features.md) and [design research](research.md).
