//! Decode local calendar files for the agenda's normal, atomic review.
//! Treat spreadsheet cells as inert text. Never follow links, run formulae,
//! translate invitation actions or put unvalidated data into a property name.
use chrono::{Datelike, NaiveDate, NaiveTime};
use std::fmt::Write as _;
use std::iter::Peekable;
use std::str::Chars;

const MAX_BYTES: usize = crate::sandbox::INPUT;
const MAX_CELL: usize = 64 * 1024;
const MAX_COLUMNS: usize = 64;
const MAX_EVENTS: usize = 1_024;
const SIZE: &str = "Calendar too large. Choose a smaller export.";
const ENCODING: &str = "Use UTF-8 or UTF-16 with a byte order mark.";
const QUOTES: &str = "Check separators, line breaks and double quotes.";
const DATE: &str = "Use a real date in YYYY-MM-DD or US M/D/YYYY format.";
const TIME: &str = "Use H:MM, H:MM:SS or a 12-hour time with AM or PM.";
const LEGACY: &str = "Export this vCalendar as UTF-8 iCalendar with explicit dates and times.";

pub(crate) fn decode(extension: &str, bytes: &[u8]) -> Result<String, String> {
    if extension.len() > 16 {
        return Err("Choose a supported calendar file.".into());
    }
    let ext = extension
        .strip_prefix('.')
        .unwrap_or(extension)
        .to_ascii_lowercase();
    let text = decode_text(bytes)?;
    match ext.as_str() {
        "ics" | "ical" | "icalendar" => Ok(text),
        "vcs" => {
            check_vcalendar(&text)?;
            Ok(text)
        }
        "csv" => table(&text, ','),
        "tsv" => table(&text, '\t'),
        _ => Err("Choose an iCalendar, vCalendar or calendar spreadsheet file.".into()),
    }
}

fn decode_text(bytes: &[u8]) -> Result<String, &'static str> {
    if bytes.len() > MAX_BYTES {
        return Err(SIZE);
    }
    let text = if let [a, b, rest @ ..] = bytes
        && matches!((*a, *b), (0xff, 0xfe) | (0xfe, 0xff))
    {
        let (pairs, trailing) = rest.as_chunks::<2>();
        if !trailing.is_empty() {
            return Err(ENCODING);
        }
        let units = pairs.iter().map(|p| {
            if *a == 0xff {
                u16::from_le_bytes(*p)
            } else {
                u16::from_be_bytes(*p)
            }
        });
        let mut out = String::new();
        for ch in char::decode_utf16(units) {
            out.push(ch.map_err(|_| ENCODING)?);
            if out.len() > MAX_BYTES {
                return Err(SIZE);
            }
        }
        out
    } else {
        let text = std::str::from_utf8(bytes).map_err(|_| ENCODING)?;
        text.strip_prefix('\u{feff}').unwrap_or(text).to_owned()
    };
    if text.trim().is_empty()
        || text
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
    {
        return Err("Choose a nonempty text calendar without control characters.");
    }
    Ok(text)
}

// Legacy offset definitions and encoded fields have semantics the iCalendar
// reader cannot reproduce. Only allow the shared, plain event subset.
fn check_vcalendar(text: &str) -> Result<(), &'static str> {
    let mut event = false;
    for raw in text.lines() {
        if raw.is_empty() {
            continue;
        }
        if raw.len() > 8192 || raw.starts_with([' ', '\t']) || raw.contains('\r') {
            return Err(LEGACY);
        }
        let (field, value) = raw.split_once(':').ok_or(LEGACY)?;
        let key = field.to_ascii_uppercase();
        match key.as_str() {
            "BEGIN" | "END" if value.eq_ignore_ascii_case("VEVENT") => {
                if key == "BEGIN" {
                    event = true;
                }
            }
            "BEGIN" | "END" if value.eq_ignore_ascii_case("VCALENDAR") => (),
            "VERSION" if matches!(value, "1.0" | "2.0") => (),
            "DTSTART" | "DTEND" | "SUMMARY" | "LOCATION" | "UID" | "STATUS" | "METHOD"
            | "DESCRIPTION" | "CLASS" | "DTSTAMP" | "LAST-MODIFIED" | "PRODID" | "AALARM"
            | "DALARM" | "MALARM" | "PALARM" => (),
            _ => return Err(LEGACY),
        }
    }
    event.then_some(()).ok_or(LEGACY)
}

