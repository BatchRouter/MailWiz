//! Parse a small subset of iCalendar. Every field is untrusted, including UIDs.
use super::{Event, MAX_EVENTS, MAX_INPUT, MAX_TEXT, When, lang, new_uid, safe_text};
use chrono::{Datelike, NaiveDate, NaiveDateTime, TimeZone, Utc};
use chrono_tz::Tz;
use std::fmt::Write as _;

const MAX_LINE: usize = 8_192;
const MAX_LINES: usize = 50_000;

#[derive(Debug)]
pub(super) enum Failure {
    Invalid,
    Limit,
    Time,
    Series,
    Duration,
    Cancellation,
    Empty,
}

impl Failure {
    pub(super) fn message(&self, sv: bool) -> &'static str {
        match self {
            Self::Invalid => lang(
                sv,
                "Invalid calendar. Check the event and its dates.",
                "Ogiltig kalender. Kontrollera händelsen och dess datum.",
            ),
            Self::Limit => lang(
                sv,
                "Calendar too large. Import a smaller selection with shorter fields.",
                "Kalendern är för stor. Importera färre händelser med kortare fält.",
            ),
            Self::Time => lang(
                sv,
                "Unknown time zone or ambiguous time. Export in UTC and try again.",
                "Okänd tidszon eller tvetydig tid. Exportera i UTC och försök igen.",
            ),
            Self::Duration => lang(
                sv,
                "This event uses a duration. Export it with an explicit end time (DTEND).",
                "Händelsen har en varaktighet. Exportera med en angiven sluttid (DTEND).",
            ),
            Self::Series => lang(
                sv,
                "Recurring events need separate dates. Export individual occurrences.",
                "Återkommande händelser kräver separata datum. Exportera enskilda tillfällen.",
            ),
            Self::Cancellation => lang(
                sv,
                "Check the cancellation against your calendar before removing an event.",
                "Kontrollera avbokningen i kalendern innan du tar bort en händelse.",
            ),
            Self::Empty => lang(
                sv,
                "No events found. Choose an iCalendar file with an event.",
                "Inga händelser hittades. Välj en iCalendar-fil med en händelse.",
            ),
        }
    }
}

fn unescape(raw: &str) -> Result<String, Failure> {
    let mut chars = raw.chars();
    let mut out = String::new();
    while let Some(c) = chars.next() {
        out.push(if c == '\\' {
            match chars.next() {
                Some('n' | 'N') => ' ',
                Some(x @ ('\\' | ';' | ',')) => x,
                _ => return Err(Failure::Invalid),
            }
        } else {
            c
        });
    }
    let text = safe_text(&out);
    if text.len() > MAX_TEXT {
        return Err(Failure::Limit);
    }
    Ok(text)
}

fn date(params: &[&str], value: &str) -> Result<When, Failure> {
    let mut tz = None;
    let mut kind = None;
    for param in params {
        let (key, val) = param.split_once('=').ok_or(Failure::Invalid)?;
        let val = val.trim_matches('"');
        if key.eq_ignore_ascii_case("TZID") {
            if tz.is_some() {
                return Err(Failure::Time);
            }
            tz = Some(val.parse::<Tz>().map_err(|_| Failure::Time)?);
        } else if key.eq_ignore_ascii_case("VALUE")
            && kind.replace(val.to_ascii_uppercase()).is_some()
        {
            return Err(Failure::Invalid);
        }
    }
    let bare = value.strip_suffix('Z').unwrap_or(value);
    if !bare.bytes().enumerate().all(|(i, b)| {
        if i == 8 {
            b == b'T'
        } else {
            b.is_ascii_digit()
        }
    }) {
        return Err(Failure::Invalid);
    }
    let is_day = value.len() == 8;
    if let Some(kind) = kind
        && kind != if is_day { "DATE" } else { "DATE-TIME" }
    {
        return Err(Failure::Invalid);
    }
    if is_day && tz.is_none() {
        let day = NaiveDate::parse_from_str(value, "%Y%m%d").map_err(|_| Failure::Invalid)?;
        return (day.year() > 0)
            .then_some(When::Date(day))
            .ok_or(Failure::Invalid);
    }
    if bare.len() != 15 {
        return Err(Failure::Invalid);
    }
    let time =
        NaiveDateTime::parse_from_str(bare, "%Y%m%dT%H%M%S").map_err(|_| Failure::Invalid)?;
    if time.year() < 1 {
        return Err(Failure::Invalid);
    }
    match (tz, bare != value) {
        (Some(_), true) => Err(Failure::Time),
        (Some(zone), false) => zone
            .from_local_datetime(&time)
            .single()
            .map(|t| t.to_utc())
            .filter(|t| (1..=9999).contains(&t.year()))
            .map(When::Instant)
            .ok_or(Failure::Time),
        (None, true) => Ok(When::Instant(time.and_utc())),
        (None, false) => Ok(When::Floating(time)),
    }
}

