use super::*;
use crate::{sandbox::Letter, store::Profile};

fn mail(id: &str, parent: &str, account: &str) -> Item {
    Item::new(
        Letter {
            subject: "Studio lighting · Åsa".into(),
            id: id.into(),
            in_reply_to: parent.into(),
            date: "2026-03-07T04:30:00+02:00".into(),
            from: "Studio <artist@example.invalid>".into(),
            from_addr: Some("artist@example.invalid".into()),
            body: "Two lamps and a camera".into(),
            cc: "Mira <review@example.invalid>".into(),
            ..Default::default()
        },
        account,
    )
}
#[test]
fn quoted_fields_alternatives_and_exclusions_share_the_mailbox_index() {
    let m = mail("a@b", "", "studio@example.invalid");
    for q in [
        r#"SUBJECT:"studio Lighting" -is:read"#,
        r#""studio lighting" "two lamps" OR is:starred"#,
        "is:read OR from:studio -is:starred on:2026-03",
        "account:STUDIO@example.invalid sender:artist@example.invalid",
        "subject:åSA cc:review id:a@b body:camera",
        "after:2026-03-06 before:2026-03-08",
        "before:2027",
        "",
    ] {
        assert!(Query::new(q).matches(&m), "{q}");
    }
    for q in [
        "subject:camera",
        "sender:studio",
        "sender:artist",
        "account:studio",
        "on:2026-03-08",
        "-from:studio -file:plan",
        r#""lighting studio""#,
        "is:read OR has:invite is:unread",
        "after:2026-03-07",
    ] {
        assert!(!Query::new(q).matches(&m), "{q}");
    }
}

#[test]
fn malformed_terms_cannot_become_match_all_rules() {
    let m = mail("a@b", "", "");
    for s in [
        "OR hello",
        "hello OR",
        "hello OR OR no",
        "-",
        "subject:\"",
        "\"\"",
        "on:2026-02-29",
        "on:2026-04-31",
    ] {
        assert!(!Query::new(s).matches(&m), "{s}");
        assert!(Query::rule(s).is_none());
    }
    for bad in [
        "",
        "  ",
        "has:attachemnt",
        "-is:madeup",
        "-unk:thing",
        "tag:",
    ] {
        assert!(Query::rule(bad).is_none());
    }
    assert!(Query::rule(&"word ".repeat(33)).is_none());
    assert!(Query::rule(&"ö".repeat(257)).is_none());
    assert!(Query::new("   ").matches(&m));
    assert!(Query::rule("on:2024-02-29").is_some());
}

