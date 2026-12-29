//! Display geometry and actual egui input through the public host entry point.
use super::*;
use egui::{
    Context, Event as Input, Key, Modifiers, PointerButton, Pos2, RawInput, Rect, Shape, Vec2,
};
use std::collections::BTreeMap;

fn date(s: &str) -> NaiveDate {
    NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
}
fn month(day: &str) -> Agenda {
    Agenda {
        state: State::for_day(date(day)),
        ..Default::default()
    }
}

struct Frame {
    cells: Vec<Rect>,
    outline: Option<Rect>,
    labels: BTreeMap<String, Pos2>,
    actions: bool,
    dirty: bool,
}

fn context() -> Context {
    let c = Context::default();
    wiz_ui::configure_product_local(&c, wiz_ui::Product::ShellWiz);
    c
}

fn draw(ctx: &Context, agenda: &mut Agenda, size: Vec2, sv: bool, events: Vec<Input>) -> Frame {
    let mut dirty = false;
    let mut actions = false;
    let out = ctx.run_ui(
        RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
            events,
            ..Default::default()
        },
        |ui| {
            dirty |= agenda.show_with_files(ui, sv, |ui| {
                actions = true;
                for icon in [Icon::Open, Icon::Extract, Icon::Refresh, Icon::Network] {
                    ui.add(Button::icon(icon, "Fixture"));
                }
            });
        },
    );
    let mut labels = BTreeMap::new();
    let mut cells = Vec::new();
    let mut outline = None;
    for shape in out.shapes {
        match shape.shape {
            Shape::Text(t) if !t.galley.text().is_empty() => {
                let b = t.visual_bounding_rect();
                assert!(
                    b.right() <= size.x + 1.,
                    "{size:?} text overflow {} {b:?}",
                    t.galley.text()
                );
                labels.insert(t.galley.text().to_owned(), b.center());
            }
            Shape::Rect(r)
                if r.corner_radius == egui::CornerRadius::ZERO
                    && r.stroke.width == 1.
                    && r.rect.width() > 30.
                    && r.rect.height() > 30. =>
            {
                // The inward-facing outline closes the cropped right/bottom
                // edges of the month. Only centered strokes delimit days.
                match r.stroke_kind {
                    egui::StrokeKind::Middle => cells.push(r.rect),
                    egui::StrokeKind::Inside => outline = Some(r.rect),
                    _ => {}
                }
            }
            _ => {}
        }
    }
    Frame {
        labels,
        cells,
        outline,
        dirty,
        actions,
    }
}

fn click(ctx: &Context, agenda: &mut Agenda, size: Vec2, pos: Pos2) {
    let pointer = |pressed| Input::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    draw(
        ctx,
        agenda,
        size,
        false,
        vec![Input::PointerMoved(pos), pointer(true)],
    );
    draw(ctx, agenda, size, false, vec![pointer(false)]);
}

#[test]
fn full_month_fills_the_surface_at_every_width_and_week_count() {
    for size in [
        vec2(280., 515.),
        vec2(586., 344.),
        vec2(610., 440.),
        vec2(685., 515.),
        vec2(1200., 805.),
        vec2(1700., 990.),
    ] {
        for (date, weeks, sv) in [
            ("2021-02-01", 4, true),
            ("2026-04-01", 5, false),
            ("2026-08-01", 6, true),
        ] {
            let mut agenda = month(date);
            let ctx = context();
            let frame = draw(&ctx, &mut agenda, size, sv, vec![]);
            assert!(frame.actions && !frame.dirty);
            assert_eq!(frame.cells.len(), weeks * 7, "{size:?} {date}");
            let first = frame.cells[0];
            let last = frame.cells[weeks * 7 - 1];
            assert_eq!(frame.outline, Some(first.union(last)));
            assert!(
                first.left() <= 10. && last.right() >= size.x - 10.,
                "{size:?} {first:?} {last:?}"
            );
            assert!(
                first.top()
                    < if size.x < 356. {
                        176.
                    } else if size.x < 586. {
                        145.
                    } else {
                        104.
                    },
                "{size:?} {first:?}"
            );
            assert!(last.bottom() >= size.y - 10., "{size:?} {last:?}");
            for (index, cell) in frame.cells.iter().enumerate() {
                if index % 7 != 6 {
                    assert!((cell.right() - frame.cells[index + 1].left()).abs() < 0.01);
                }
                if index >= 7 {
                    assert!((cell.top() - frame.cells[index - 7].bottom()).abs() < 0.01);
                }
                assert!((cell.width() - first.width()).abs() < 0.01);
                assert!((cell.height() - first.height()).abs() < 0.01);
            }
        }
    }
}

