use super::*;
use chrono::TimeZone;

fn calendar(fields: &str) -> String {
    format!(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\n{fields}\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n"
    )
}

fn day(date: &str) -> NaiveDate {
    NaiveDate::parse_from_str(date, "%Y-%m-%d").unwrap()
}

#[test]
fn multi_day_import_and_uid_conflicts_are_safe() {
    let source = calendar(
        "UID:meeting\nDTSTART;VALUE=DATE:20280429\nDTEND;VALUE=DATE:20280502\nSUMMARY:Workshop",
    );
    let mut agenda = Agenda::default();
    assert_eq!(agenda.import(&source).unwrap(), 1);
    assert_eq!(agenda.import(&source).unwrap(), 0);
    assert_eq!(
        agenda
            .import(&source.replace("Workshop", "Replacement"))
            .unwrap(),
        0
    );
    assert_eq!(
        agenda.import(&source.replace("UID:meeting\n", "")).unwrap(),
        0
    );
    assert_eq!(agenda.state.day, day("2028-04-29"));
    assert_eq!(agenda.events[0].title, "Workshop");
    assert!(agenda.events[0].occurs(day("2028-05-01")));
    assert!(!agenda.events[0].occurs(day("2028-05-02")));
    assert_eq!(agenda.len(), 1);
}

#[test]
fn import_disarms_nested_components_and_export_cannot_restore_them() {
    let source = calendar(
        "DTSTART:20260406T143000Z\nSUMMARY:Coffee\\nBEGIN:VALARM\nLOCATION:Room\\, A\nATTACH:file:///D:/example\nURL:https://test.invalid/\nATTENDEE:mailto:fake@example.invalid\nBEGIN:VALARM\nACTION:EMAIL\nSUMMARY:ATTACK\nEND:VALARM",
    );
    let mut agenda = Agenda::default();
    agenda.import(&source).unwrap();
    let text = agenda.export();
    assert!(text.contains("SUMMARY:Coffee BEGIN:VALARM\r\n"));
    assert!(text.contains("LOCATION:Room\\, A\r\n"));
    for field in [
        "\r\nBEGIN:VALARM",
        "ATTACK",
        "mailto:",
        "ATTACH:",
        "ACTION:",
        "test.invalid",
    ] {
        assert!(!text.contains(field), "{field}");
    }
}

#[test]
fn time_zones_and_clock_changes() {
    let mut agenda = Agenda::default();
    let invite = calendar(
        "DTSTART;TZID=Europe/Stockholm:20260329T013000\nDTEND;TZID=\"Europe/Stockholm\":20260329T033000\nSUMMARY:Skifte",
    );
    agenda.import(&invite).unwrap();
    assert_eq!(
        agenda.events[0].start,
        When::Instant(Utc.with_ymd_and_hms(2026, 3, 29, 0, 30, 0).unwrap())
    );
    assert!(agenda.export().contains("DTEND:20260329T013000Z"));
    for when in ["20260329T023000", "20261025T023000", "20261210T133000Z"] {
        let value = calendar(&format!("DTSTART;TZID=Europe/Stockholm:{when}"));
        assert!(
            agenda
                .import_localized(&value, true)
                .unwrap_err()
                .contains("tidszon")
        );
    }
    assert!(
        agenda
            .import(&calendar("DTSTART;TZID=Unknown/Zone:20260101T133000"))
            .is_err()
    );
    assert_eq!(agenda.len(), 1);
}