// Process one record at a time, keeping quoted line breaks inside a single
// field. A quote may start only at a field boundary and ends before a separator.
fn record(chars: &mut Peekable<Chars<'_>>, delimiter: char) -> Result<Vec<String>, &'static str> {
    let mut fields = Vec::new();
    loop {
        if fields.len() == MAX_COLUMNS {
            return Err("Use at most 64 columns.");
        }
        let mut field = String::new();
        let mut quoted = chars.next_if_eq(&'"').is_some();
        let mut closed = false;
        let more = loop {
            let Some(ch) = chars.next() else {
                if quoted {
                    return Err(QUOTES);
                }
                break false;
            };
            match ch {
                '"' if quoted && chars.next_if_eq(&'"').is_some() => field.push('"'),
                '"' if quoted => {
                    quoted = false;
                    closed = true;
                }
                '"' => return Err(QUOTES),
                c if !quoted && c == delimiter => break true,
                '\n' if !quoted => break false,
                '\r' if !quoted => {
                    chars.next_if_eq(&'\n').ok_or(QUOTES)?;
                    break false;
                }
                _ if closed => return Err(QUOTES),
                _ => field.push(ch),
            }
            if field.len() > MAX_CELL {
                return Err("Each field must fit in 64 KiB.");
            }
        };
        fields.push(field);
        if !more {
            return Ok(fields);
        }
    }
}

struct Columns {
    names: Vec<String>,
    outlook: bool,
}

impl Columns {
    fn new(headers: Vec<String>) -> Result<Self, &'static str> {
        let mut names = Vec::new();
        let mut outlook = false;
        for header in headers {
            let name = header.trim().to_ascii_lowercase();
            if name.is_empty() || name.len() > 100 || names.contains(&name) {
                return Err("Give every calendar column one unique English heading.");
            }
            match name.as_str() {
                "subject" | "start date" | "start time" | "end date" | "end time"
                | "all day event" | "description" | "location" | "private" => (),
                "reminder on/off"
                | "reminder date"
                | "reminder time"
                | "meeting organizer"
                | "required attendees"
                | "optional attendees"
                | "meeting resources"
                | "billing information"
                | "mileage"
                | "priority"
                | "sensitivity"
                | "show time as" => outlook = true,
                "categories" => (),
                _ => {
                    return Err(
                        "Use English Google Calendar or Outlook event columns. Export other layouts, zones or recurrence as .ics.",
                    );
                }
            }
            names.push(name);
        }
        if !["subject", "start date"]
            .iter()
            .all(|&s| names.iter().any(|n| n == s))
        {
            return Err("Include Subject and Start Date in the calendar header.");
        }
        Ok(Self { names, outlook })
    }

    fn event(&self, row: &[String], out: &mut String) -> Result<(), &'static str> {
        if self.names.len() != row.len() {
            return Err("Use the same number of columns as in the header.");
        }
        let get = |field: &str| {
            self.names
                .iter()
                .position(|n| n == field)
                .map_or("", |i| row[i].trim())
        };
        let title = get("subject");
        let place = get("location");
        if title.is_empty() || title.len() > 512 || place.len() > 512 {
            return Err("Include a title. Keep title and location within 512 UTF-8 bytes each.");
        }
        let start = day(get("start date"))?;
        let end = (!get("end date").is_empty())
            .then(|| day(get("end date")))
            .transpose()?;
        let first = time(get("start time"))?;
        let last = time(get("end time"))?;
        let all_day = match get("all day event").to_ascii_lowercase().as_str() {
            "true" | "yes" | "1" => true,
            "false" | "no" | "0" => false,
            "" => first.is_none() && last.is_none(),
            _ => return Err("Use True or False for All Day Event."),
        };
        out.push_str("BEGIN:VEVENT\r\n");
        if all_day {
            if first.into_iter().chain(last).any(|t| t != NaiveTime::MIN) {
                return Err("All-day events need empty or midnight times.");
            }
            // Sheets using Google's field definitions name the last included
            // day. A full Outlook export uses the following midnight.
            let through = end.unwrap_or(start);
            let stop = if self.outlook && through > start {
                through
            } else {
                through
                    .succ_opt()
                    .filter(|v| v.year() <= 9999)
                    .ok_or(DATE)?
            };
            if through < start {
                return Err("End Date precedes Start Date.");
            }
            write!(
                out,
                "DTSTART;VALUE=DATE:{}\r\nDTEND;VALUE=DATE:{}\r\n",
                start.format("%Y%m%d"),
                stop.format("%Y%m%d")
            )
            .unwrap();
        } else {
            let begin = start.and_time(first.ok_or("Set Start Time or mark the event all day.")?);
            write!(out, "DTSTART:{}\r\n", begin.format("%Y%m%dT%H%M%S")).unwrap();
            if let Some(last) = last {
                let finish = end.unwrap_or(start).and_time(last);
                if finish <= begin {
                    return Err("Use an end after the start. Give overnight events an End Date.");
                }
                write!(out, "DTEND:{}\r\n", finish.format("%Y%m%dT%H%M%S")).unwrap();
            } else if end.is_some() {
                return Err("Include End Time with the End Date of a timed event.");
            }
        }
        text_field(out, "SUMMARY:", title);
        if !place.is_empty() {
            text_field(out, "LOCATION:", place);
        }
        out.push_str("END:VEVENT\r\n");
        Ok(())
    }
}

