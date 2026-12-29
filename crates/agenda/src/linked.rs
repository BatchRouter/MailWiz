//! Inbound calendar snapshots. File imports never set an origin, even for a
//! matching UID. Replacing an origin cannot remove a local entry.
use super::*;
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Source {
    pub microsoft: bool,
    pub address: String,
    pub key: String,
    pub updated: i64,
}

pub enum Span {
    Days(NaiveDate, NaiveDate),
    Timed(DateTime<Utc>, DateTime<Utc>),
}

pub struct Entry {
    pub id: String,
    pub title: String,
    pub place: String,
    pub span: Span,
}

pub struct Snapshot {
    source: Source,
    events: Vec<Event>,
}

#[derive(Default)]
pub struct Changes {
    pub added: usize,
    pub updated: usize,
    pub removed: usize,
}

fn digest(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|c| c.is_ascii_hexdigit())
}

impl Snapshot {
    pub fn new(source: Source, entries: Vec<Entry>) -> Result<Self, &'static str> {
        if !digest(&source.key)
            || source.address.is_empty()
            || source.address.len() > 320
            || safe_text(&source.address) != source.address
            || entries.len() > MAX_EVENTS
        {
            return Err("Check the calendar identity and the 1,024 entry limit.");
        }
        let mut ids = HashSet::new();
        let mut events = Vec::new();
        for entry in entries {
            let (start, end) = match entry.span {
                Span::Days(a, b) => (When::Date(a), When::Date(b)),
                Span::Timed(a, b) => (When::Instant(a), When::Instant(b)),
            };
            let title = safe_text(&entry.title);
            let place = safe_text(&entry.place);
            let uid = format!("{}@mailwiz.local", entry.id);
            if !digest(&entry.id)
                || !ids.insert(uid.clone())
                || title.len() > MAX_TEXT
                || place.len() > MAX_TEXT
                || !start.precedes(end)
            {
                return Err(
                    "A calendar entry was invalid, repeated or too long. No changes were made.",
                );
            }
            events.push(Event {
                origin: Some(source.clone()),
                uid,
                title,
                place,
                start,
                end: Some(end),
                completed: None,
            });
        }
        events.sort_by_cached_key(|e| e.start.local());
        Ok(Self { source, events })
    }
    pub fn source(&self) -> &Source {
        &self.source
    }
    pub fn rows(&self) -> impl Iterator<Item = (NaiveDateTime, bool, &str, &str)> {
        self.events.iter().map(|e| {
            (
                e.start.local(),
                matches!(e.start, When::Date(_)),
                e.title.as_str(),
                e.place.as_str(),
            )
        })
    }
}

impl Agenda {
    pub fn sources(&self) -> Vec<Source> {
        let mut sources = BTreeMap::new();
        for s in self.events.iter().filter_map(|e| e.origin.as_ref()) {
            sources.entry(&s.key).or_insert(s);
        }
        sources.into_values().cloned().collect()
    }
    pub fn compare(&self, snapshot: &Snapshot) -> Result<Changes, &'static str> {
        if self.reviewing() {
            return Err("Finish the calendar file review first.");
        }
        let mut prior = BTreeMap::new();
        for e in &self.events {
            let Some(s) = e.origin.as_ref().filter(|s| s.key == snapshot.source.key) else {
                continue;
            };
            if s.microsoft != snapshot.source.microsoft
                || !s.address.eq_ignore_ascii_case(&snapshot.source.address)
                || prior.insert(&e.uid, e).is_some()
            {
                return Err("The linked calendar identity changed. Check the original account.");
            }
        }
        if self.events.len() - prior.len() + snapshot.events.len() > MAX_EVENTS {
            return Err("The combined calendar exceeds 1,024 entries. No changes were made.");
        }
        let mut delta = Changes::default();
        for event in &snapshot.events {
            match prior.remove(&event.uid) {
                None => delta.added += 1,
                Some(old) if old.key() != event.key() => delta.updated += 1,
                _ => {}
            }
        }
        delta.removed = prior.len();
        Ok(delta)
    }
    /// Only call after reviewing the entire replacement, including removals.
    pub fn apply_snapshot(&mut self, snapshot: Snapshot) -> Result<(), &'static str> {
        self.compare(&snapshot)?;
        self.events.retain(|e| {
            e.origin
                .as_ref()
                .is_none_or(|s| s.key != snapshot.source.key)
        });
        self.events.extend(snapshot.events);
        self.sort();
        self.state.clear_confirmation();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn feed(i: char, title: &str) -> Snapshot {
        let source = Source {
            microsoft: false,
            address: "demo@example.invalid".into(),
            key: i.to_string().repeat(64),
            updated: 1,
        };
        let d = NaiveDate::from_ymd_opt(2026, 1, 1).unwrap();
        let entry = Entry {
            id: i.to_string().repeat(64),
            title: title.into(),
            place: String::new(),
            span: Span::Days(d, d.succ_opt().unwrap()),
        };
        Snapshot::new(source, vec![entry]).unwrap()
    }
    #[test]
    fn refresh_is_atomic_scoped_and_preserves_local_copies() {
        let mut a = Agenda::default();
        // A crafted file UID must never confer ownership of a local entry.
        a.import(&format!("BEGIN:VCALENDAR\nBEGIN:VEVENT\nUID:{}@mailwiz.local\nDTSTART:20260701\nSUMMARY:Mine\nEND:VEVENT\nEND:VCALENDAR", "a".repeat(64))).unwrap();
        a.apply_snapshot(feed('a', "Old")).unwrap();
        a.apply_snapshot(feed('b', "Other")).unwrap();
        let mut a: Agenda = serde_json::from_slice(&serde_json::to_vec(&a).unwrap()).unwrap();
        let fresh = feed('a', "Changed");
        assert_eq!(a.compare(&fresh).unwrap().updated, 1);
        assert!(a.export().contains("SUMMARY:Old"));
        a.apply_snapshot(fresh).unwrap();
        assert_eq!(a.compare(&feed('a', "Changed")).unwrap().updated, 0);
        let empty = Snapshot::new(feed('a', "").source, vec![]).unwrap();
        assert_eq!(a.compare(&empty).unwrap().removed, 1);
        a.apply_snapshot(empty).unwrap();
        assert_eq!(a.len(), 2);
        assert!(a.export().contains("SUMMARY:Mine") && a.export().contains("SUMMARY:Other"));
        assert!(!a.export().contains("demo@example.invalid"));
        assert_eq!(a.sources().len(), 1);
    }
    #[test]
    fn wrong_source_and_pending_import_fail_closed() {
        let mut a = Agenda::default();
        a.apply_snapshot(feed('a', "Keep")).unwrap();
        let mut wrong = feed('a', "Changed");
        wrong.source.microsoft = true;
        assert!(a.apply_snapshot(wrong).is_err());
        a.review(
            "BEGIN:VCALENDAR\nBEGIN:VEVENT\nDTSTART:20260310\nEND:VEVENT\nEND:VCALENDAR",
            false,
        )
        .unwrap();
        assert!(a.apply_snapshot(feed('a', "Replaced")).is_err());
        assert_eq!(a.len(), 1);
        assert!(a.export().contains("SUMMARY:Keep"));
    }
}