#[test]
fn reject_invalid_batches_atomically() {
    let mut agenda = Agenda::default();
    let first = calendar("DTSTART:20281231T180000");
    for invalid in [
        "DTSTART:20260229",
        "DTSTART:20260601\nDTSTART:20260602",
        "DTSTART:20260602\nDTEND:20260602",
        "DTSTART:20260603\nDTEND:20260602",
        "DTSTART:20260603\nDTEND:20260603T120000",
        "DTSTART:20260603\nRRULE:FREQ=DAILY",
        "DTSTART:20260603\nDURATION:P1D",
        "DTSTART:20260603\nSTATUS:CANCELLED",
        "SUMMARY:No date",
        "DTSTART:20260603\nBEGIN:VALARM",
    ] {
        assert!(
            agenda
                .import(&(first.clone() + &calendar(invalid)))
                .is_err(),
            "{invalid}"
        );
        assert!(agenda.is_empty());
    }
    assert!(
        agenda
            .import(&first.replace("VERSION:2.0", "METHOD:CANCEL"))
            .is_err()
    );
    assert!(
        agenda
            .import("BEGIN:VEVENT\nDTSTART:20260603\nEND:VEVENT")
            .is_err()
    );
    assert!(agenda.import(&"x".repeat(MAX_INPUT + 1)).is_err());
    assert!(
        agenda
            .import(&calendar(&format!(
                "DTSTART:20260603\nSUMMARY:{}",
                "x".repeat(9000)
            )))
            .is_err()
    );
    assert!(
        agenda
            .import(&calendar(&format!(
                "DTSTART:20260603\nSUMMARY:{}",
                "x".repeat(MAX_TEXT + 1)
            )))
            .is_err()
    );
    assert!(agenda.import(&first.repeat(MAX_EVENTS + 1)).is_err());
    assert!(agenda.is_empty());
}

#[test]
fn calendar_round_trip_folding_and_safe_text() {
    let text = "Lång resa 🐈; Kaffe, hall\\rum ".repeat(9);
    let mut agenda = Agenda::default();
    agenda.state.draft.title = text.clone();
    agenda.state.draft.place = "Åre".into();
    agenda.state.day = day("2030-01-31");
    agenda.create(false).unwrap();
    let folded = agenda.export();
    assert!(folded.lines().all(|l| l.len() <= 75));
    assert!(folded.contains("\r\n "));
    let mut restored = Agenda::default();
    assert_eq!(restored.import(&folded).unwrap(), 1);
    assert_eq!(restored.events[0].title, text.trim());
    assert_eq!(restored.events[0].key(), agenda.events[0].key());
    assert_eq!(restored.events[0].uid, agenda.events[0].uid);
    assert!(restored.export().contains("DTSTART:20300131T090000\r\n"));
    assert_eq!(
        safe_text(" \u{202e}Demo\u{0000}Title\r\nACTION: \u{2069}"),
        "Demo Title  ACTION:"
    );
}

#[test]
fn local_validation_and_state_round_trip() {
    let mut agenda = Agenda::default();
    assert!(agenda.create(false).is_err());
    agenda.state.draft.title = "Lunch".into();
    agenda.state.draft.start = "13:00".into();
    assert!(agenda.create(false).is_err());
    agenda.state.draft.all_day = true;
    agenda.create(false).unwrap();
    agenda.state.draft.title = "unpublished".into();
    let json = serde_json::to_string(&agenda).unwrap();
    assert!(!json.contains("unpublished"));
    let mut restored: Agenda = serde_json::from_str(&json).unwrap();
    assert_eq!(restored.events[0].title, "Lunch");
    assert_eq!(restored.events.len(), 1);
    assert_eq!(restored.import(&agenda.export()).unwrap(), 0);
}

#[test]
fn month_crosses_leap_day_and_end_of_year() {
    let mut s = view::State::for_day(day("2028-01-31"));
    s.move_by(1, true);
    assert_eq!(s.day, day("2028-02-29"));
    s.day = day("2028-12-19");
    s.move_by(1, true);
    assert_eq!(s.day, day("2029-01-19"));
}

