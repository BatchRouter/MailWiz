//! Expand finite repetitions into independent, reviewable local copies.
//! Calendar arithmetic uses the original day of the month, skipping invalid dates.
use super::{Event, When, ics::Failure, lang, new_uid};
use chrono::{Datelike, Days, Months, NaiveDate};
use std::collections::HashSet;

pub(super) const MAX_SERIES: usize = 366;

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum Frequency {
    #[default]
    Once,
    Daily,
    Weekly,
    Monthly,
    Yearly,
}

impl Frequency {
    pub fn label(self, sv: bool) -> &'static str {
        match self {
            Self::Once => lang(sv, "Once", "En gång"),
            Self::Daily => lang(sv, "Daily", "Dagligen"),
            Self::Weekly => lang(sv, "Weekly", "Varje vecka"),
            Self::Monthly => lang(sv, "Monthly", "Varje månad"),
            Self::Yearly => lang(sv, "Yearly", "Varje år"),
        }
    }

    fn nth(self, day: NaiveDate, n: u32) -> Result<Option<NaiveDate>, Failure> {
        let date = match self {
            Self::Once => return Err(Failure::Series),
            Self::Daily => day.checked_add_days(Days::new(n.into())),
            Self::Weekly => day.checked_add_days(Days::new(u64::from(n) * 7)),
            Self::Monthly | Self::Yearly => {
                let months = if self == Self::Yearly {
                    n.checked_mul(12).ok_or(Failure::Series)?
                } else {
                    n
                };
                // chrono would clamp January 31 to February 28. RFC 5545 §3.3.10
                // skips that occurrence and keeps counting from January 31.
                let first = day
                    .with_day(1)
                    .ok_or(Failure::Invalid)?
                    .checked_add_months(Months::new(months))
                    .ok_or(Failure::Series)?;
                if first.year() > 9999 {
                    return Err(Failure::Series);
                }
                return Ok(first.with_day(day.day()));
            }
        };
        date.filter(|date| date.year() <= 9999)
            .map(Some)
            .ok_or(Failure::Series)
    }
}

pub(super) struct Rule {
    pub frequency: Frequency,
    pub interval: u32,
    pub count: usize,
}

pub(super) fn number(value: &str, maximum: usize) -> Result<usize, Failure> {
    if !value.bytes().all(|c| c.is_ascii_digit()) {
        return Err(Failure::Series);
    }
    value
        .parse()
        .ok()
        .filter(|n| (1..=maximum).contains(n))
        .ok_or(Failure::Series)
}

impl Rule {
    pub fn parse(value: &str, first: When) -> Result<Self, Failure> {
        let mut frequency = None;
        let mut count = None;
        let mut interval = None;
        let mut day = None;
        for pair in value.to_ascii_uppercase().split(';') {
            let (field, value) = pair.split_once('=').ok_or(Failure::Series)?;
            match field {
                "FREQ" if frequency.is_none() => {
                    frequency = Some(match value {
                        "DAILY" => Frequency::Daily,
                        "WEEKLY" => Frequency::Weekly,
                        "MONTHLY" => Frequency::Monthly,
                        "YEARLY" => Frequency::Yearly,
                        _ => return Err(Failure::Series),
                    })
                }
                "COUNT" if count.is_none() => count = Some(number(value, MAX_SERIES)?),
                "INTERVAL" if interval.is_none() => interval = Some(number(value, 365)? as u32),
                "BYDAY" if day.is_none() => {
                    day = Some(match value {
                        "MO" => chrono::Weekday::Mon,
                        "TU" => chrono::Weekday::Tue,
                        "WE" => chrono::Weekday::Wed,
                        "TH" => chrono::Weekday::Thu,
                        "FR" => chrono::Weekday::Fri,
                        "SA" => chrono::Weekday::Sat,
                        "SU" => chrono::Weekday::Sun,
                        _ => return Err(Failure::Series),
                    })
                }
                _ => return Err(Failure::Series),
            }
        }
        let frequency = frequency.ok_or(Failure::Series)?;
        if let Some(day) = day
            && (frequency != Frequency::Weekly || first.base_day().weekday() != day)
        {
            return Err(Failure::Series);
        }
        Ok(Self {
            frequency,
            count: count.ok_or(Failure::Series)?,
            interval: interval.unwrap_or(1),
        })
    }

    pub fn expand(
        &self,
        base: Event,
        exceptions: &HashSet<When>,
        budget: usize,
    ) -> Result<Vec<Event>, Failure> {
        if self.count > budget || self.count > MAX_SERIES {
            return Err(Failure::Limit);
        }
        let mut out = Vec::with_capacity(self.count);
        let mut offset = 0u32;
        let first = base.start.base_day();
        // Limit attempts even for malformed inputs. Yearly repeats on leap day can skip
        // seven years across a non-leap century.
        for index in 0..self.count {
            let mut item = base.clone();
            if index > 0 {
                let day = (0..8)
                    .find_map(|_| {
                        offset += self.interval;
                        self.frequency.nth(first, offset).transpose()
                    })
                    .ok_or(Failure::Series)??;
                let days = Days::new((day - first).num_days() as u64);
                item.start = base.start.shift(days)?;
                item.end = base.end.map(|end| end.shift(days)).transpose()?;
                item.uid = new_uid();
            }
            if !exceptions.contains(&item.start) {
                out.push(item);
            }
        }
        Ok(out)
    }
}

impl When {
    fn base_day(self) -> NaiveDate {
        match self {
            Self::Date(d) => d,
            Self::Floating(t) => t.date(),
            Self::Instant(t) => t.date_naive(),
        }
    }

    fn shift(self, days: Days) -> Result<Self, Failure> {
        let result = match self {
            Self::Date(d) => d.checked_add_days(days).map(Self::Date),
            Self::Floating(t) => t.checked_add_days(days).map(Self::Floating),
            Self::Instant(t) => t.checked_add_days(days).map(Self::Instant),
        };
        result
            .filter(|when| when.base_day().year() <= 9999)
            .ok_or(Failure::Series)
    }
}