fn text_field(out: &mut String, name: &str, text: &str) {
    out.push_str(name);
    for c in text.chars() {
        match c {
            '\\' | ';' | ',' => {
                out.push('\\');
                out.push(c);
            }
            c if c.is_whitespace() => out.push(' '),
            _ => out.push(c),
        }
    }
    out.push_str("\r\n");
}

fn number(s: &str, min: usize, max: usize) -> Option<u32> {
    if (min..=max).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_digit()) {
        s.parse().ok()
    } else {
        None
    }
}

fn day(s: &str) -> Result<NaiveDate, &'static str> {
    let (year, month, date) = if let Some((month, rest)) = s.split_once('/') {
        let (date, year) = rest.split_once('/').ok_or(DATE)?;
        (year, number(month, 1, 2), number(date, 1, 2))
    } else {
        let (year, rest) = s.split_once('-').ok_or(DATE)?;
        let (month, date) = rest.split_once('-').ok_or(DATE)?;
        (year, number(month, 2, 2), number(date, 2, 2))
    };
    let year = number(year, 4, 4).filter(|v| *v > 0).ok_or(DATE)?;
    NaiveDate::from_ymd_opt(year as i32, month.ok_or(DATE)?, date.ok_or(DATE)?).ok_or(DATE)
}

fn time(input: &str) -> Result<Option<NaiveTime>, &'static str> {
    if input.is_empty() {
        return Ok(None);
    }
    let upper = input.to_ascii_uppercase();
    let suffix = upper
        .strip_suffix("AM")
        .map(|v| (v, false))
        .or_else(|| upper.strip_suffix("PM").map(|v| (v, true)));
    let clock = suffix.map_or(upper.as_str(), |(s, _)| s.trim_end());
    let mut parts = clock.split(':');
    let mut hours = number(parts.next().ok_or(TIME)?, 1, 2).ok_or(TIME)?;
    let minutes = number(parts.next().ok_or(TIME)?, 2, 2).ok_or(TIME)?;
    let seconds = match parts.next() {
        Some(s) => number(s, 2, 2).ok_or(TIME)?,
        None => 0,
    };
    if parts.next().is_some() {
        return Err(TIME);
    }
    if let Some((_, pm)) = suffix {
        if !(1..=12).contains(&hours) {
            return Err(TIME);
        }
        hours = hours % 12 + 12 * u32::from(pm);
    }
    NaiveTime::from_hms_opt(hours, minutes, seconds)
        .map(Some)
        .ok_or(TIME)
}