#[test]
fn quoted_or_and_escapes_are_literal() {
    let m = Item::new(
        Letter {
            subject: r#"One "blue" OR \ more"#.into(),
            ..Default::default()
        },
        "",
    );
    assert!(Query::new(r#"subject:"one \"blue\"" "OR" "\\""#).matches(&m));
    assert!(!Query::new(r#"is:read "OR" is:unread"#).matches(&m));
}

#[test]
fn visible_conversations_keep_message_actions_and_account_boundaries() {
    let mut profile = Organization::default();
    let mut mail = vec![
        mail("answer@x", "first@x", "A"),
        mail("first@x", "", "B"),
        mail("first@x", "", "A"),
        mail("late@x", "", "A"),
        mail("no-id", "", "A"),
        mail("other@x", "unknown@x", "A"),
    ];
    mail[3].data.references = vec!["first@x".into(), "missing@x".into()];
    let mut rows = vec![3, 4, 0, 1, 5, 2];
    profile.group(&mail, &mut rows);
    assert_eq!(rows, [3, 4, 0, 1, 5, 2]);
    profile.conversations = true;
    profile.group(&mail, &mut rows);
    assert_eq!(rows, [3, 0, 2, 4, 1, 5]);
    assert_eq!(threads::members(&mail, &rows, 0), [3, 0, 2]);
    assert_eq!(threads::members(&mail, &[0, 1, 3], 0), [0]);
    assert!(threads::members(&mail, &[0, 1, 3], 2).is_empty());
    assert!(mail.iter().all(|m| !m.read && !m.starred));
}

#[test]
fn duplicates_cycles_and_reference_fanout_remain_bounded() {
    let mail = vec![
        mail("a@x", "b@x", "A"),
        mail("b@x", "a@x", "A"),
        mail("c@x", "", "A"),
        mail("c@x", "", "A"),
        mail("d@x", "c@x", "A"),
        mail("e@x", "e@x", "A"),
    ];
    assert_eq!(
        threads::groups(&mail, &[0, 1, 2, 3, 4, 5]),
        [0, 0, 2, 3, 4, 5]
    );
    let mut forged = self::mail("f@x", "", "A");
    forged.data.references = vec!["a@x".into(), "e@x".into()];
    let mut mail = mail;
    mail.push(forged);
    assert_eq!(
        threads::groups(&mail, &[0, 1, 2, 3, 4, 5, 6]),
        [0, 0, 2, 3, 4, 5, 5]
    );
}

#[test]
fn grouping_does_not_depend_on_recursion_or_reply_direction() {
    let letters = (0..2500)
        .map(|id| mail(&format!("{id}@x"), &format!("{}@x", id + 1), "A"))
        .collect::<Vec<_>>();
    let mut rows = (0..letters.len()).rev().collect::<Vec<_>>();
    let before = rows.clone();
    threads::adjacent(&letters, &mut rows);
    assert_eq!(rows, before);
    assert!(threads::groups(&letters, &rows).iter().all(|&g| g == 0));
}

fn rule() -> Rule {
    Rule {
        search: r#"subject:"studio lighting" -has:attachment"#.into(),
        account: Some("A".into()),
        label: "Studio".into(),
        paused: false,
    }
}

#[test]
fn rules_only_fill_empty_local_labels_on_the_first_matching_new_copy() {
    let mut p = Profile::default();
    let old = mail("old@x", "", "A");
    p.insert(vec![old.clone()]).unwrap();
    p.organize.rules = vec![
        Rule {
            paused: true,
            label: "Paused".into(),
            ..rule()
        },
        rule(),
        Rule {
            label: "Later".into(),
            ..rule()
        },
    ];
    let mut labelled = mail("already@x", "", "A");
    labelled.tag = "Manual".into();
    let mut sent = mail("out@x", "", "A");
    sent.sent = true;
    let new = mail("fresh@x", "", "A");
    p.insert(vec![new.clone(), mail("b@x", "", "B"), labelled, sent, old])
        .unwrap();
    let tags = p.mail.iter().map(|m| m.tag.as_str()).collect::<Vec<_>>();
    assert_eq!(tags, ["Studio", "", "Manual", "", ""]);
    p.mail[0].tag.clear();
    assert_eq!(p.insert(vec![new]).unwrap(), 0);
    assert!(p.mail[0].tag.is_empty());
    assert!(
        p.mail
            .iter()
            .all(|m| !m.read && !m.starred && !m.archived && !m.trash)
    );
}

#[test]
fn old_profiles_load_with_opt_in_defaults_and_ignore_in_progress_rule_text() {
    let mut org: Organization = serde_json::from_str("{}").unwrap();
    assert!(org.validate().is_ok() && !org.conversations && org.rules.is_empty());
    org.editor = Some(Editor {
        draft: rule(),
        ..Default::default()
    });
    assert!(!serde_json::to_string(&org).unwrap().contains("Studio"));
    org.rules = vec![rule(); MAX_RULES];
    assert!(org.validate().is_ok());
    org.rules.push(rule());
    assert!(org.validate().is_err());
    org.rules = vec![Rule {
        label: "x\n".into(),
        ..rule()
    }];
    assert!(org.validate().is_err());
}

#[test]
fn due_filters_and_local_folder_switch_keep_account_and_mail_unchanged() {
    let ctx = egui::Context::default();
    let mut desk = Desk::new(&ctx, true, View::Inbox);
    desk.p.mail = vec![
        mail("a@b", "", "A"),
        mail("b@x", "", "A"),
        mail("c@x", "", "B"),
    ];
    let time = now();
    desk.p.mail[0].follow_up = time - 1;
    desk.p.mail[1].follow_up = time + DAY;
    desk.p.mail[2].follow_up = time - 1;
    desk.account = Some("A".into());
    desk.attached = true;
    desk.use_search("is:due");
    assert_eq!(desk.visible(), [0]);
    desk.use_search("has:followup");
    assert_eq!(desk.visible(), [0, 1]);
    desk.p.mail[0].trash = true;
    assert_eq!(desk.visible(), [1]);
    desk.p.mail[1].follow_up = 0;
    assert!(desk.visible().is_empty());
    assert!(desk.p.mail.iter().all(|m| !m.read));
}

#[test]
fn controls_and_modal_render_in_compact_and_wide_english_and_swedish() {
    for sv in [false, true] {
        for width in [340., 790.] {
            let ctx = egui::Context::default();
            let mut desk = Desk::new(&ctx, true, View::Inbox);
            desk.p.appearance.sv = sv;
            desk.p.mail = vec![mail("a@x", "", "A"), mail("b@x", "a@x", "A")];
            desk.p.mail[1].follow_up = now() - 60;
            desk.p.organize.conversations = true;
            desk.p.organize.rules = vec![rule()];
            desk.query = "subject:studio".into();
            desk.open_rules();
            assert!(desk.p.organize.is_open());
            for _ in 0..3 {
                let frame = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(width, 420.),
                        )),
                        ..Default::default()
                    },
                    |ui| {
                        desk.organize_filters(ui);
                        desk.smart_folders(ui);
                        ui.horizontal_wrapped(|ui| desk.follow_up_controls(ui, 1));
                        desk.organize_window(ui.ctx());
                    },
                );
                assert!(!frame.shapes.is_empty());
            }
            assert!(desk.p.organize.is_open());
        }
    }
}