#[test]
fn selecting_a_square_opens_the_day_and_escape_restores_the_entire_grid() {
    for size in [
        vec2(280., 515.),
        vec2(685., 515.),
        vec2(1200., 800.),
        vec2(1700., 980.),
    ] {
        let ctx = context();
        let mut agenda = month("2030-07-01");
        let full = draw(&ctx, &mut agenda, size, false, vec![]);
        click(&ctx, &mut agenda, size, full.cells[15].center());
        let details = draw(&ctx, &mut agenda, size, false, vec![]);
        assert!(agenda.state.panel && !agenda.state.editing);
        assert!(details.labels.contains_key("New task"));
        assert_eq!(agenda.state.day, date("2030-07-16"));
        if size.x >= 900. {
            assert_eq!(details.cells.len(), full.cells.len());
            assert!(details.cells[0].width() < full.cells[0].width());
        } else {
            assert!(details.cells.is_empty());
            assert!(details.labels.contains_key("Month"));
        }
        assert!(agenda.escape() && !agenda.escape());
        assert_eq!(
            draw(&ctx, &mut agenda, size, false, vec![]).cells,
            full.cells
        );
    }
}

#[test]
fn enter_opens_a_keyboard_selected_day_and_page_down_clamps_to_month_end() {
    let ctx = context();
    let mut agenda = month("2030-01-01");
    let size = vec2(1200., 800.);
    let first = draw(&ctx, &mut agenda, size, false, vec![]);
    let index = (date("2030-01-31") - date("2029-12-31")).num_days() as usize;
    click(&ctx, &mut agenda, size, first.cells[index].center());
    let _ = draw(&ctx, &mut agenda, size, false, vec![]);
    let key = |key| Input::Key {
        key,
        physical_key: None,
        repeat: false,
        pressed: true,
        modifiers: Modifiers::NONE,
    };
    draw(&ctx, &mut agenda, size, false, vec![key(Key::PageDown)]);
    assert_eq!(agenda.state.day, date("2030-02-28"));
    draw(&ctx, &mut agenda, size, false, vec![key(Key::ArrowDown)]);
    assert_eq!(agenda.state.day, date("2030-03-07"));
    assert!(agenda.escape());
    draw(&ctx, &mut agenda, size, false, vec![]);
    draw(&ctx, &mut agenda, size, false, vec![key(Key::Enter)]);
    assert!(agenda.state.panel);
    assert_eq!(agenda.state.day, date("2030-03-07"));
}

#[test]
fn draft_and_import_review_survive_view_changes() {
    let mut agenda = month("2030-07-02");
    let ctx = context();
    agenda.state.start_editor(true);
    agenda.state.draft.title = "Private draft".into();
    assert!(agenda.escape());
    agenda.state.open_day(date("2030-08-12"));
    agenda.state.list(true);
    agenda.state.query = "fika".into();
    let invite = "BEGIN:VCALENDAR\nBEGIN:VEVENT\nDTSTART:20300301\nSUMMARY:Meeting\nEND:VEVENT\nEND:VCALENDAR";
    agenda.review(invite, false).unwrap();
    let review = draw(&ctx, &mut agenda, vec2(685., 515.), false, vec![]);
    assert!(!review.actions && !review.dirty && review.cells.is_empty());
    assert!(agenda.escape() && !agenda.reviewing() && agenda.is_empty());
    assert_eq!(agenda.state.query, "fika");
    agenda.state.start_editor(false);
    assert!(agenda.state.draft.task);
    assert_eq!(agenda.state.day, date("2030-07-02"));
    assert_eq!(agenda.state.draft.title, "Private draft");
    agenda.create(false).unwrap();
    assert!(agenda.state.panel && !agenda.state.editing);
    agenda.reset_view();
    assert_eq!(agenda.len(), 1);
    assert!(!agenda.state.panel);
}

