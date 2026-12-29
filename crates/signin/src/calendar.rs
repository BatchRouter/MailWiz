//! One explicit, read-only view of the primary calendar. A new browser grant is
//! used only for the matching provider's identity and calendar GET requests.
use super::{DEADLINE, Permission, Registration, http_client, interactive, validate_email};
use oauth2::{TokenResponse, basic::BasicTokenResponse, url::Url};
use reqwest::{StatusCode, blocking::Client, header};
use serde::{Deserialize, Deserializer, de::DeserializeOwned};
use serde_json::Value;
use std::collections::HashSet;
use std::io::Read;
use std::time::{Duration, Instant};
use zeroize::Zeroizing;

const GOOGLE: &str = "https://www.googleapis.com/auth/calendar.events.owned.readonly";
const GOOGLE_ME: &str = "https://openidconnect.googleapis.com/v1/userinfo";
const GOOGLE_EVENTS: &str = "https://www.googleapis.com/calendar/v3/calendars/primary/events";
const GOOGLE_FIELDS: &str = "nextPageToken,items(id,status,summary,location,start(date,dateTime,timeZone),end(date,dateTime,timeZone))";
const GRAPH: &str = "https://graph.microsoft.com/";
const PROFILE: &str = "https://graph.microsoft.com/User.Read";
const OUTLOOK: &str = "https://graph.microsoft.com/Calendars.ReadBasic";
const MICROSOFT_ME: &str = "https://graph.microsoft.com/v1.0/me?$select=id,mail,userPrincipalName";
const MICROSOFT_EVENTS: &str = "https://graph.microsoft.com/v1.0/me/calendarView";
const GRAPH_FIELDS: &str = "id,subject,location,start,end,isAllDay,isCancelled";

const MAX_PAGES: usize = 32;
const MAX_ROWS: usize = 2500;
const MAX_PAGE: usize = 2 * 1024 * 1024;
const MAX_TOTAL: usize = 16 * 1024 * 1024;
const MAX_CURSOR: usize = 8192;
const TIME_LIMIT: Duration = Duration::from_secs(90);
const FAILED: &str = "Could not read the calendar. Check your connection and try again.";
const LOGIN: &str = "Calendar sign-in failed. Check the desktop registration and read permissions.";
const PERMISSION: &str = "Grant read access to your calendar and account details to continue.";
const DIFFERENT: &str = "Choose the same email address in MailWiz and your browser.";
const INVALID: &str = "Incomplete calendar response. The existing calendar was kept.";
const LIMIT: &str = "This calendar exceeds the preview limit. The existing calendar was kept.";
const DATES: &str = "Choose a valid calendar range of up to 125 days in UTC.";

pub(super) fn scopes(microsoft: bool) -> &'static [&'static str] {
    if microsoft {
        &[PROFILE, OUTLOOK]
    } else {
        &["openid", "email", GOOGLE]
    }
}

// A response can omit scope when it exactly matches the request. Reject partial
// grants before querying the calendar. Providers can return normalized names.
pub(super) fn check_permissions(microsoft: bool, token: &BasicTokenResponse) -> Result<(), String> {
    let Some(granted) = token.scopes() else {
        return Ok(());
    };
    let allowed = |scope: &str| granted.iter().any(|s| s.as_str() == scope);
    let ok = if microsoft {
        [PROFILE, OUTLOOK]
            .into_iter()
            .all(|scope| allowed(scope) || allowed(scope.trim_start_matches(GRAPH)))
    } else {
        allowed(GOOGLE)
            && (allowed("email") || allowed("https://www.googleapis.com/auth/userinfo.email"))
    };
    if !ok {
        return Err(PERMISSION.into());
    }
    Ok(())
}

/// In-memory snapshot for the calendar mapper. The host namespaces the ID by
/// provider and validates event times and local capacity before replacing data.
pub struct CalendarFeed {
    pub account_id: String,
    pub address: String,
    pub events: Vec<Value>,
}