#[derive(Default)]
struct Pending {
    start: Option<When>,
    end: Option<When>,
    title: Option<String>,
    place: Option<String>,
    uid: Option<String>,
}

impl Pending {
    fn property(&mut self, field: &str, params: &[&str], value: &str) -> Result<(), Failure> {
        let previous = match field {
            "DTSTART" => self.start.replace(date(params, value)?).is_some(),
            "DTEND" => self.end.replace(date(params, value)?).is_some(),
            "LOCATION" => self.place.replace(unescape(value)?).is_some(),
            "UID" => self.uid.replace(unescape(value)?).is_some(),
            "SUMMARY" => self.title.replace(unescape(value)?).is_some(),
            "STATUS" if value.eq_ignore_ascii_case("CANCELLED") => {
                return Err(Failure::Cancellation);
            }
            "RRULE" | "RDATE" | "EXDATE" | "RECURRENCE-ID" | "EXRULE" => {
                return Err(Failure::Series);
            }
            "DURATION" => return Err(Failure::Duration),
            _ => false,
        };
        if previous {
            return Err(Failure::Invalid);
        }
        Ok(())
    }

    fn finish(self) -> Result<Event, Failure> {
        let start = self.start.ok_or(Failure::Invalid)?;
        if self.end.is_some_and(|end| !start.precedes(end)) {
            return Err(Failure::Invalid);
        }
        Ok(Event {
            start,
            end: self.end,
            uid: self.uid.filter(|s| !s.is_empty()).unwrap_or_else(new_uid),
            title: self.title.unwrap_or_default(),
            place: self.place.unwrap_or_default(),
        })
    }
}

#[derive(Default)]
struct Reader {
    stack: Vec<String>,
    pending: Option<Pending>,
    events: Vec<Event>,
    calendars: usize,
}

impl Reader {
    fn line(&mut self, line: &str) -> Result<(), Failure> {
        if line.is_empty() {
            return Ok(());
        }
        let mut quoted = false;
        let at = line
            .find(|c| {
                if c == '"' {
                    quoted = !quoted;
                }
                c == ':' && !quoted
            })
            .ok_or(Failure::Invalid)?;
        let mut parts = line[..at].split(';');
        let field = parts.next().unwrap_or_default().to_ascii_uppercase();
        let value = &line[at + 1..];
        match field.as_str() {
            "BEGIN" => {
                if self.stack.len() >= 6 || value.len() > 64 {
                    return Err(Failure::Limit);
                }
                let name = value.to_ascii_uppercase();
                if self.stack.is_empty() && name != "VCALENDAR" {
                    return Err(Failure::Invalid);
                }
                match name.as_str() {
                    "VCALENDAR" if !self.stack.is_empty() => return Err(Failure::Invalid),
                    "VEVENT" if self.stack.len() != 1 => return Err(Failure::Invalid),
                    "VEVENT" => self.pending = Some(Pending::default()),
                    _ => {}
                }
                self.stack.push(name);
            }
            "END" => {
                let name = self.stack.pop().ok_or(Failure::Invalid)?;
                if !name.eq_ignore_ascii_case(value) {
                    return Err(Failure::Invalid);
                }
                if name == "VEVENT" {
                    if self.events.len() >= MAX_EVENTS {
                        return Err(Failure::Limit);
                    }
                    self.events
                        .push(self.pending.take().ok_or(Failure::Invalid)?.finish()?);
                } else if name == "VCALENDAR" {
                    self.calendars += 1;
                }
            }
            _ if self.stack.is_empty() => return Err(Failure::Invalid),
            "METHOD"
                if self.stack.len() == 1
                    && !value.eq_ignore_ascii_case("PUBLISH")
                    && !value.eq_ignore_ascii_case("REQUEST") =>
            {
                return Err(Failure::Cancellation);
            }
            _ if self.stack.len() == 2 && self.pending.is_some() => {
                if let Some(pending) = &mut self.pending {
                    pending.property(&field, &parts.collect::<Vec<_>>(), value)?;
                }
            }
            _ => {}
        }
        Ok(())
    }
}