#[test]
fn headless_views_fit_at_both_widths() {
    for (width, sv) in [(280., true), (320., false), (690., true), (980., false)] {
        let mut agenda = Agenda::default();
        agenda
            .import(&calendar("DTSTART:20270901\nSUMMARY:Fika"))
            .unwrap();
        let ctx = egui::Context::default();
        wiz_ui::configure_product_local(&ctx, wiz_ui::Product::ShellWiz);
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(width, 770.),
            )),
            ..Default::default()
        };
        let output = ctx.run_ui(input, |ui| {
            agenda.show(ui, sv);
        });
        assert!(!output.shapes.is_empty());
        for shape in &output.shapes {
            if let egui::Shape::Text(t) = &shape.shape {
                assert!(
                    t.visual_bounding_rect().right() <= width + 1.,
                    "clipped text at {width}: {:?}",
                    t.visual_bounding_rect()
                );
            }
        }
    }
}

#[test]
fn utc_conversion_and_fixed_width_dates_must_round_trip() {
    let mut agenda = Agenda::default();
    for invalid in [
        "DTSTART;TZID=Etc/GMT+1:99991231T233000",
        "DTSTART;TZID=Etc/GMT-1:00010101T003000",
        "DTSTART:2026 101",
        "DTSTART:20260101T09 000",
    ] {
        assert!(agenda.import(&calendar(invalid)).is_err(), "{invalid}");
    }
    assert!(agenda.is_empty());
    let source = calendar("DTSTART;TZID=Etc/GMT+1:99991231T220000");
    assert_eq!(agenda.import(&source).unwrap(), 1);
    assert!(agenda.export().contains("DTSTART:99991231T230000Z"));
}

#[test]
fn review_requires_explicit_confirmation_and_stays_out_of_storage() {
    let source = calendar(
        "UID:offline\nDTSTART:20291231T230000\nDTEND:20300101T010000\nSUMMARY:Night shift\nLOCATION:Room 7",
    );
    let mut agenda = Agenda::default();
    let before = serde_json::to_string(&agenda).unwrap();
    assert_eq!(agenda.review(&source, false), Ok(1));
    assert!(agenda.reviewing());
    assert!(agenda.is_empty());
    assert!(!agenda.export().contains("Night shift"));
    assert_eq!(serde_json::to_string(&agenda).unwrap(), before);
    let restored: Agenda = serde_json::from_str(&before).unwrap();
    assert!(!restored.reviewing());

    let other = calendar("DTSTART:20290505\nSUMMARY:Replacement");
    assert!(agenda.review(&other, true).unwrap_err().contains("avbryt"));
    assert!(agenda.import(&other).is_err());
    agenda.confirm_review();
    agenda.confirm_review();
    assert_eq!(agenda.len(), 1);
    assert!(!agenda.reviewing());
    assert_eq!(agenda.events[0].title, "Night shift");
    assert_eq!(agenda.events[0].place, "Room 7");
    assert_eq!(agenda.state.day, day("2029-12-31"));
    assert_eq!(agenda.review(&source, true), Ok(0));
    assert!(!agenda.reviewing());
}

#[test]
fn cancelling_a_batch_preserves_events_and_the_selected_day() {
    let mut agenda = Agenda::default();
    let source = calendar("UID:original\nDTSTART:20280901\nSUMMARY:Workshop");
    agenda.import(&source).unwrap();
    let before = serde_json::to_string(&agenda).unwrap();
    let one = calendar("UID:second\nDTSTART:20280902\nSUMMARY:Lunch");
    let two = calendar("UID:third\nDTSTART:20280903\nSUMMARY:Holiday");
    let batch = source + &one + &two + &one.replace("UID:second", "UID:fourth");
    assert_eq!(agenda.review(&batch, false), Ok(2));
    assert_eq!(agenda.pending.as_ref().unwrap().duplicates, 2);
    assert_eq!(agenda.state.day, day("2028-09-01"));
    assert_eq!(agenda.len(), 1);
    agenda.cancel_review();
    agenda.cancel_review();
    agenda.confirm_review();
    assert!(!agenda.reviewing());
    assert_eq!(serde_json::to_string(&agenda).unwrap(), before);
    assert_eq!(agenda.state.day, day("2028-09-01"));
    assert_eq!(agenda.review(&batch, true), Ok(2));
    agenda.confirm_review();
    assert_eq!(agenda.len(), 3);
    assert_eq!(agenda.review(&batch, false), Ok(0));
}