fn table(text: &str, delimiter: char) -> Result<String, String> {
    let mut chars = text.chars().peekable();
    let headers = record(&mut chars, delimiter).map_err(|e| format!("Calendar header. {e}"))?;
    let schema = Columns::new(headers)?;
    let mut out =
        String::from("BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//BatchRouter//MailWiz//EN\r\n");
    let mut count = 0;
    while chars.peek().is_some() {
        if chars.peek() == Some(&'\n') {
            chars.next();
            continue;
        }
        if chars.peek() == Some(&'\r') {
            chars.next();
            chars.next_if_eq(&'\n').ok_or(QUOTES)?;
            continue;
        }
        if count == MAX_EVENTS {
            return Err(SIZE.into());
        }
        count += 1;
        let row = record(&mut chars, delimiter).and_then(|row| schema.event(&row, &mut out));
        row.map_err(|e| format!("Calendar row {}. {e}", count + 1))?;
    }
    if count == 0 {
        return Err("Include at least one event under the calendar header.".into());
    }
    out.push_str("END:VCALENDAR\r\n");
    if out.len() > MAX_BYTES {
        return Err(SIZE.into());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use mailwiz_agenda::Agenda;

    const EVENT: &str = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nSUMMARY:Snö ⛄\r\nDTSTART:20300113T120000Z\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
    const COLUMNS: &str = "Subject,Start Date,Start Time,End Date,End Time,All Day Event,Location,Description,Private\r\n";

    fn read(ext: &str, s: &str) -> String {
        let text = decode(ext, s.as_bytes()).unwrap();
        let mut agenda = Agenda::default();
        assert_eq!(agenda.review(&text, false), Ok(1));
        assert!(agenda.reviewing() && agenda.is_empty());
        agenda.cancel_review();
        assert!(agenda.is_empty() && !agenda.reviewing());
        assert_eq!(agenda.import(&text), Ok(1));
        assert_eq!(agenda.import(&text), Ok(0));
        agenda.export()
    }

    #[test]
    fn encodings_and_extensions_use_the_existing_review() {
        for ext in [".ICS", "iCal", "ICALENDAR", "VCS"] {
            assert!(read(ext, &format!("\u{feff}{EVENT}")).contains("SUMMARY:Snö ⛄"));
        }
        let s = EVENT.replace('⛄', "🗓");
        for little in [true, false] {
            let bytes = std::iter::once(0xfeff)
                .chain(s.encode_utf16())
                .flat_map(|u| {
                    if little {
                        u.to_le_bytes()
                    } else {
                        u.to_be_bytes()
                    }
                })
                .collect::<Vec<_>>();
            assert_eq!(decode("ics", &bytes).unwrap(), s);
        }
        for bytes in [
            &[0xff, 0xfe, 0][..],
            &[0xfe, 0xff, 0xd8, 0],
            &[0xff, 0xfe, 0, 0],
            &[0xff],
            b"a\0b",
            b"",
        ] {
            assert!(decode("ics", bytes).is_err());
        }
        assert!(decode("zip", EVENT.as_bytes()).is_err());
        assert!(decode("ifb", EVENT.as_bytes()).is_err());
        assert!(decode("ics", &vec![b'a'; MAX_BYTES + 1]).is_err());
        let expanded = [0xff, 0xfe]
            .into_iter()
            .chain(
                [0x00, 0x4e]
                    .into_iter()
                    .cycle()
                    .take((MAX_BYTES / 3 + 1) * 2),
            )
            .collect::<Vec<_>>();
        assert!(decode("ics", &expanded).is_err());
    }

    #[test]
    fn legacy_calendar_requires_explicit_plain_events() {
        let v1 = EVENT.replace("2.0", "1.0");
        assert!(read("vcs", &v1).contains("DTSTART:20300113T120000Z"));
        for extra in [
            "TZ:-0500",
            "RRULE:D1 #25",
            "SUMMARY;ENCODING=QUOTED-PRINTABLE:=C3=B6",
            "BEGIN:VFREEBUSY",
            "DAYLIGHT:TRUE",
        ] {
            let source = v1.replace("SUMMARY:Snö ⛄", extra);
            assert!(decode("vcs", source.as_bytes()).is_err());
        }
    }

    #[test]
    fn quoted_google_fields_are_text_and_cell_newlines_cannot_inject_events() {
        let row = "\"Review, \"\"green\"\"\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nDTSTART:19991231\",2/29/2028,11:59 pm,3/1/2028,12:04 AM,False,\"A;B, C\\D\",\"=HYPERLINK(\"\"https://example.invalid\"\")\r\ntest\",True";
        let result = read("csv", &format!("\u{feff}{COLUMNS}{row}"));
        assert!(result.contains("DTSTART:20280229T235900"));
        assert!(result.contains("DTEND:20280301T000400"));
        assert!(result.contains("SUMMARY:Review\\, \"green\""));
        assert!(result.contains("LOCATION:A\\;B\\, C\\\\D"));
        assert_eq!(result.matches("\r\nBEGIN:VEVENT\r\n").count(), 1);
        assert!(!result.contains("example.invalid"));
    }

    #[test]
    fn google_last_day_is_included_and_outlook_midnight_is_exclusive() {
        let google = read(
            "csv",
            "Subject,Start Date,End Date,All Day Event\nStudio,06/13/2030,06/14/2030,True\n",
        );
        assert!(google.contains("DTEND;VALUE=DATE:20300615"));
        let outlook = read(
            "csv",
            "\"Subject\",\"Start Date\",\"Start Time\",\"End Date\",\"End Time\",\"All day event\",\"Reminder on/off\",\"Required Attendees\",\"Show time as\"\r\n\"Studio\",\"6/13/2030\",\"12:00:00 AM\",\"6/14/2030\",\"12:00:00 AM\",\"True\",\"True\",\"fake@example.invalid\",\"2\"\r\n",
        );
        assert!(outlook.contains("DTEND;VALUE=DATE:20300614"));
        assert!(!outlook.contains("ATTENDEE") && !outlook.contains("VALARM"));
        let single = read("csv", "Subject,Start Date\nStudio,2028-02-29\n");
        assert!(single.contains("DTEND;VALUE=DATE:20280301"));
    }

    #[test]
    fn tsv_supports_reordered_columns_and_second_precision() {
        let fields = "start time\tSUBJECT\tstart date\tend time\tall day event\n12:00:01 PM\t\"Plan\tÅ\"\t2030-03-04\t15:00:06\tfalse";
        let output = read("tsv", fields);
        assert!(output.contains("SUMMARY:Plan Å"));
        assert!(output.contains("DTSTART:20300304T120001"));
        assert!(output.contains("DTEND:20300304T150006"));
        assert!(decode("csv", fields.as_bytes()).is_err());
    }

    #[test]
    fn no_partial_events_or_recovered_quotes_after_bad_record() {
        for bad in [
            "No date,2027-02-29",
            "short,04/30/31",
            "locale,31/05/2030",
            "incomplete",
            "Too,many,fields",
            "\"unfinished,2028-04-04",
            "bad\"cell,2027-01-04",
            "\"title\"junk,2028-04-03",
            "missing,",
            "😺,😺",
            ",2026-03-12",
            "Year zero,0000-01-01",
        ] {
            let file = format!("Subject,Start Date\nOK,2028-03-12\n{bad}");
            let err = decode("csv", file.as_bytes()).unwrap_err();
            assert!(err.starts_with("Calendar row 3."), "{bad} {err}");
            assert!(!err.contains(bad));
        }
    }

    #[test]
    fn ambiguous_fields_and_unrepresentable_time_spans_are_rejected() {
        for row in [
            "X,2030-01-01,10:00,2030-01-01,09:00,False,,,",
            "X,2030-01-01,10:00,2030-01-01,12:00,True,,,",
            "X,2030-01-01,00:00 AM,,10:00,False,,,",
            "X,2030-01-01,15:00 PM,,18:00,False,,,",
            "X,2030-01-01,12:00,,10:00,False,,,",
            "X,2030-01-01,00:30,2030-01-01,,False,,,",
            "X,2030-01-01,,,,False,,,",
            "X,2030-01-01,11:00Z,,,False,,,",
            "X,2030-01-01,12:30:60,,,False,,,",
            "X,2030-01-01,24:00,,,False,,,",
            "X,2030-01-01,23:10,,,Later,,,",
            "X,2030-01-01,,2029-12-31,,True,,,",
            "X,9999-12-31,,,,True,,,",
        ] {
            assert!(
                decode("csv", format!("{COLUMNS}{row}").as_bytes()).is_err(),
                "{row}"
            );
        }
        for bad in [
            "Subject,Start Date,subject",
            "Subject,Timezone",
            "Start Date",
            "Subject,Start Date,Recurrence",
            "Start Date,Subject,Start Time Zone",
        ] {
            assert!(decode("csv", format!("{bad}\nX,2027-02-06,foo").as_bytes()).is_err());
        }
    }

    #[test]
    fn bounded_synthetic_data() {
        let header = "Subject,Start Date\n";
        let n = format!("{header}{}", "Item,2027-04-01\n".repeat(MAX_EVENTS));
        assert!(decode("csv", n.as_bytes()).is_ok());
        assert!(decode("csv", format!("{n}extra,2027-04-01").as_bytes()).is_err());
        assert!(
            decode(
                "csv",
                format!("{header}{},2027-04-01", "Ö".repeat(257)).as_bytes()
            )
            .is_err()
        );
        assert!(
            decode(
                "csv",
                format!(
                    "Subject,Start Date,Description\nX,2027-01-01,{}",
                    "a".repeat(MAX_CELL + 1)
                )
                .as_bytes()
            )
            .is_err()
        );
        assert!(decode("csv", format!("{}a\n", ",".repeat(MAX_COLUMNS)).as_bytes()).is_err());
    }
}
