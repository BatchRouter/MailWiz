use super::*;
use mailwiz_signin::CalendarFeed;
use serde_json::json;

fn mapped(ms: bool, events: Vec<Value>, expected: Option<String>) -> Result<Snapshot, String> {
    let email = "test@example.invalid";
    let form = Form {
        microsoft: ms,
        email: email.into(),
        expected,
        ..Default::default()
    };
    let feed = CalendarFeed {
        account_id: "synthetic-account-id".into(),
        address: email.into(),
        events,
    };
    let Change::Calendar(s) = map_feed(form, feed)? else {
        unreachable!()
    };
    Ok(*s)
}
fn google() -> Value {
    json!({"id":"one","summary":"Print review","location":"North\nGallery","start":{"dateTime":"2028-04-04T12:15:00+02:00"},"end":{"dateTime":"2028-04-04T13:15:00+02:00"}})
}
fn outlook() -> Value {
    json!({"id":"two","subject":"Meet","isAllDay":false,"location":{"displayName":"Hall"},"start":{"dateTime":"2028-04-04T10:15:00.0000000","timeZone":"UTC"},"end":{"dateTime":"2028-04-04T11:15:00.0000000","timeZone":"UTC"}})
}
#[test]
fn providers_agree_on_time_but_are_independent() {
    let a = mapped(false, vec![google()], None).unwrap();
    let b = mapped(true, vec![outlook()], None).unwrap();
    assert_ne!(a.source().key, b.source().key);
    assert_eq!(a.rows().next().unwrap().0, b.rows().next().unwrap().0);
    assert_eq!(a.rows().next().unwrap().3, "North Gallery");
    assert!(mapped(true, vec![outlook()], Some(a.source().key.clone())).is_err());
    let mut agenda = mailwiz_agenda::Agenda::default();
    agenda.apply_snapshot(a).unwrap();
    agenda.apply_snapshot(b).unwrap();
    assert_eq!(agenda.len(), 2);
    let export = agenda.export();
    assert!(!export.contains("synthetic-account-id"));
    assert_eq!(export.matches("DTSTART:20280404T101500Z").count(), 2);
}
#[test]
fn all_day_ranges_preserve_the_exclusive_end() {
    let mut graph = outlook();
    graph["isAllDay"] = json!(true);
    assert!(mapped(true, vec![graph.clone()], None).is_err());
    graph["start"]["dateTime"] = json!("2028-04-04T00:00:00.0000000");
    graph["end"]["dateTime"] = json!("2028-04-06T00:00:00.0000000");
    let g = json!({"id":"3","start":{"date":"2028-04-04"},"end":{"date":"2028-04-06"}});
    for (ms, v) in [(true, graph), (false, g)] {
        let mut agenda = mailwiz_agenda::Agenda::default();
        agenda
            .apply_snapshot(mapped(ms, vec![v], None).unwrap())
            .unwrap();
        let data = agenda.export();
        assert!(
            data.contains("DTSTART;VALUE=DATE:20280404")
                && data.contains("DTEND;VALUE=DATE:20280406")
        );
    }
}
#[test]
fn incomplete_duplicate_and_unrecognized_dates_abort_the_batch() {
    let mut wrong = outlook();
    wrong["start"]["timeZone"] = json!("Central Standard Time");
    assert!(mapped(true, vec![outlook(), wrong], None).is_err());
    assert!(mapped(false, vec![google(), google()], None).is_err());
    for object in [
        json!({"id":"x"}),
        json!({"id":"x","start":{"date":"2028-02-30"},"end":{"date":"2028-03-01"}}),
    ] {
        assert!(mapped(false, vec![google(), object], None).is_err());
    }
}
#[test]
fn remote_result_needs_a_current_review_and_never_mutates_on_dismiss() {
    let ctx = egui::Context::default();
    let mut desk = Desk::new(&ctx, true, View::Calendar);
    let original = desk.p.agenda.export();
    desk.review_calendar(mapped(true, vec![outlook()], None).unwrap());
    assert!(desk.calendar_dialog.is_some());
    assert!(desk.dirty.is_none());
    desk.go(View::Inbox);
    assert!(desk.calendar_dialog.is_none());
    desk.review_calendar(mapped(true, vec![outlook()], None).unwrap());
    assert!(desk.calendar_dialog.is_none());
    assert_eq!(desk.p.agenda.export(), original);
    assert!(desk.job.is_none() && desk.dirty.is_none());
}
