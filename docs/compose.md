# Write, review and send

[MailWiz](../README.md) · [User guide](guide.md) · [Account setup](providers.md)

## Choose a sender and signature

Open **Compose**. Choose **From** before adding a signature. Under **Sending options**, edit the default signature or enable **Separate signature for this sender**. The first custom signature starts with the default text. Clear the custom text to leave this sender unsigned. Switching off the separate signature removes the custom text and restores the default for future insertions.

**Signature** appends the selected text to the current draft. Changing the sender leaves previously inserted text in place, so review the body after switching accounts. Removing an account removes its saved signature. Drafts and signatures follow the local profile's storage policy.

## Optional formatting

The default is plain text. Choose **Format text** and use these markers in the body or a signature.

| Write | Result |
| --- | --- |
| `**Ready**` | **Ready** |
| `_Review_` | *Review* |
| `# Project notes` | Heading |
| `- Agenda` | Bullet |
| `> Original message` | Quotation |

Start headings, bullets and quotations at the left edge. Bold and italic apply within regular lines. Use **Formatting preview** to inspect the first 4,096 characters. The final review includes a preview too. The full editable text stays visible in the editor.

MailWiz includes the source text as a plain-text alternative and generates a formatted HTML alternative with a small set of fixed tags. It escapes typed HTML and generates no active content, embedded images or links. Other mail clients may automatically recognize addresses or URLs. Plain-text recipients and the local Sent copy see the original markers. Large formatted drafts may need shortening if the generated HTML exceeds 4 MiB.

## Schedule one message

1. Open **Send later**. Choose **In 15 min**, **In 1 hour** or **In 24 hours**, or enter a local date and time such as `2027-01-02 09:00` and choose **Set time**. The selected delivery time appears above the controls. **Clear time** restores normal sending.
2. Choose **Review & send**. Verify the sender, recipients, Cc, Bcc, body, attachments and displayed time with UTC offset. Choose **Confirm schedule** to arm it. A timer starts only after this confirmation.
3. Keep MailWiz on the Compose countdown and your device awake. Click **Cancel schedule** or press **Esc** to keep editing. Navigation, closing MailWiz, or a missed deadline cancels the local timer.

Choose a time within seven days, at least five seconds ahead and outside your configured undo interval. A missing or ambiguous local minute during a daylight-saving transition cannot be selected. The selected instant stays fixed if your timezone changes. MailWiz checks the remaining time again after saving the draft. If fewer than five seconds or less than the configured undo interval remain, the draft stays editable and you can choose a new time. The schedule replaces the regular countdown. You can cancel until submission starts.

This timer needs the open Compose view throughout. It has no provider-side queue or automatic retry. A saved profile keeps an editable draft across restart. The timer never resumes after reopening the app. If a submission was interrupted, check your provider's delivery status before retrying.

In a temporary session, MailWiz requires **Allow this message without recovery** on each review. Closing loses the draft and the record of whether the server may have received it. A failed or unavailable saved profile blocks sending.

## Review and test

Validate the editable draft and its attachments again before submission. MailWiz rechecks the sender, session, draft and time before starting a delayed send. Any recipient, attachment, subject, body or format edit requires a new review. Undo stops the countdown before SMTP submission begins.

Synthetic coverage includes time conversion, missed deadlines, cancellation, draft changes, profile recovery, session-only consent, literal markup, private Bcc addresses, attachments and plain-text fallback. Generate MIME locally with `cargo test --locked --manifest-path crates/delivery/Cargo.toml outgoing::`. Run desktop checks with `cargo test --locked submission::` and `cargo test --locked forms::`. Use disposable data for all checks.

During Undo send or a scheduled countdown, a file drop or Open request keeps the timer and recipients unchanged. To import a file immediately, cancel the pending send first. The draft stays editable.