pub(super) fn parse(text: &str) -> Result<Vec<Event>, Failure> {
    if text.len() > MAX_INPUT {
        return Err(Failure::Limit);
    }
    let mut reader = Reader::default();
    let mut logical = String::new();
    for (i, line) in text.trim_start_matches('\u{feff}').lines().enumerate() {
        if i >= MAX_LINES {
            return Err(Failure::Limit);
        }
        if line.contains(['\r', '\0']) {
            return Err(Failure::Invalid);
        }
        if let Some(tail) = line.strip_prefix([' ', '\t']) {
            if logical.is_empty() {
                return Err(Failure::Invalid);
            }
            logical.push_str(tail);
        } else {
            reader.line(&logical)?;
            logical.clear();
            logical.push_str(line);
        }
        if logical.len() > MAX_LINE {
            return Err(Failure::Limit);
        }
    }
    reader.line(&logical)?;
    if !reader.stack.is_empty() || reader.calendars == 0 {
        return Err(Failure::Invalid);
    }
    if reader.events.is_empty() {
        return Err(Failure::Empty);
    }
    Ok(reader.events)
}

fn escape(text: &str) -> String {
    safe_text(text)
        .replace('\\', "\\\\")
        .replace(';', "\\;")
        .replace(',', "\\,")
}

fn content(out: &mut String, name: &str, text: &str) {
    // Fold between Unicode scalars, accounting for the continuation space.
    let mut column = 0;
    for ch in name.chars().chain([':']).chain(escape(text).chars()) {
        if column + ch.len_utf8() > 75 {
            out.push_str("\r\n ");
            column = 1;
        }
        out.push(ch);
        column += ch.len_utf8();
    }
    out.push_str("\r\n");
}

fn moment(out: &mut String, name: &str, when: When) {
    match when {
        When::Date(day) => write!(out, "{name};VALUE=DATE:{}\r\n", day.format("%Y%m%d")),
        When::Floating(time) => write!(out, "{name}:{}\r\n", time.format("%Y%m%dT%H%M%S")),
        When::Instant(time) => write!(out, "{name}:{}\r\n", time.format("%Y%m%dT%H%M%SZ")),
    }
    .expect("a String accepts formatted text");
}

pub(super) fn export(events: &[Event]) -> String {
    let mut out =
        String::from("BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//BatchRouter//MailWiz//EN\r\n");
    let stamp = Utc::now().format("%Y%m%dT%H%M%SZ").to_string();
    for event in events {
        out.push_str("BEGIN:VEVENT\r\n");
        content(&mut out, "UID", &event.uid);
        content(&mut out, "DTSTAMP", &stamp);
        moment(&mut out, "DTSTART", event.start);
        if let Some(end) = event.end {
            moment(&mut out, "DTEND", end);
        }
        content(&mut out, "SUMMARY", &event.title);
        if !event.place.is_empty() {
            content(&mut out, "LOCATION", &event.place);
        }
        out.push_str("END:VEVENT\r\n");
    }
    out.push_str("END:VCALENDAR\r\n");
    out
}
