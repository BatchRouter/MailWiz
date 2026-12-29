//! Synthetic browser and HTTP fixtures only. No account data or provider calls.
use super::*;
use oauth2::http::Response;
use serde_json::json;
use std::collections::BTreeMap;

const EMAIL: &str = "alex@example.invalid";
const START: &str = "2026-01-01T00:00:00Z";
const END: &str = "2026-04-30T00:00:00Z";

fn range() -> Window<'static> {
    Window::new(START, END).unwrap()
}

fn me(ms: bool) -> Value {
    if ms {
        json!({"id":"m-subject","mail":null,"userPrincipalName":"Alex@example.invalid"})
    } else {
        json!({"sub":"g-subject","email":"Alex@example.invalid","email_verified":true})
    }
}

fn event(ms: bool, id: &str) -> Value {
    if ms {
        json!({"id":id,"subject":"Sample","isAllDay":false,"isCancelled":false,
          "location":{"displayName":"Office","address":{"street":"private street"}},
          "start":{"dateTime":"2026-02-02T03:00:00.0000000","timeZone":"UTC"},
          "end":{"dateTime":"2026-02-02T04:00:00.0000000","timeZone":"UTC"},
          "body":{"content":"private body"}})
    } else {
        json!({"id":id,"status":"confirmed","summary":"Sample","location":"Office",
          "start":{"date":"2026-01-10"},"end":{"date":"2026-01-12"},"attendees":["private"]})
    }
}

fn body(value: Value) -> Payload {
    Zeroizing::new(serde_json::to_vec(&value).unwrap())
}

fn fake(ms: bool, pages: Vec<Value>) -> Result<CalendarFeed, String> {
    let mut replies = pages.into_iter();
    download(ms, EMAIL, &range(), &mut |_, _, _| {
        Ok(body(replies.next().expect("unexpected GET")))
    })
}

fn expect_failure(result: Result<CalendarFeed, String>) -> String {
    match result {
        Err(reason) => reason,
        Ok(_) => panic!("unexpected snapshot"),
    }
}

#[test]
fn utc_range_is_validated_before_browser_launch() {
    assert_eq!(
        utc_seconds("2028-03-01T00:00:00+00:00").unwrap()
            - utc_seconds("2028-02-28T23:59:59Z").unwrap(),
        86401
    );
    for bad in [
        "",
        "2025-02-29T00:00:00Z",
        "2100-02-29T01:00:00Z",
        "2024-00-05T00:00:00Z",
        "2024-13-01T01:00:00Z",
        "2024-10-10T24:00:00Z",
        "2024-10-10T02:61:00Z",
        "2024-10-10T02:00:60Z",
        "2024-10-01T02:00:00",
        "2024-01-01T00:00:00-03:00",
        "2024-03-12T00:00:00.7Z",
        "2024-03-12T00:00:00Z#fragment",
        "2024-03-12T00:00:00Z&x=3",
        "2026-👍-01T00:00:00Z",
    ] {
        assert!(utc_seconds(bad).is_err());
    }
    assert!(Window::new(START, START).is_err());
    assert!(Window::new(END, START).is_err());
    assert!(Window::new(START, "2030-01-01T00:00:00Z").is_err());
}

#[test]
fn partial_consent_rejected_before_profile_or_mail_fetch() {
    let parse_token = |scope: String| -> BasicTokenResponse {
        serde_json::from_value(json!({"access_token":"sample","token_type":"Bearer","scope":scope}))
            .unwrap()
    };
    assert!(check_permissions(false, &parse_token(format!("openid email {GOOGLE}"))).is_ok());
    assert!(
        check_permissions(
            false,
            &parse_token(format!(
                "https://www.googleapis.com/auth/userinfo.email {GOOGLE}"
            ))
        )
        .is_ok()
    );
    assert!(check_permissions(true, &parse_token(format!("{PROFILE} {OUTLOOK}"))).is_ok());
    assert!(check_permissions(true, &parse_token("User.Read Calendars.ReadBasic".into())).is_ok());
    for name in [GOOGLE, "openid email", PROFILE, OUTLOOK, "no-permission"] {
        for ms in [false, true] {
            assert_eq!(
                check_permissions(ms, &parse_token(name.to_string())).unwrap_err(),
                PERMISSION
            );
        }
    }
}

