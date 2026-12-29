# Open a calendar file

Choose **Open** or press Ctrl+O. You can also drop a single file onto MailWiz. Check the titles, dates, locations and times in [Calendar review](calendar.md#review-an-import). Confirm the batch to add the new entries locally, or cancel to discard it. A malformed event stops the entire file. Opening a local file creates a snapshot. Later changes at the source require another export.

## Google Calendar and Outlook

- In [Google Calendar on a computer](https://support.google.com/calendar/answer/37111?hl=en), export the calendar. If you receive a ZIP, extract it first and open one `.ics` file at a time.
- In [classic Outlook](https://support.microsoft.com/en-us/outlook/export-an-outlook-calendar-to-google-calendar), save the calendar as iCalendar and check the date range. Choose a smaller range for large calendars. For named zones the reader cannot recognize, export with UTC times.
- MailWiz also opens `.ical` and `.icalendar` through the same iCalendar reader. Simple `.vcs` vCalendar events can use plain titles, locations, compact dates and explicit local or UTC times. Re-export encoded text, offset definitions, folded lines or recurring vCalendar files as `.ics`. Free/busy reports and subscription links need a separate event export.

## Import a spreadsheet

Use a comma-delimited `.csv` or tab-delimited `.tsv` with English column names. Save in UTF-8 or UTF-16 with a byte order mark. The column order can vary. Include **Subject** and **Start Date**. This example uses the [Google Calendar CSV headings](https://support.google.com/calendar/answer/37118?hl=en).

```csv
Subject,Start Date,Start Time,End Date,End Time,All Day Event,Location
"Design, review",2030-06-03,9:30 AM,2030-06-03,10:30 AM,False,"Studio, Room A"
Festival,2030-06-06,,2030-06-07,,True,Harbour
```

- Use `YYYY-MM-DD` or US `M/D/YYYY`. Slash dates always put the month first. Convert other regional dates to year-first form. Use a 24-hour time such as `14:05` or `2:05:30 PM`. Spreadsheet times follow the device's local clock. Export an ICS file to preserve UTC timestamps, named time zones or supported repetitions.
- For timed entries, supply Start Time. End Time uses the same day unless you include End Date. Use a later end date for overnight events. If a timed event has an End Date, give it an End Time too.
- For an all-day event, set **All Day Event** to True. Empty times also imply an all-day event when this flag is empty. A missing End Date or the same date means one day. With Google-style headings, End Date is the last included day. The festival above covers June 6 and 7. A full English Outlook export includes columns such as **Reminder on/off** or **Show time as**. MailWiz treats a later End Date in that layout as the [following midnight](https://learn.microsoft.com/en-us/exchange/client-developer/exchange-web-services/how-to-create-all-day-events-by-using-ews-in-exchange). For a reduced Outlook spreadsheet, check the last included day before importing.
- Wrap fields containing separators or line breaks in double quotes. Double each embedded quote. A newline in a title or place becomes a space. The calendar keeps Subject, Start, End and Location. Descriptions, guests, links, private flags, formulas, attachments and reminders have no separate effect. Check sensitive titles before sharing an export.
- An unrecognized heading, time zone or recurrence column stops conversion. Use a separate row for each event or export calendar data as ICS. A file can contain up to 1,024 entries and 64 columns. Title and location each allow 512 UTF-8 bytes. Each cell has a 64 KiB limit. File size and decoded text are each limited to 4 MiB. The existing [calendar limits and duplicate checks](calendar.md) also apply.

Spreadsheet records follow [CSV quoting rules](https://www.rfc-editor.org/rfc/rfc4180.html#section-2). MailWiz converts event fields to inert iCalendar text and uses an [exclusive end date](https://www.rfc-editor.org/rfc/rfc5545.html#section-3.6.1) internally. The review runs locally. No links are opened and no attendee is notified.
