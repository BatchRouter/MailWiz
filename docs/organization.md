# Find and organize mail

MailWiz searches the messages already on this device. Choose an account first to stay within it. Choose **All mail** to include snoozed and archived messages. Open **Trash** separately for deleted copies. Filters such as **Unread only** still apply.

## Find a group of messages

Enter `subject:"print review" -has:attachment OR tag:studio` to find messages about a print review without attachments, plus every message carrying a matching tag. Open the filter menu to save the search. Reopening it from the sidebar repeats the search against current local mail for the selected accounts.

- Spaces mean that all terms in a group must match. Use uppercase `OR` between groups, double quotes for phrases and `-` before a term to exclude it. Quote the word `"OR"` to search for it. Inside quotes, escape a quote with `\"` and a backslash with `\\`.
- Words and phrases match the subject, From and To lines, decoded body, mailbox address and attachment names. Search ignores case. A query can contain up to 32 terms and 512 UTF-8 bytes.
- **Mail rules** in the sidebar opens a larger search editor. In a narrow window, choose the filter icon next to **Check inbox** and open **Rules and search**. Search runs across All mail for the account selection shown.

| Search | Matches |
| --- | --- |
| `from:studio subject:"open house"` | Displayed From line contains studio and subject contains open house |
| `sender:artist@example.invalid` | Exact parsed From address, ignoring case |
| `to:alex cc:mira` | Text in the recipient and copy fields |
| `account:alex@example.invalid` | Exact mailbox address, ignoring case |
| `body:"pick up" -is:read` | Unread mail with this phrase in the decoded body |
| `has:attachment file:.pdf` | A file name containing .pdf |
| `has:invite OR is:starred` | Calendar data or a star |
| `has:tag tag:travel` | Label contains travel |
| `on:2026-03 after:2026-03-07` | Dated messages from March 8 through March 31 |
| `before:2026-12-01` | Dates earlier than December 1 |
| `is:snoozed OR is:archived` | Snoozed or archived messages |
| `is:sent OR is:trash` | Sent or trashed messages within the active folder |
| `id:note@example.invalid` | Message-ID without angle brackets |
| `has:followup -is:due` | Follow-ups due in the future |

Use `on:` with a year, month or full date. Date filters use the day in the stored message header. Sender-controlled dates may differ from the local time displayed by the reader. A sender can also forge addresses and message identifiers.

## Label new messages

1. Select the account or **All accounts**. Open **Mail rules**.
2. Enter a search such as `subject:"studio lighting" -has:attachment`. Review the account scope and preview count. The preview counts existing unlabelled candidates, including matches an earlier rule might label first.
3. Enter a label, then choose **Add rule**. The first enabled match supplies a local label to a new unlabelled incoming message. This includes newly fetched older mail and local imports in scope. Existing mail, sent copies and Trash keep their labels.
4. Clear a rule's checkbox to pause it. Choose **Remove…** and confirm to remove a rule. Existing labels stay visible. To revisit a label, search for `tag:studio` and save the search.

Up to 12 rules run in creation order. Each label has room for 36 characters. Rules act only on the local label. Treat matches as sorting hints. A message can claim any sender identity. Choose **More** on a message to edit its label manually.

## Read conversations

Open the filter menu and enable **Group conversations**. MailWiz keeps each matching reply beside its conversation in date order. The first matching member determines where the conversation appears in the list. Choose **Conversation** on a message to jump among matching replies. Each selection acts on one message. Turn grouping off for a single chronological list.

MailWiz uses [message identification headers](https://www.rfc-editor.org/rfc/rfc5322.html#section-3.6.4) within the same account and visible results. It looks for the nearest unambiguous referenced message, then checks In-Reply-To. Duplicate IDs and missing or malformed identifiers can leave messages separate. An older copy imported before reply headers were stored can also lack these details. Verify each sender before replying.

## Follow up without moving a message

In the reader choose **Follow up** and set a reminder for one hour, one day or one week from now. The reader shows the due time in your local time zone. **Follow-up** lists reminders for the selected accounts. Its badge counts items that are due. Open **Due now** to focus on those items. **Unread only** can hide reminders for messages you have read. The filter menu lets you turn it off.

Choose **Mark done** to remove a reminder or pick another delay to reschedule. Follow-ups leave mail in its current folder. The badge updates in MailWiz while it is open. Reminders use the same local storage as the rest of the mailbox. Moving a message to Trash hides it from the reminder lists until you restore it.