#[test]
fn google_primary_expansion_keeps_opaque_cursor_on_fixed_url_and_discards_extras() {
    let mut n = 0;
    let feed = download(false, EMAIL, &range(), &mut |url, _, _| {
        n += 1;
        if n == 1 {
            assert_eq!(url.as_str(), GOOGLE_ME);
            return Ok(body(me(false)));
        }
        let query: BTreeMap<_, _> = url.query_pairs().into_owned().collect();
        assert_eq!(url.as_str().split_once('?').unwrap().0, GOOGLE_EVENTS);
        assert_eq!(query["fields"], GOOGLE_FIELDS);
        assert_eq!(query["timeMin"], START);
        assert_eq!(query["timeMax"], END);
        assert_eq!(query["singleEvents"], "true");
        assert_eq!(query["showDeleted"], "false");
        assert_eq!(query["timeZone"], "UTC");
        assert_eq!(query["maxResults"], "250");
        let opaque = "B+=&fields=private#extra";
        if n == 2 {
            assert_eq!(query.len(), 7);
            return Ok(body(
                json!({"items":[event(false,"sample")],"nextPageToken":opaque}),
            ));
        }
        assert_eq!(query.len(), 8);
        assert_eq!(query["pageToken"], opaque);
        Ok(body(
            json!({"items":[{"id":"discard","status":"cancelled"},event(false,"sample2")]}),
        ))
    })
    .unwrap();
    assert_eq!(n, 3);
    assert_eq!(feed.account_id, "g-subject");
    assert_eq!(feed.address, "Alex@example.invalid");
    assert_eq!(feed.events.len(), 2);
    assert_eq!(feed.events[0]["summary"], "Sample");
    assert!(feed.events[0].get("attendees").is_none());
    assert_eq!(feed.events[1]["id"], "sample2");
}

fn graph_link() -> String {
    let mut url = range().first(true).unwrap();
    url.query_pairs_mut().append_pair("$skiptoken", "sample+/=");
    url.into()
}