/// Background worker entry point. The time bounds are RFC 3339 UTC, in whole
/// seconds. There is no mail credential, saved token or browser retry path.
pub fn calendar(
    microsoft: bool,
    email: &str,
    client_id: &str,
    client_secret: &str,
    start_utc: &str,
    end_utc: &str,
) -> Result<CalendarFeed, String> {
    let app = Registration::new(microsoft, email, client_id, client_secret)?;
    let range = Window::new(start_utc, end_utc)?;
    let client = http_client().map_err(|_| FAILED)?;
    let grant = interactive(
        app,
        Permission::Calendar,
        |url| {
            webbrowser::open(url.as_str())
                .map_err(|_| "Open your default browser to sign in.".into())
        },
        &|request| super::exchange(&client, request),
        DEADLINE,
    )
    .map_err(|e| {
        if e == super::EXCHANGE_FAILED {
            LOGIN.to_owned()
        } else {
            e
        }
    })?;
    download(
        app.microsoft,
        app.email,
        &range,
        &mut |url, limit, remaining| get(&client, url, &grant.access, limit, remaining),
    )
}

struct Window<'a> {
    start: &'a str,
    end: &'a str,
}

impl<'a> Window<'a> {
    fn new(start: &'a str, end: &'a str) -> Result<Self, String> {
        let span = utc_seconds(end)? - utc_seconds(start)?;
        if !(1..=125 * 86400).contains(&span) {
            return Err(DATES.into());
        }
        Ok(Self { start, end })
    }

    fn first(&self, ms: bool) -> Result<Url, String> {
        let mut url = fixed(if ms { MICROSOFT_EVENTS } else { GOOGLE_EVENTS })?;
        if ms {
            url.query_pairs_mut().extend_pairs([
                ("startDateTime", self.start),
                ("endDateTime", self.end),
                ("$select", GRAPH_FIELDS),
                ("$top", "250"),
            ]);
        } else {
            url.query_pairs_mut().extend_pairs([
                ("timeMin", self.start),
                ("timeMax", self.end),
                ("singleEvents", "true"),
                ("showDeleted", "false"),
                ("timeZone", "UTC"),
                ("maxResults", "250"),
                ("fields", GOOGLE_FIELDS),
            ]);
        }
        Ok(url)
    }

    // Graph requires following its complete continuation URL. Check its original
    // spelling before URL normalization. Neither host nor path can come from mail.
    fn next_graph(&self, link: &str) -> Result<Url, String> {
        if link.len() > MAX_CURSOR
            || !link.bytes().all(|c| c.is_ascii_graphic())
            || !link
                .strip_prefix(MICROSOFT_EVENTS)
                .is_some_and(|tail| tail.starts_with('?'))
        {
            return Err(INVALID.into());
        }
        let url = fixed(link)?;
        if url.as_str() != link || url.fragment().is_some() {
            return Err(INVALID.into());
        }
        let mut start = false;
        let mut end = false;
        let mut select = false;
        let mut page_size = false;
        let mut cursor = false;
        for (k, v) in url.query_pairs() {
            let slot = match k.as_ref() {
                "startDateTime" if v == self.start => &mut start,
                "endDateTime" if v == self.end => &mut end,
                "$select" if v == GRAPH_FIELDS => &mut select,
                "$top" if v == "250" => &mut page_size,
                "$skip" if !v.is_empty() && v.bytes().all(|c| c.is_ascii_digit()) => &mut cursor,
                "$skiptoken" if marker(&v, MAX_CURSOR) => &mut cursor,
                _ => return Err(INVALID.into()),
            };
            if std::mem::replace(slot, true) {
                return Err(INVALID.into());
            }
        }
        if !(start && end && select && cursor) {
            return Err(INVALID.into());
        }
        Ok(url)
    }
}

// Calendar services round fractional seconds differently. Reject ambiguous
// bounds and dates before launching the browser. The host supplies UTC.
fn utc_seconds(timestamp: &str) -> Result<i64, String> {
    let value = timestamp
        .strip_suffix('Z')
        .or_else(|| timestamp.strip_suffix("+00:00"))
        .ok_or(DATES)?;
    if value.len() != 19 || !value.is_ascii() {
        return Err(DATES.into());
    }
    for (n, b) in value.bytes().enumerate() {
        if !match n {
            4 | 7 => b == b'-',
            10 => b == b'T',
            13 | 16 => b == b':',
            _ => b.is_ascii_digit(),
        } {
            return Err(DATES.into());
        }
    }
    let field = |s: &str| s.parse::<i64>().map_err(|_| DATES);
    let year = field(&value[..4])?;
    let month = field(&value[5..7])?;
    let day = field(&value[8..10])?;
    let h = field(&value[11..13])?;
    let m = field(&value[14..16])?;
    let s = field(&value[17..])?;
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let months = [
        31,
        28 + i64::from(leap),
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ];
    if year < 1
        || !(1..=12).contains(&month)
        || !(1..=months[month as usize - 1]).contains(&day)
        || h > 23
        || m > 59
        || s > 59
    {
        return Err(DATES.into());
    }
    let previous = year - 1;
    let days = previous * 365 + previous / 4 - previous / 100
        + previous / 400
        + months[..month as usize - 1].iter().sum::<i64>()
        + day
        - 1;
    Ok(days * 86400 + h * 3600 + m * 60 + s)
}