#[test]
fn review_validates_entire_batch_against_existing_capacity() {
    let mut agenda = Agenda::default();
    for index in 0..MAX_EVENTS - 1 {
        agenda.events.push(Event {
            uid: format!("e-{index}"),
            title: format!("Event {index}"),
            place: String::new(),
            start: When::Date(day("2030-01-01")),
            end: None,
        });
    }
    let one = calendar("DTSTART:20300102\nSUMMARY:One");
    let two = calendar("DTSTART:20300103\nSUMMARY:Two");
    let invalid = calendar("DTSTART:20301303\nSUMMARY:Invalid");
    for batch in [
        one.clone() + &invalid,
        one.clone() + &two,
        "a".repeat(MAX_INPUT + 1),
    ] {
        assert!(agenda.review(&batch, false).is_err());
        assert!(!agenda.reviewing());
        assert_eq!(agenda.len(), MAX_EVENTS - 1);
    }
    assert_eq!(agenda.review(&(one.clone() + &one), false), Ok(1));
    agenda.confirm_review();
    assert_eq!(agenda.len(), MAX_EVENTS);
    assert!(agenda.review(&two, true).is_err());
    assert!(!agenda.reviewing());
    assert_eq!(agenda.review(&one, false), Ok(0));
    assert_eq!(agenda.len(), MAX_EVENTS);
}

#[test]
fn review_displays_local_dates_places_and_safe_plain_text() {
    for (width, sv) in [(280., true), (980., false)] {
        let local = calendar(
            "DTSTART:20291231T230000\nDTEND:20300101T010000\nSUMMARY:Night shift\nLOCATION:Room 7",
        );
        let all_day = calendar(
            "DTSTART;VALUE=DATE:20300612\nDTEND;VALUE=DATE:20300614\nSUMMARY:Room booking",
        );
        let website = calendar(
            "DTSTART:20301001T090000\nSUMMARY:https://example.invalid/path\nLOCATION:file:///untrusted/path\nBEGIN:VALARM\nACTION:EMAIL\nEND:VALARM",
        );
        let mut agenda = Agenda::default();
        assert_eq!(
            agenda.review(&(local + &all_day + &website + &website), sv),
            Ok(3)
        );
        let ctx = egui::Context::default();
        wiz_ui::configure_product_local(&ctx, wiz_ui::Product::ShellWiz);
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(width, 940.),
            )),
            ..Default::default()
        };
        let output = ctx.run_ui(input, |ui| agenda.show(ui, sv));
        let mut rendered = String::new();
        for shape in &output.shapes {
            if let egui::Shape::Text(t) = &shape.shape {
                assert!(
                    t.visual_bounding_rect().right() <= width + 1.,
                    "clipped {:?}",
                    t.visual_bounding_rect()
                );
                rendered.push_str(t.galley.text());
            }
        }
        for detail in [
            "Night shift",
            "Room 7",
            "2029-12-31 23:00",
            "2030-01-01 01:00",
            "2030-06-12",
            "2030-06-13",
            lang(sv, "All day", "Hela dagen"),
            lang(sv, "Cancel", "Avbryt"),
            lang(sv, "Add 3 events", "Lägg till 3 händelser"),
            lang(sv, "Duplicates skipped: 1", "Överhoppade dubbletter: 1"),
        ] {
            assert!(
                rendered.contains(detail),
                "{detail} missing at {width}: {rendered}"
            );
        }
        assert!(!rendered.contains("2030-06-14"));
        assert!(!rendered.contains("ACTION:EMAIL"));
        assert!(output.platform_output.commands.is_empty());
        assert!(agenda.reviewing() && agenda.is_empty());
    }
}
