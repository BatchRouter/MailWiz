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
            if let egui::Shape::Text(t) = &shape.shape
                && !t.galley.text().is_empty()
            {
                assert!(
                    t.visual_bounding_rect().right() <= width + 1.,
                    "clipped text at {width}: {} {:?}",
                    t.galley.text(),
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
            origin: None,
            uid: format!("e-{index}"),
            completed: None,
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
        let output = ctx.run_ui(input, |ui| {
            agenda.show(ui, sv);
        });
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

fn task(fields: &str) -> String {
    calendar(fields).replace("VEVENT", "VTODO")
}

#[test]
fn monthly_series_stays_on_the_original_day_and_exports_independent_copies() {
    let source = calendar(
        "UID:repeat\nDTSTART;VALUE=DATE:20280131\nDTEND;VALUE=DATE:20280202\nRRULE:FREQ=MONTHLY;COUNT=4\nEXDATE;VALUE=DATE:20280531\nSUMMARY:Close",
    );
    let mut agenda = Agenda::default();
    assert_eq!(agenda.review(&source, false), Ok(3));
    assert!(agenda.is_empty());
    assert!(!agenda.export().contains("Close"));
    agenda.cancel_review();
    assert_eq!(agenda.import(&source), Ok(3));
    for (event, expected) in agenda
        .events
        .iter()
        .zip(["2028-01-31", "2028-03-31", "2028-07-31"])
    {
        let start = day(expected);
        assert_eq!(event.first_day(), start);
        assert_eq!(event.last_day(), start.succ_opt().unwrap());
    }
    assert_eq!(agenda.import(&source), Ok(0));
    let export = agenda.export();
    assert_eq!(export.matches("BEGIN:VEVENT").count(), 3);
    assert!(!export.contains("RRULE") && !export.contains("EXDATE"));
    let mut copy = Agenda::default();
    assert_eq!(copy.import(&export), Ok(3));
    assert_eq!(
        copy.events
            .iter()
            .map(|e| &e.uid)
            .collect::<HashSet<_>>()
            .len(),
        3
    );
}

#[test]
fn weekly_count_includes_first_day_and_preserves_utc_duration() {
    let source = calendar(
        "DTSTART:20291231T230000Z\nDTEND:20300101T010000Z\nRRULE:FREQ=WEEKLY;INTERVAL=2;BYDAY=MO;COUNT=3\nEXDATE:20291231T230000Z,20300128T230000Z",
    );
    let mut agenda = Agenda::default();
    assert_eq!(agenda.import(&source), Ok(1));
    let export = agenda.export();
    assert!(export.contains("DTSTART:20300114T230000Z"));
    assert!(export.contains("DTEND:20300115T010000Z"));
}

#[test]
fn finite_rules_and_year_overflow_are_transactional() {
    let first = calendar("DTSTART:20280101\nSUMMARY:Safe");
    let mut agenda = Agenda::default();
    for invalid in [
        "DTSTART:99991231\nRRULE:FREQ=DAILY;COUNT=2",
        "DTSTART:99991230\nDTEND:99991231\nRRULE:FREQ=DAILY;COUNT=2",
        "DTSTART:20280101\nRRULE:FREQ=MONTHLY;COUNT=367",
        "DTSTART:20280101\nRRULE:FREQ=YEARLY;COUNT=0",
        "DTSTART:20280101\nRRULE:FREQ=WEEKLY;BYDAY=MO;COUNT=5",
        "DTSTART:20280101\nRRULE:FREQ=DAILY;COUNT=1;COUNT=2",
        "DTSTART:20280101\nRRULE:FREQ=DAILY;COUNT=1;INTERVAL=0",
        "DTSTART:20280101\nRRULE:FREQ=DAILY;COUNT=1;BYDAY=MO",
        "DTSTART:20280101\nRRULE:FREQ=DAILY;COUNT=1\nEXDATE:20280101T000000",
        "DTSTART:20280101\nRRULE:FREQ=DAILY;COUNT=1\nRECURRENCE-ID:20280101",
        "DTSTART;TZID=Europe/Stockholm:20280403T100000\nRRULE:FREQ=WEEKLY;COUNT=4",
    ] {
        assert!(
            agenda
                .review(&(first.clone() + &calendar(invalid)), false)
                .is_err(),
            "{invalid}"
        );
        assert!(!agenda.reviewing() && agenda.is_empty());
    }
    let many = calendar("DTSTART:20280101\nRRULE:FREQ=WEEKLY;COUNT=366");
    assert!(agenda.import(&many.repeat(3)).is_err());
    assert!(agenda.is_empty());
}

#[test]
fn local_task_series_is_atomic_and_uses_independent_completion_states() {
    let mut agenda = Agenda::default();
    agenda.state.day = day("2096-02-29");
    let draft = &mut agenda.state.draft;
    draft.task = true;
    draft.title = "Submit statement".into();
    draft.frequency = series::Frequency::Yearly;
    draft.count = "0".into();
    assert!(agenda.create(false).is_err());
    assert!(agenda.is_empty());
    agenda.state.draft.count = "3".into();
    agenda.create(false).unwrap();
    assert_eq!(agenda.len(), 3);
    assert_eq!(agenda.events[1].first_day(), day("2104-02-29"));
    assert_eq!(agenda.events[2].first_day(), day("2108-02-29"));
    agenda.events[0].completed = Some(true);
    let restored: Agenda = serde_json::from_slice(&serde_json::to_vec(&agenda).unwrap()).unwrap();
    assert_eq!(restored.events[0].completed, Some(true));
    assert_eq!(restored.events[1].completed, Some(false));
    let text = restored.export();
    assert!(text.contains("DUE;VALUE=DATE:20960229\r\nSTATUS:COMPLETED"));
    assert_eq!(text.matches("BEGIN:VTODO").count(), 3);
    let mut other = Agenda::default();
    assert_eq!(other.import(&text), Ok(3));
    assert_eq!(other.events[0].completed, Some(true));
    assert_eq!(other.events[2].completed, Some(false));
    agenda.state.draft.title = "Submit statement".into();
    agenda.state.draft.task = true;
    agenda.state.draft.frequency = series::Frequency::Daily;
    agenda.state.draft.count = "2".into();
    assert!(agenda.create(false).is_err());
    assert_eq!(agenda.len(), 3);
}

#[test]
fn legacy_events_survive_mixed_task_import_and_completion_conflicts() {
    let legacy = r#"{"events":[{"uid":"old","title":"Keep","place":"","start":{"Date":"2028-01-01"},"end":null}]}"#;
    let mut agenda: Agenda = serde_json::from_str(legacy).unwrap();
    assert_eq!(agenda.events[0].completed, None);
    let source = task(
        "UID:task\nDUE;VALUE=DATE:20280101\nSUMMARY:Keep\nSTATUS:NEEDS-ACTION\nORGANIZER:mailto:attacker@example.invalid\nBEGIN:VALARM\nACTION:EMAIL\nEND:VALARM",
    );
    assert_eq!(agenda.review(&source, false), Ok(1));
    assert_eq!(serde_json::to_string(&agenda).unwrap(), legacy);
    agenda.confirm_review();
    assert_eq!(
        agenda.import(&source.replace("NEEDS-ACTION", "COMPLETED")),
        Ok(0)
    );
    assert_eq!(agenda.events[1].completed, Some(false));
    let text = agenda.export();
    assert!(!text.contains("attacker") && !text.contains("VALARM"));
    assert_eq!(text.matches("BEGIN:VEVENT").count(), 1);
    assert_eq!(text.matches("BEGIN:VTODO").count(), 1);
}

#[test]
fn tasks_require_a_valid_deadline_and_cannot_trigger_actions() {
    let mut agenda = Agenda::default();
    for fields in [
        "DTSTART:20260603",
        "DUE:20260603\nDUE:20260604",
        "DUE:20260603\nDTEND:20260604",
        "DUE:20260603\nDTSTART:20260604",
        "DUE:20260603\nSTATUS:CANCELLED",
        "DUE:20260603\nRRULE:FREQ=DAILY;COUNT=2",
        "DUE:20260603\nSTATUS:COMPLETED\nSTATUS:NEEDS-ACTION",
    ] {
        assert!(agenda.review(&task(fields), false).is_err(), "{fields}");
        assert!(!agenda.reviewing() && agenda.is_empty());
    }
    let source = task("DUE:20260603T120000Z\nSUMMARY:Plan\nSTATUS:IN-PROCESS");
    assert_eq!(agenda.import(&source), Ok(1));
    assert!(
        agenda
            .export()
            .contains("DUE:20260603T120000Z\r\nSTATUS:NEEDS-ACTION")
    );
}

#[test]
fn task_views_fit_and_pointer_completion_dirties_the_profile() {
    for (width, sv) in [(280., true), (900., false)] {
        let mut agenda = Agenda::default();
        agenda
            .import(&task(
                "UID:setup\nDUE:20260603T123000\nSUMMARY:Pack\nLOCATION:Meeting room",
            ))
            .unwrap();
        let ctx = egui::Context::default();
        wiz_ui::configure_product_local(&ctx, wiz_ui::Product::ShellWiz);
        let frame = |agenda: &mut Agenda, events: Vec<egui::Event>| {
            let mut dirty = false;
            let output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(width, 1100.),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| {
                    dirty |= agenda.show(ui, sv);
                },
            );
            let mut labels = std::collections::BTreeMap::new();
            for shape in output.shapes {
                if let egui::Shape::Text(t) = shape.shape
                    && !t.galley.text().is_empty()
                {
                    let r = t.visual_bounding_rect();
                    assert!(r.right() <= width + 1., "{width} {} {r:?}", t.galley.text());
                    labels.insert(t.galley.text().to_owned(), r.center());
                }
            }
            (dirty, labels)
        };
        let (dirty, labels) = frame(&mut agenda, vec![]);
        assert!(!dirty);
        let pos = labels[lang(sv, "Completed", "Klar")];
        let button = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        frame(
            &mut agenda,
            vec![egui::Event::PointerMoved(pos), button(true)],
        );
        assert!(frame(&mut agenda, vec![button(false)]).0);
        assert!(agenda.export().contains("STATUS:COMPLETED"));
        assert!(!frame(&mut agenda, vec![]).0);
    }
}

#[test]
fn review_labels_a_task_before_adding_anything_and_hides_actions() {
    let mut agenda = Agenda::default();
    let source = task(
        "DUE;VALUE=DATE:20260603\nSUMMARY:Prepare list\nSTATUS:COMPLETED\nBEGIN:VALARM\nACTION:EMAIL\nEND:VALARM",
    );
    assert_eq!(agenda.review(&source, false), Ok(1));
    let ctx = egui::Context::default();
    wiz_ui::configure_product_local(&ctx, wiz_ui::Product::ShellWiz);
    let output = ctx.run_ui(egui::RawInput::default(), |ui| {
        assert!(!agenda.show(ui, false));
    });
    let text = output
        .shapes
        .iter()
        .filter_map(|s| {
            if let egui::Shape::Text(t) = &s.shape {
                Some(t.galley.text())
            } else {
                None
            }
        })
        .collect::<String>();
    assert!(text.contains("Completed task") && text.contains("Due") && text.contains("2026-06-03"));
    assert!(!text.contains("EMAIL"));
    assert!(output.platform_output.commands.is_empty());
    assert!(agenda.is_empty() && agenda.reviewing());
}

#[test]
fn exceptions_cannot_evade_work_limits_or_change_types() {
    let source = calendar("DTSTART:20280101\nRRULE:FREQ=DAILY;COUNT=2\nEXDATE:20280101,20280102");
    let mut agenda = Agenda::default();
    let batch = source.repeat(MAX_EVENTS / 2) + &calendar("DTSTART:20280101");
    assert!(agenda.review(&batch, false).is_err());
    assert!(agenda.is_empty() && !agenda.reviewing());
}
