# MailWiz calendar

Open **Calendar** or press **Ctrl+2**. The month fills the window. Each square shows the date, with times and titles when space allows. Dots or an overflow count mark extra items. Select a date to open the day beside the grid. In a narrow window, the day takes its place. Choose **Month**, the close button or Escape to return. Hover over a date and choose **+** for quick entry when space allows.

Try the layout with `mailwiz --demo --calendar`. The sample month includes meetings and tasks. To bring in your own dates, [open a calendar file](calendar-files.md) or [refresh a Google or Outlook calendar](calendar-sync.md).

Use the month arrows or **Today** to get around. With a day focused, the left and right arrow keys move one day, up and down move one week, and Page Up and Page Down move one month. The week starts on Monday.

## Plan your day

Choose **New event** and enter a title and optional location. Select **All day** or set start and end times on the same day. Use a 24-hour time such as `09:30`. Select a day and choose **New task** to create a checklist item due on the selected date. Select **Save** to keep it locally. Closing the editor leaves an unfinished draft in this session. **Resume draft** returns to the original day. **Cancel** discards it.

- To repeat an event or task, select **Daily**, **Weekly**, **Monthly** or **Yearly** and enter the total number of occurrences, including the first day. Each date becomes an independent copy. A monthly entry on the 31st skips months with fewer days. A yearly entry on 29 February skips years without a leap day.
- Select **Open tasks** to see outstanding work across all dates, earliest due first. Check **Completed** to finish a task. Select its due date to find it again and clear the checkbox to reopen it. Completion affects just that copy.
- Enter part of a title or location in **Search calendar** to look across dates. Combine it with **Open tasks** to narrow the results. Select a day to return to the day's list. Choose the trash icon and confirm **Remove** to remove a single entry.
- Local changes follow the same profile storage rules as your messages. Check [the user guide](guide.md) for your platform. Export to a private location before closing a temporary session. In the demo, changes last until the window closes.

## Review an import

Select **Review invitation** on a message or **Import calendar** in Calendar. MailWiz opens a review with the number of new entries, each title, location when present, and the dates and times on this device. Each repetition is listed separately. Check each task’s due date and completion state. Dates include the year. For multi-day all-day events, the review shows the first and last days you will see on the calendar. Duplicate events are left out of the preview and counted separately. In narrow windows the instructions wrap above the controls. Scroll down to check each event.

Check the sender and every proposed event. Titles and locations come from the sender and can contain misleading claims. Treat links or instructions in these fields as plain text. Choose **Add 1 event** or **Add … events** (or **Add … items** for a batch containing tasks) to save the listed events locally. **Cancel** or leave Calendar to discard the entire review. Reviewing leaves the saved profile and calendar exports untouched. Finish or cancel the review before choosing a second file. Your unfinished local event keeps its date and draft fields.

In Swedish, choose **Granska inbjudan** or **Importera .ics**. Check **Granska kalenderimport** and confirm with **Lägg till 1 händelse** or **Lägg till … händelser**. För uppgifter väljer du **Lägg till … poster**. **Avbryt** discards every proposed addition.

## Open an invitation

Add a calendar file explicitly. Review each invitation’s source before adding it. MailWiz copies event dates, start and end times, titles, locations and identifiers into the local calendar. Opening a message does not send an RSVP. Imported alarms, organizer and attendee addresses, URLs, attachments, alternate HTML and custom actions are discarded. Text fields display as plain labels. Nothing in an event triggers a network request or opens a file.

An import selects the first new event unless you have an event draft open. Your draft keeps its selected date, and importing new events clears any pending removal confirmation. Reimporting an event with the same UID leaves the original intact. Matching dates, title and location also suppress a duplicate of the same kind with a different identifier. Reimporting a task leaves its local completion state intact. For a changed invitation, verify the sender and details independently before removing the old event. Cancellations and replies cannot delete or update the calendar. File imports remain separate from any linked account.

## Dates and portability

