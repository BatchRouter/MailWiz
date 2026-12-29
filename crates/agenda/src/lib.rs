//! Offline events and a deliberately passive iCalendar reader.
mod ics;
pub mod linked;
mod series;
mod view;

use chrono::{DateTime, Local, NaiveDate, NaiveDateTime, NaiveTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use uuid::Uuid;

const MAX_EVENTS: usize = 1_024;
const MAX_INPUT: usize = 4 * 1024 * 1024;
const MAX_TEXT: usize = 512;

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Agenda {
    events: Vec<Event>,
    #[serde(skip)]
    state: view::State,
    // A proposed import is private to the current view, even when the profile
    // is saved for an unrelated reason such as an inbox refresh.
    #[serde(skip)]
    pending: Option<Review>,
}

struct Review {
    events: Vec<Event>,
    duplicates: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Event {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    origin: Option<linked::Source>,
    uid: String,
    title: String,
    place: String,
    start: When,
    end: Option<When>,
    /// A task is anchored to its due date. Legacy events have no completion state.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    completed: Option<bool>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
enum When {
    Date(NaiveDate),
    Floating(NaiveDateTime),
    Instant(DateTime<Utc>),
}

impl When {
    fn local(self) -> NaiveDateTime {
        match self {
            Self::Date(d) => d.and_time(NaiveTime::MIN),
            Self::Floating(t) => t,
            Self::Instant(t) => t.with_timezone(&Local).naive_local(),
        }
    }

    fn precedes(self, end: Self) -> bool {
        match (self, end) {
            (Self::Date(a), Self::Date(b)) => a < b,
            (Self::Floating(a), Self::Floating(b)) => a < b,
            (Self::Instant(a), Self::Instant(b)) => a < b,
            _ => false,
        }
    }
}

fn safe_text(input: &str) -> String {
    input.chars().filter(|c| !matches!(c, '\u{061c}' | '\u{200e}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
        .map(|c| if c.is_control() || c.is_whitespace() { ' ' } else { c })
        .collect::<String>().trim().to_owned()
}

fn new_uid() -> String {
    format!("{}@mailwiz.local", Uuid::new_v4())
}

fn lang<'a>(sv: bool, english: &'a str, swedish: &'a str) -> &'a str {
    if sv { swedish } else { english }
}

impl Event {
    fn first_day(&self) -> NaiveDate {
        self.start.local().date()
    }

    fn last_day(&self) -> NaiveDate {
        // RFC 5545 §3.6.1. DTEND is exclusive, including on all-day events.
        let Some(end) = self.end else {
            return self.first_day();
        };
        let local = end.local();
        if local.time() == NaiveTime::MIN {
            local.date().pred_opt().unwrap_or(local.date())
        } else {
            local.date()
        }
    }

    fn occurs(&self, date: NaiveDate) -> bool {
        self.first_day() <= date && date <= self.last_day()
    }

    fn key(&self) -> (When, Option<When>, &str, &str, bool) {
        (
            self.start,
            self.end,
            &self.title,
            &self.place,
            self.completed.is_some(),
        )
    }
}

impl Agenda {
    /// Number of saved events, including imported events.
    pub fn len(&self) -> usize {
        self.events.len()
    }

    pub fn is_empty(&self) -> bool {
        self.events.is_empty()
    }

    /// Import a bounded calendar in one transaction. Duplicate UIDs never replace local data.
    pub fn import(&mut self, ics: &str) -> Result<usize, String> {
        self.import_localized(ics, false)
    }

    pub fn import_localized(&mut self, ics: &str, sv: bool) -> Result<usize, String> {
        let count = self.review(ics, sv)?;
        self.confirm_review();
        Ok(count)
    }

    /// Stage new events in memory. An outstanding review must be resolved first.
    /// No pending event is included in len(), exports, or the saved profile.
    pub fn review(&mut self, ics: &str, sv: bool) -> Result<usize, String> {
        if self.reviewing() {
            return Err(lang(
                sv,
                "Finish or cancel the current calendar import first.",
                "Slutför eller avbryt den pågående kalenderimporten först.",
            )
            .into());
        }
        let events = ics::parse(ics).map_err(|why| why.message(sv).to_owned())?;
        let mut ids = HashSet::new();
        let mut keys = HashSet::new();
        let mut added = Vec::new();
        for event in &self.events {
            ids.insert(&event.uid);
            keys.insert(event.key());
        }
        for event in &events {
            if !ids.contains(&event.uid) && keys.insert(event.key()) {
                ids.insert(&event.uid);
                added.push(event.clone());
            }
        }
        let count = added.len();
        if self.events.len() + count > MAX_EVENTS {
            return Err(ics::Failure::Limit.message(sv).into());
        }
        if count > 0 {
            self.pending = Some(Review {
                events: added,
                duplicates: events.len() - count,
            });
        }
        Ok(count)
    }

    pub fn reviewing(&self) -> bool {
        self.pending.is_some()
    }

    pub fn cancel_review(&mut self) {
        self.pending = None;
    }

    fn confirm_review(&mut self) {
        if let Some(review) = self.pending.take() {
            self.state.after_import(review.events[0].first_day());
            self.events.extend(review.events);
            self.sort();
        }
    }

    /// Export inert calendar fields. The caller owns file selection and persistence.
    pub fn export(&self) -> String {
        ics::export(&self.events)
    }

    fn sort(&mut self) {
        self.events.sort_by_cached_key(|event| {
            let time = event.start.local();
            (
                time.date(),
                !matches!(event.start, When::Date(_)),
                time.time(),
            )
        });
    }

    fn create(&mut self, sv: bool) -> Result<(), &'static str> {
        if self.events.len() >= MAX_EVENTS {
            return Err(ics::Failure::Limit.message(sv));
        }
        let draft = &self.state.draft;
        let title = safe_text(&draft.title);
        let place = safe_text(&draft.place);
        if title.is_empty() || title.len() > MAX_TEXT || place.len() > MAX_TEXT {
            return Err(lang(
                sv,
                "Enter a title. Each field can use up to 512 bytes.",
                "Ange en rubrik. Varje fält får vara högst 512 byte.",
            ));
        }
        let day = self.state.day;
        let (start, end) = if draft.all_day || draft.task {
            (When::Date(day), None)
        } else {
            let parse_time = |time: &str| {
                NaiveTime::parse_from_str(time.trim(), "%H:%M")
                    .map(|time| When::Floating(day.and_time(time)))
                    .map_err(|_| {
                        lang(
                            sv,
                            "Enter a 24-hour time, e.g. 09:30.",
                            "Ange en tid i 24-timmarsformat, t.ex. 09:30.",
                        )
                    })
            };
            let start = parse_time(&draft.start)?;
            let end = parse_time(&draft.end)?;
            if !start.precedes(end) {
                return Err(lang(
                    sv,
                    "Choose an end time after the start.",
                    "Välj en sluttid efter starttiden.",
                ));
            }
            (start, Some(end))
        };
        let event = Event {
            origin: None,
            uid: new_uid(),
            title,
            place,
            start,
            end,
            completed: draft.task.then_some(false),
        };
        let count = if draft.frequency == series::Frequency::Once {
            1
        } else {
            series::number(draft.count.trim(), series::MAX_SERIES).map_err(|_| {
                lang(
                    sv,
                    "Use 1–366 occurrences, including the first day.",
                    "Välj 1–366 tillfällen inklusive första dagen.",
                )
            })?
        };
        let rule = series::Rule {
            frequency: draft.frequency,
            count,
            interval: 1,
        };
        let additions = rule
            .expand(event, &HashSet::new(), MAX_EVENTS - self.len())
            .map_err(|err| err.message(sv))?;
        let keys: HashSet<_> = self.events.iter().map(Event::key).collect();
        if additions.iter().any(|e| keys.contains(&e.key())) {
            return Err(lang(
                sv,
                "This calendar already contains one of these entries.",
                "Kalendern innehåller redan en av dessa poster.",
            ));
        }
        self.events.extend(additions);
        self.sort();
        self.state = view::State::for_day(day);
        self.state.open_day(day);
        Ok(())
    }
}

#[cfg(test)]
mod tests;