#[test]
fn graph_mail_and_principal_names_are_checked_and_each_page_uses_immutable_utc_ids() {
    let client = super::http_client().unwrap();
    let mut step = 0;
    let feed = download(true,EMAIL,&range(),&mut |url,_,timeout|{
        let req=read_request(&client,url,"synthetic",timeout)?;
        assert_eq!(req.method(),"GET");
        assert_eq!(req.url().scheme(),"https");
        assert_eq!(req.url().host_str(),Some("graph.microsoft.com"));
        assert_eq!(req.headers()[header::AUTHORIZATION],"Bearer synthetic");
        assert!(req.body().is_none() && !url.as_str().contains("synthetic"));
        assert!(req.timeout().is_some_and(|d|*d<=Duration::from_secs(25)));
        step+=1;
        if step==1 {
            assert_eq!(url.as_str(),MICROSOFT_ME);
            assert!(!req.headers().contains_key("Prefer"));
            return Ok(body(json!({"id":"fixed-id","mail":EMAIL,"userPrincipalName":"staff@example.invalid"})));
        }
        assert_eq!(req.headers()["Prefer"],r#"outlook.timezone="UTC", IdType="ImmutableId""#);
        let q:BTreeMap<_,_>=url.query_pairs().into_owned().collect();
        assert_eq!(q["startDateTime"],START);
        assert_eq!(q["endDateTime"],END);
        assert_eq!(q["$select"],GRAPH_FIELDS);
        assert_eq!(q["$top"],"250");
        if step==2 {
            return Ok(body(json!({"value":[{"id":"removed","isCancelled":true}],"@odata.nextLink":graph_link()})));
        }
        assert_eq!(url.as_str(),graph_link());
        Ok(body(json!({"value":[event(true,"graph-1")]})))
    }).unwrap();
    assert_eq!(step, 3);
    assert_eq!(feed.account_id, "fixed-id");
    assert_eq!(feed.address, EMAIL);
    assert_eq!(feed.events.len(), 1);
    assert_eq!(feed.events[0]["location"], json!({"displayName":"Office"}));
    assert!(feed.events[0].get("body").is_none());
    let by_name = fake(true, vec![me(true), json!({"value":[]})]).unwrap();
    assert_eq!(by_name.account_id, "m-subject");
    assert_eq!(by_name.address, "Alex@example.invalid");
}

#[test]
fn wrong_identity_or_unverified_email_stops_before_events() {
    for profile in [
        json!({"sub":"id","email":EMAIL,"email_verified":false}),
        json!({"sub":"id","email":EMAIL}),
        json!({"email":EMAIL,"email_verified":true}),
        json!({"sub":"id","email":"personal@example.invalid","email_verified":true}),
        json!({"sub":"bad\nidentity","email":EMAIL,"email_verified":true}),
    ] {
        assert!(fake(false, vec![profile]).is_err());
    }
    for profile in [
        json!({"id":"id","mail":null,"userPrincipalName":"unrelated@example.invalid"}),
        json!({"id":"id","mail":"alex@example.invalid.other"}),
        json!({"mail":EMAIL}),
        json!({"id":"id","userPrincipalName":format!(" {EMAIL}")}),
    ] {
        assert!(fake(true, vec![profile]).is_err());
    }
}

#[test]
fn graph_continuations_cannot_change_origin_path_fields_or_range() {
    let good = graph_link();
    assert!(range().next_graph(&good).is_ok());
    for bad in [
        good.replace("https:", "http:"),
        good.replace("graph.microsoft.com", "graph.microsoft.com.evil.invalid"),
        good.replace("graph.microsoft.com", "graph.microsoft.com@evil.invalid"),
        good.replace("graph.microsoft.com", "other@graph.microsoft.com"),
        good.replace("graph.microsoft.com", "graph.microsoft.com:444"),
        good.replace("/me/calendarView", "/me/mailFolders"),
        good.replace("/me/calendarView", "/me/../me/calendarView"),
        good.replace("/me/calendarView", "/me/%2e%2e/me/calendarView"),
        good.replace("2026-01-01", "2026-02-01"),
        good.replace("subject", "body"),
        good.replace("skiptoken", "unsupported"),
        format!("{good}#another"),
        format!("{good}&$skip=2"),
        format!("{good}&$expand=attachments"),
        format!("{good}&access_token=sensitive"),
        format!("{good}&$skiptoken=another"),
        format!("{good}&a={}", "a".repeat(MAX_CURSOR)),
    ] {
        let result = fake(
            true,
            vec![me(true), json!({"value":[],"@odata.nextLink":bad})],
        );
        assert_eq!(expect_failure(result), INVALID);
    }
}

#[test]
fn missing_or_partial_pages_never_replace_a_complete_snapshot() {
    for ms in [false, true] {
        let key = if ms { "value" } else { "items" };
        let next = if ms {
            "@odata.nextLink"
        } else {
            "nextPageToken"
        };
        let page = json!({key:[event(ms,"first")],next:if ms {graph_link()}else{"more".into()}});
        for malformed in [
            json!({}),
            json!({key:null}),
            json!({key:[],next:null}),
            json!({key:[],next:""}),
            json!({key:[],next:42}),
            json!({key:[event(ms,"first")]}),
            json!({key:[{"id":"missing-times","status":"confirmed","isCancelled":false}]}),
            json!({key:[], "error":{"message":"private response"}}),
            json!({key:[],next:if ms {graph_link()}else{"more".into()}}),
        ] {
            assert_eq!(
                expect_failure(fake(ms, vec![me(ms), page.clone(), malformed])),
                INVALID
            );
        }
        let mut calls = 0;
        let result = download(ms, EMAIL, &range(), &mut |_, _, _| {
            calls += 1;
            match calls {
                1 => Ok(body(me(ms))),
                2 => Ok(body(page.clone())),
                _ => Err(FAILED.into()),
            }
        });
        assert_eq!(expect_failure(result), FAILED);
        assert_eq!(calls, 3);
    }
    assert!(
        parse::<GooglePage>(br#"{"items":[],"nextPageToken":"a","nextPageToken":"b"}"#).is_err()
    );
}

#[test]
fn row_size_page_and_total_limits_fail_closed() {
    let events = vec![json!({"id":"synthetic","status":"cancelled"}); MAX_ROWS + 1];
    assert_eq!(
        expect_failure(fake(false, vec![me(false), json!({"items":events})])),
        LIMIT
    );
    let mut calls = 0;
    let result = download(false, EMAIL, &range(), &mut |_, _, _| {
        calls += 1;
        if calls == 1 {
            return Ok(body(me(false)));
        }
        Ok(body(json!({"items":[],"nextPageToken":calls.to_string()})))
    });
    assert_eq!(calls, MAX_PAGES + 1);
    assert_eq!(expect_failure(result), LIMIT);
    let mut calls = 0;
    let result = download(false, EMAIL, &range(), &mut |_, limit, _| {
        calls += 1;
        if calls == 1 {
            return Ok(body(me(false)));
        }
        let mut page = body(json!({"items":[],"nextPageToken":calls.to_string()}));
        page.resize(MAX_PAGE, b' ');
        assert!(limit <= MAX_PAGE);
        Ok(page)
    });
    assert_eq!(calls, MAX_TOTAL / MAX_PAGE + 1);
    assert_eq!(expect_failure(result), LIMIT);
    assert!(bounded(&[0_u8; 65][..], 64).is_err());
    assert_eq!(bounded(&[0_u8; 64][..], 64).unwrap().len(), 64);
}

#[test]
fn refuse_redirects_partial_content_and_provider_error_bodies() {
    for status in [201, 206, 301, 302, 307, 308, 401, 403, 429, 500] {
        let reply = Response::builder()
            .status(status)
            .header("Content-Type", "application/json")
            .header(header::LOCATION, "https://outside.invalid/sensitive")
            .body("private response")
            .unwrap();
        let error = response(reply.into(), 64).unwrap_err();
        assert!(!error.contains("private") && !error.contains("outside"));
    }
    for mime in ["text/plain", "application/xml", "text/html"] {
        let reply = Response::builder()
            .header("Content-Type", mime)
            .body("{}")
            .unwrap();
        assert_eq!(response(reply.into(), 64).unwrap_err(), INVALID);
    }
    let partial = Response::builder()
        .header("Content-Type", "application/json")
        .header(header::CONTENT_RANGE, "bytes 0-1/404")
        .body("{}")
        .unwrap();
    assert!(response(partial.into(), 64).is_err());
    let reply = Response::builder()
        .header("Content-Type", "application/json; charset=utf-8")
        .body("{}")
        .unwrap();
    assert!(response(reply.into(), 64).is_ok());
}
