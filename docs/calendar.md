# MailWiz calendar

Open **Calendar** and select a day. Dots mark days with saved events. Use the month arrows or **Today** to get around. With a day focused, the left and right arrow keys move one day, up and down move one week, and Page Up and Page Down move one month. The week starts on Monday.

Choose **New event**, enter a title, optional location and either **All day** or a start and end on the same day. Use a 24-hour time such as `09:30`. **Save** records the event locally. To delete it, select its day and choose the trash icon, then confirm **Remove**. The language follows MailWiz’s English or Swedish preference. On macOS and Linux, export your events before closing the session. On Windows, the app protects its saved calendar inside the user profile. The demo keeps sample changes in memory on every platform.

## Review an import

Select **Review invitation** on a message or **Import .ics** in Calendar. MailWiz opens a review with the number of new events, each title, location when present, and the dates and times on this device. Dates include the year. For multi-day all-day events, the review shows the first and last days you will see on the calendar. Duplicate events are left out of the preview and counted separately. In narrow windows the instructions wrap above the controls. Scroll down to check each event.

Check the sender and every proposed event. Titles and locations come from the sender and can contain misleading claims. Treat links or instructions in these fields as plain text. Choose **Add 1 event** or **Add … events** to save the listed events locally. **Cancel** or leave Calendar to discard the entire review. Reviewing leaves the saved profile and calendar exports untouched. Finish or cancel the review before choosing a second file. Your unfinished local event keeps its date and draft fields.

In Swedish, choose **Granska inbjudan** or **Importera .ics**. Check **Granska kalenderimport** and confirm with **Lägg till 1 händelse** or **Lägg till … händelser**. **Avbryt** discards every proposed addition.

## Open an invitation

Add a calendar file explicitly. Review each invitation’s source before adding it. MailWiz copies event dates, start and end times, titles, locations and identifiers into the local calendar. Opening a message does not send an RSVP. Imported alarms, organizer and attendee addresses, URLs, attachments, alternate HTML and custom actions are discarded. Text fields display as plain labels. Nothing in an event triggers a network request or opens a file.

An import selects the first new event unless you have an event draft open. Your draft keeps its selected date, and importing new events clears any pending removal confirmation. Reimporting an event with the same UID leaves the original intact. Matching dates, title and location also suppress a duplicate with a different identifier. For a changed invitation, verify the sender and details independently before removing the old event. Cancellations and replies cannot delete or update the calendar. No cloud synchronization is configured.

## Dates and portability

- All-day events retain their dates. A Monday start and Thursday end includes Monday through Wednesday.
- UTC timestamps and recognized IANA time zones such as `Europe/Stockholm` display in the device’s time zone. Exports represent these instants in UTC. Dates require four year digits and two digits each for the month and day. Both the original year and the UTC year must fall between 0001 and 9999.
- A time without a zone, including one created here, follows the device’s local clock. A 09:00 floating event reads 09:00 after travel. A named zone with a missing or ambiguous clock reading during a daylight-saving transition requires export in UTC from the source.
- Choose an iCalendar file with individual events and explicit end dates or times when available. Convert recurrence rules to individual events before import. Custom time zone definitions and Windows-specific zone names may need conversion to UTC. The importer rejects unsupported recurrence rules, duration-only spans and malformed records together to prevent a partial import.
- Export produces a UTF-8 iCalendar file for the entire local calendar. It includes event identifiers and locations. Check those details before sharing it. Save the original invitation for information outside the supported fields.

## Try a sample event

Save this text as `studio.ics` with UTF-8 encoding. Choose **Import .ics** in a demo session, check the dates and location, then select **Cancel**. Check the calendar is unchanged. Import the file again, check the details and choose **Add 1 event**. Check 12 and 13 June 2030. Both days should show **Studio visit**. The 14th should be empty. Import the file again and check that there is still a single event. To keep it, export to a new filename.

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

The Rust crate under `crates/agenda` owns the calendar and parsing logic. The application supplies file selection and persistence. Serialization includes saved events only. The reader accepts up to 4 MiB per import, 50,000 input lines, 8,192 bytes per unfolded line, 512 bytes per saved text field and 1,024 events in the calendar. Limit errors leave the existing calendar intact.

Run `cargo test --locked --manifest-path crates/agenda/Cargo.toml` using synthetic fixtures. For the live app, try both languages, narrow and wide layouts, duplicate imports, confirmation and cancellation, and a relaunch with disposable data.

The implementation follows iCalendar event dates, text escaping and line folding and treats invitations as untrusted input. [RFC 5545, event definition](https://www.rfc-editor.org/rfc/rfc5545.html#section-3.6.1) · [RFC 5545, content lines](https://www.rfc-editor.org/rfc/rfc5545.html#section-3.1) · [RFC 5546, invitation security](https://www.rfc-editor.org/rfc/rfc5546.html#section-6)