fn fixed(path: &str) -> Result<Url, String> {
    Url::parse(path).map_err(|_| INVALID.into())
}

fn read_request(
    client: &Client,
    url: &Url,
    access: &str,
    remaining: Duration,
) -> Result<reqwest::blocking::Request, String> {
    let mut request = client
        .get(url.clone())
        .timeout(Duration::from_secs(25).min(remaining))
        .header(header::ACCEPT, "application/json")
        .bearer_auth(access);
    if url.path() == "/v1.0/me/calendarView" {
        request = request.header("Prefer", r#"outlook.timezone="UTC", IdType="ImmutableId""#);
    }
    request.build().map_err(|_| FAILED.into())
}

fn get(
    client: &Client,
    url: &Url,
    access: &str,
    limit: usize,
    remaining: Duration,
) -> Result<Zeroizing<Vec<u8>>, String> {
    let request = read_request(client, url, access, remaining)?;
    let reply = client.execute(request).map_err(|_| FAILED)?;
    response(reply, limit)
}

fn response(reply: reqwest::blocking::Response, limit: usize) -> Result<Payload, String> {
    match reply.status() {
        StatusCode::OK => {}
        StatusCode::FORBIDDEN | StatusCode::UNAUTHORIZED => return Err(PERMISSION.into()),
        StatusCode::TOO_MANY_REQUESTS => {
            return Err("Calendar service is busy. Try again later.".into());
        }
        _ => return Err(FAILED.into()),
    }
    if !reply
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.split(';').next())
        .is_some_and(|kind| kind.trim().eq_ignore_ascii_case("application/json"))
        || reply.headers().contains_key(header::CONTENT_RANGE)
    {
        return Err(INVALID.into());
    }
    bounded(reply, limit)
}

fn bounded(body: impl Read, limit: usize) -> Result<Zeroizing<Vec<u8>>, String> {
    let mut bytes = Zeroizing::new(Vec::with_capacity(limit + 1));
    body.take(limit as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| FAILED)?;
    if bytes.len() > limit {
        return Err(LIMIT.into());
    }
    Ok(bytes)
}

fn marker(value: &str, max: usize) -> bool {
    !value.is_empty() && value.len() <= max && value.bytes().all(|c| c.is_ascii_graphic())
}

// Absent means the last page. A present null, empty string, duplicate key or
// non-string cursor invalidates the entire snapshot.
fn cursor<'de, D: Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    String::deserialize(d).map(Some)
}
fn reject<'de, D: Deserializer<'de>>(_: D) -> Result<(), D::Error> {
    Err(serde::de::Error::custom("Incomplete snapshot"))
}

#[derive(Deserialize)]
struct Identity {
    id: Option<String>,
    mail: Option<String>,
    #[serde(rename = "userPrincipalName")]
    upn: Option<String>,
    sub: Option<String>,
    email: Option<String>,
    email_verified: Option<bool>,
    #[serde(default, rename = "error", deserialize_with = "reject")]
    _error: (),
}

impl Identity {
    fn matched(self, ms: bool, email: &str) -> Result<CalendarFeed, String> {
        let (id, addresses) = if ms {
            (self.id, [self.mail, self.upn])
        } else {
            if self.email_verified != Some(true) {
                return Err(DIFFERENT.into());
            }
            (self.sub, [self.email, None])
        };
        let account_id = id.filter(|s| marker(s, 256)).ok_or(INVALID)?;
        let address = addresses
            .into_iter()
            .flatten()
            .find(|v| validate_email(v).is_ok() && v.eq_ignore_ascii_case(email))
            .ok_or(DIFFERENT)?;
        Ok(CalendarFeed {
            account_id,
            address,
            events: Vec::new(),
        })
    }
}

#[derive(Deserialize)]
struct GooglePage {
    items: Vec<Value>,
    #[serde(default, rename = "nextPageToken", deserialize_with = "cursor")]
    next: Option<String>,
    #[serde(default, rename = "error", deserialize_with = "reject")]
    _error: (),
    #[serde(default, rename = "@odata.nextLink", deserialize_with = "reject")]
    _other: (),
}