- All-day events retain their dates. A Monday start and Thursday end includes Monday through Wednesday.
- UTC timestamps and recognized IANA time zones such as `Europe/Stockholm` display in the device’s time zone. Exports represent these instants in UTC. Dates require four year digits and two digits each for the month and day. Both the original year and the UTC year must fall between 0001 and 9999.
- A time without a zone, including one created here, follows the device’s local clock. A 09:00 floating event reads 09:00 after travel. A named zone with a missing or ambiguous clock reading during a daylight-saving transition requires export in UTC from the source.
- Use an explicit **DTEND** for event spans. For a recurring event, see the supported rules below. Custom time zone definitions and Windows-specific zone names may need conversion to UTC. The importer rejects unsupported recurrence rules, duration-only spans and malformed records together to prevent a partial import.
- Export produces a UTF-8 iCalendar file for the entire local calendar. It includes event identifiers and locations. Check those details before sharing it. Save the original invitation for information outside the supported fields.

## Repetitions and tasks in calendar files

MailWiz expands a limited [iCalendar recurrence rule](https://www.rfc-editor.org/rfc/rfc5545.html#section-3.3.10) before the import review. For example, a team sync with `DTSTART:20300612T090000` and `RRULE:FREQ=WEEKLY;INTERVAL=2;COUNT=4` starts on 12 June and appears every other Wednesday for four meetings. Add `EXDATE:20300626T090000` to skip the second meeting. The review then shows 12 June, 10 July and 24 July.

- Use a date, floating clock time or UTC for repeating events. Use one **FREQ** of DAILY, WEEKLY, MONTHLY or YEARLY, **COUNT** from 1 through 366, and optionally **INTERVAL** from 1 through 365. A weekly rule may include the starting weekday in **BYDAY**. **EXDATE** values must match the start's date or time type. The count includes excluded dates.
- For repeating events with a named time zone, open-ended rules, **UNTIL**, extra dates, multiple weekdays or modified exceptions, export individual dates at the source. Check the original time zone before accepting. A failed batch adds nothing. MailWiz keeps and exports each accepted occurrence individually. Changing one occurrence has no effect on others.
- [iCalendar tasks](https://www.rfc-editor.org/rfc/rfc5545.html#section-3.6.2) need **VTODO** with a **DUE** date or time. MailWiz keeps the title, location, UID, deadline and completion state. **IN-PROCESS** becomes open. An optional start time must precede the due date and is omitted from the saved copy. Repeating tasks created locally export as individual tasks. Export externally repeating tasks as separate deadlines before import.
- The local calendar includes every saved task, including completed ones. VTODO support varies by calendar app. Exports contain readable text. Check the entire calendar, including task details, before sharing a file.

## Try a sample event

Save this text as `studio.ics` with UTF-8 encoding. Choose **Import calendar** in a demo session, check the dates and location, then select **Cancel**. Check the calendar is unchanged. Import the file again, check the details and choose **Add 1 event**. Check 12 and 13 June 2030. Both days should show **Studio visit**. Studio visit should end before the 14th. Import the file again and check that there is still a single event. To keep it, export to a new filename.

```text
BEGIN:VCALENDAR
VERSION:2.0
PRODID:-//BatchRouter//MailWiz Sample//EN
BEGIN:VEVENT
UID:sample-2030@example.invalid
DTSTAMP:20300101T100000Z
DTSTART;VALUE=DATE:20300612
DTEND;VALUE=DATE:20300614
SUMMARY:Studio visit
LOCATION:Room 2
END:VEVENT
END:VCALENDAR
```

## Implementation and checks

The Rust crate under `crates/agenda` owns the calendar and parsing logic. The application supplies file selection and persistence. Serialization includes saved events and tasks. The reader accepts up to 4 MiB per import, 50,000 input lines, 8,192 bytes per unfolded line, 512 bytes per saved text field and 1,024 combined events and tasks after expanding repetitions (before deduplication) in a batch or in the saved calendar. Limit errors leave the existing calendar intact.

Run `cargo test --locked --manifest-path crates/agenda/Cargo.toml` using synthetic fixtures. For the live app, try both languages, narrow and wide layouts, duplicate imports, confirmation and cancellation, and a relaunch with disposable data.

The implementation follows iCalendar event dates, text escaping and line folding and treats invitations as untrusted input. [RFC 5545, event definition](https://www.rfc-editor.org/rfc/rfc5545.html#section-3.6.1) · [RFC 5545, content lines](https://www.rfc-editor.org/rfc/rfc5545.html#section-3.1) · [RFC 5546, invitation security](https://www.rfc-editor.org/rfc/rfc5546.html#section-6)
