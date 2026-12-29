//! Parse once per list refresh. Bare words and quoted phrases use the existing
//! lowercase index. Restrict fan-out for queries that scan every decoded body.
use super::{Item, now};

const LIMIT: usize = 512;

#[derive(Default)]
pub(crate) struct Query {
    groups: Vec<Vec<Term>>,
    instant: i64,
    valid: bool,
}
struct Term {
    field: String,
    value: String,
    exclude: bool,
}

impl Query {
    pub(crate) fn new(input: &str) -> Self {
        Self::parse(input, false).unwrap_or_default()
    }

    pub(super) fn rule(input: &str) -> Option<Self> {
        if input.trim().is_empty() {
            return None;
        }
        Self::parse(input, true)
    }

    fn parse(input: &str, strict: bool) -> Option<Self> {
        if input.len() > LIMIT {
            return None;
        }
        let mut groups = vec![vec![]];
        let mut word = String::new();
        let mut quoted = false;
        let mut phrase = false;
        let mut chars = input.chars().peekable();
        let mut count = 0;
        while let Some(c) = chars.next() {
            match c {
                '"' => {
                    quoted = !quoted;
                    phrase = true;
                }
                '\\' if quoted && chars.peek().is_some_and(|c| matches!(c, '"' | '\\')) => {
                    word.push(chars.next()?);
                }
                _ if c.is_whitespace() && !quoted => (),
                _ => word.push(c),
            }
            if quoted || chars.peek().is_some_and(|c| !c.is_whitespace()) {
                continue;
            }
            if word.is_empty() && !phrase {
                continue;
            }
            let group = groups.last_mut()?;
            if !phrase && word == "OR" {
                if group.is_empty() {
                    return None;
                }
                groups.push(Vec::new());
            } else {
                count += 1;
                if count > 32 {
                    return None;
                }
                group.push(Term::parse(&word, strict)?);
            }
            phrase = false;
            word.clear();
        }
        if quoted || (groups.len() > 1 && groups.last()?.is_empty()) {
            return None;
        }
        Some(Self {
            groups,
            instant: now(),
            valid: true,
        })
    }

    pub(crate) fn matches(&self, item: &Item) -> bool {
        self.valid
            && self.groups.iter().any(|group| {
                group
                    .iter()
                    .all(|term| term.test(item, self.instant) != term.exclude)
            })
    }
}

fn date_ok(value: &str) -> bool {
    let date = match value.len() {
        4 => format!("{value}-01-01"),
        7 => format!("{value}-01"),
        10 => value.to_owned(),
        _ => return false,
    };
    chrono::NaiveDate::parse_from_str(&date, "%Y-%m-%d")
        .is_ok_and(|d| d.format("%Y-%m-%d").to_string() == date)
}

impl Term {
    fn parse(token: &str, strict: bool) -> Option<Self> {
        let (exclude, text) = token
            .strip_prefix('-')
            .map_or((false, token), |s| (true, s));
        let text = text.to_lowercase();
        let (field, value) = match text.split_once(':') {
            Some(("before" | "after" | "on", v)) if !date_ok(v) => return None,
            Some((
                field @ ("from" | "to" | "cc" | "sender" | "account" | "subject" | "body" | "file"
                | "tag" | "before" | "after" | "on" | "id"),
                v,
            )) => (field, v),
            Some(("has", v @ ("attachment" | "invite" | "tag" | "followup"))) => ("has", v),
            Some((
                "is",
                v @ ("read" | "unread" | "starred" | "due" | "snoozed" | "sent" | "archived"
                | "trash"),
            )) => ("is", v),
            Some(_) if strict => return None,
            _ => ("", text.as_str()),
        };
        if value.trim().is_empty() {
            return None;
        }
        Some(Self {
            field: field.to_string(),
            value: value.to_string(),
            exclude,
        })
    }

    fn test(&self, m: &Item, instant: i64) -> bool {
        let d = &m.data;
        let v = self.value.as_str();
        match self.field.as_str() {
            "is" => match v {
                "read" => m.read,
                "unread" => !m.read,
                "starred" => m.starred,
                "sent" => m.sent,
                "archived" => m.archived,
                "trash" => m.trash,
                "snoozed" => m.snooze > instant,
                "due" => m.follow_up > 0 && m.follow_up <= instant,
                _ => false,
            },
            "has" => match v {
                "attachment" => !d.attachments.is_empty(),
                "invite" => !d.calendar.is_empty(),
                "tag" => !m.tag.trim().is_empty(),
                "followup" => m.follow_up > 0,
                _ => false,
            },
            "from" => d.from.to_lowercase().contains(v),
            "sender" => d.from_addr.as_ref().is_some_and(|a| a.to_lowercase() == v),
            "to" => d.to.to_lowercase().contains(v),
            "cc" => d.cc.to_lowercase().contains(v) || m.cc.to_lowercase().contains(v),
            "subject" => d.subject.to_lowercase().contains(v),
            "account" => m.account.to_lowercase() == v,
            "tag" => m.tag.to_lowercase().contains(v),
            "file" => d
                .attachments
                .iter()
                .any(|a| a.name.to_lowercase().contains(v)),
            "body" => m.index.contains(v) && d.body.to_lowercase().contains(v),
            "before" => d.date.get(..10).is_some_and(|day| day < v),
            "after" => d.date.get(..10).is_some_and(|day| day > v),
            "on" => d.date.get(..10).is_some_and(|day| day.starts_with(v)),
            "id" => d.id.eq_ignore_ascii_case(v),
            _ => m.index.contains(v),
        }
    }
}