#[derive(Deserialize)]
struct MicrosoftPage {
    value: Vec<Value>,
    #[serde(default, rename = "nextPageToken", deserialize_with = "reject")]
    _other: (),
    #[serde(default, rename = "@odata.nextLink", deserialize_with = "cursor")]
    next: Option<String>,
    #[serde(default, rename = "@odata.deltaLink", deserialize_with = "reject")]
    _delta: (),
    #[serde(default, rename = "error", deserialize_with = "reject")]
    _error: (),
}

// Graph's selected location can also include coordinates and postal details.
// Keep only the display name and known time fields when handing data to the host.
fn project(mut event: Value, ms: bool) -> Result<Value, String> {
    let object = event.as_object_mut().ok_or(INVALID)?;
    object.retain(|name, _| match name.as_str() {
        "id" | "location" | "start" | "end" => true,
        "subject" | "isAllDay" | "isCancelled" => ms,
        "summary" | "status" => !ms,
        _ => false,
    });
    for key in ["start", "end"] {
        let local = object
            .get_mut(key)
            .and_then(Value::as_object_mut)
            .ok_or(INVALID)?;
        local.retain(|k, _| k == "dateTime" || k == "timeZone" || (!ms && k == "date"));
    }
    if ms {
        if let Some(place) = object.get_mut("location").and_then(Value::as_object_mut) {
            place.retain(|k, _| k == "displayName");
        }
        if object.get("isAllDay").is_none_or(|v| !v.is_boolean()) {
            return Err(INVALID.into());
        }
    }
    Ok(event)
}

fn parse<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, String> {
    serde_json::from_slice(bytes).map_err(|_| INVALID.into())
}

type Payload = Zeroizing<Vec<u8>>;
fn download(
    ms: bool,
    email: &str,
    window: &Window<'_>,
    request: &mut impl FnMut(&Url, usize, Duration) -> Result<Payload, String>,
) -> Result<CalendarFeed, String> {
    let deadline = Instant::now() + TIME_LIMIT;
    let mut budget = MAX_TOTAL;
    let mut load = |url: &Url, max: usize| {
        let remaining = deadline
            .checked_duration_since(Instant::now())
            .ok_or(FAILED)?;
        let limit = max.min(budget);
        let data = request(url, limit, remaining)?;
        if data.len() > limit {
            return Err(LIMIT.into());
        }
        budget -= data.len();
        Ok::<_, String>(data)
    };
    let identity: Identity = parse(&load(
        &fixed(if ms { MICROSOFT_ME } else { GOOGLE_ME })?,
        64 * 1024,
    )?)?;
    let mut feed = identity.matched(ms, email)?;
    let first = window.first(ms)?;
    let mut url = first.clone();
    let mut seen = HashSet::new();
    let mut ids = HashSet::new();
    let mut entries = 0;
    for _ in 0..MAX_PAGES {
        if !seen.insert(url.clone()) {
            return Err(INVALID.into());
        }
        let data = load(&url, MAX_PAGE)?;
        let (batch, more) = if ms {
            let page: MicrosoftPage = parse(&data)?;
            (page.value, page.next)
        } else {
            let page: GooglePage = parse(&data)?;
            (page.items, page.next)
        };
        entries += batch.len();
        if entries > MAX_ROWS {
            return Err(LIMIT.into());
        }
        for event in batch {
            let id = event
                .get("id")
                .and_then(Value::as_str)
                .filter(|v| marker(v, 1024))
                .ok_or(INVALID)?;
            if !ids.insert(id.to_owned()) {
                return Err(INVALID.into());
            }
            let cancelled = if ms {
                event
                    .get("isCancelled")
                    .and_then(Value::as_bool)
                    .ok_or(INVALID)?
            } else {
                match event.get("status").and_then(Value::as_str) {
                    Some("cancelled") => true,
                    Some("confirmed" | "tentative") => false,
                    _ => return Err(INVALID.into()),
                }
            };
            if !cancelled {
                feed.events.push(project(event, ms)?);
            }
        }
        let Some(next) = more else { return Ok(feed) };
        url = if ms {
            window.next_graph(&next)?
        } else {
            if !marker(&next, MAX_CURSOR) {
                return Err(INVALID.into());
            }
            let mut url = first.clone();
            url.query_pairs_mut().append_pair("pageToken", &next);
            url
        };
    }
    Err(LIMIT.into())
}

#[cfg(test)]
#[path = "calendar_tests.rs"]
mod tests;