#[test]
fn dense_date_shows_truncated_titles_and_counts_remaining_entries() {
    let mut agenda = month("2030-07-02");
    for i in 0..15 {
        let text = format!(
            "BEGIN:VCALENDAR\nBEGIN:VEVENT\nDTSTART:20300702T093000\nSUMMARY:Conference {i} {}\nEND:VEVENT\nEND:VCALENDAR",
            "x".repeat(160)
        );
        agenda.import(&text).unwrap();
    }
    agenda.state.close_panel();
    let desktop = draw(&context(), &mut agenda, vec2(1200., 800.), false, vec![]);
    assert!(
        desktop
            .labels
            .keys()
            .any(|text| text.starts_with("09:30  Conference"))
    );
    let n = desktop
        .labels
        .keys()
        .find_map(|s| s.strip_prefix('+').and_then(|n| n.parse::<usize>().ok()))
        .unwrap();
    let visible = desktop
        .labels
        .keys()
        .filter(|s| s.starts_with("09:30"))
        .count();
    assert_eq!(visible + n, 15);
    let narrow = draw(&context(), &mut agenda, vec2(280., 515.), true, vec![]);
    assert!(!narrow.labels.keys().any(|text| text.contains("Conference")));
}

#[test]
fn plus_creates_on_the_clicked_day_and_navigation_preserves_typed_text() {
    let ctx = context();
    let mut agenda = month("2030-07-01");
    let size = vec2(1200., 805.);
    let full = draw(&ctx, &mut agenda, size, false, vec![]);
    click(
        &ctx,
        &mut agenda,
        size,
        full.cells[15].right_top() + vec2(-15., 14.),
    );
    assert!(agenda.state.editing);
    assert_eq!(agenda.state.day, date("2030-07-16"));
    let _ = draw(&ctx, &mut agenda, size, false, vec![]);
    draw(
        &ctx,
        &mut agenda,
        size,
        false,
        vec![Input::Text("Book club".into())],
    );
    assert_eq!(agenda.state.draft.title, "Book club");
    assert!(agenda.escape());
    let full = draw(&ctx, &mut agenda, size, false, vec![]);
    click(&ctx, &mut agenda, size, full.cells[20].center());
    assert_eq!(agenda.state.day, date("2030-07-21"));
    let frame = draw(&ctx, &mut agenda, size, false, vec![]);
    click(&ctx, &mut agenda, size, frame.labels["Resume draft"]);
    assert_eq!(agenda.state.day, date("2030-07-16"));
    assert_eq!(agenda.state.draft.title, "Book club");
    assert!(agenda.state.editing);
}

#[test]
fn search_crosses_dates_and_tasks_filter_is_independent_of_day() {
    let mut agenda = month("2030-07-01");
    let source = "BEGIN:VCALENDAR\nBEGIN:VEVENT\nDTSTART:20300301\nSUMMARY:Practice\nLOCATION:Studio\nEND:VEVENT\nBEGIN:VTODO\nSUMMARY:Clean studio\nDUE:20201215\nEND:VTODO\nEND:VCALENDAR";
    agenda.import(source).unwrap();
    agenda.state.list(false);
    agenda.state.query = "STUDIO".into();
    let ctx = context();
    let size = vec2(685., 805.);
    let all = draw(&ctx, &mut agenda, size, false, vec![]);
    assert!(all.labels.contains_key("Practice") && all.labels.contains_key("Clean studio"));
    agenda.state.open_tasks = true;
    let tasks = draw(&ctx, &mut agenda, size, false, vec![]);
    assert!(!tasks.labels.contains_key("Practice") && tasks.labels.contains_key("Clean studio"));
}
