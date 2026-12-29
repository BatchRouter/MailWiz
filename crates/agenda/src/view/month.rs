//! One shared coordinate system keeps cell edges aligned at fractional scales.
use super::{DAYS, Event, State, When, lang, time_label};
use chrono::{Datelike, Days, Months, NaiveDate};
use egui::{Align2, Key, Rect, RichText, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use wiz_ui::{fonts, palette, palette::blend};

struct Month {
    first: NaiveDate,
    start: NaiveDate,
    weeks: usize,
    grid: Rect,
}

impl Month {
    fn new(day: NaiveDate, bounds: Rect) -> Self {
        let first = day.with_day(1).expect("a month has a first day");
        let start = first - Days::new(first.weekday().num_days_from_monday().into());
        let next = first + Months::new(1);
        let weeks = ((next - start).num_days() as usize).div_ceil(7);
        let mut grid = bounds;
        grid.min.y += (bounds.height() * 0.09)
            .clamp(18., 32.)
            .min(bounds.height() * 0.22);
        Self {
            first,
            start,
            weeks,
            grid,
        }
    }

    fn cell(&self, index: usize) -> Rect {
        let x = |n: usize| self.grid.left() + self.grid.width() * n as f32 / 7.;
        let y = |n: usize| self.grid.top() + self.grid.height() * n as f32 / self.weeks as f32;
        let col = index % 7;
        let row = index / 7;
        Rect::from_min_max(pos2(x(col), y(row)), pos2(x(col + 1), y(row + 1)))
    }

    fn entries<'a>(&self, events: &'a [Event]) -> [Vec<&'a Event>; 42] {
        let mut entries: [Vec<&Event>; 42] = std::array::from_fn(|_| Vec::new());
        let last = self.start + Days::new((self.weeks * 7 - 1) as u64);
        for event in events {
            let from = event.first_day().max(self.start);
            let until = event.last_day().min(last);
            if from <= until {
                let left = (from - self.start).num_days() as usize;
                let right = (until - self.start).num_days() as usize;
                for list in &mut entries[left..=right] {
                    list.push(event);
                }
            }
        }
        entries
    }
}

fn caption(event: &Event, sv: bool) -> &str {
    if event.title.is_empty() {
        lang(sv, "Untitled", "Namnlös")
    } else {
        &event.title
    }
}

fn chip_label(event: &Event, day: NaiveDate, sv: bool, wide: bool) -> String {
    let name = caption(event, sv);
    if let Some(done) = event.completed {
        return if done {
            format!("✓  {name}")
        } else {
            format!("□  {name}")
        };
    }
    if day != event.first_day() {
        return format!("↳  {name}");
    }
    if matches!(event.start, When::Date(_)) || !wide {
        return name.to_owned();
    }
    format!("{}  {name}", event.start.local().format("%H:%M"))
}

fn paint_items(ui: &Ui, day: NaiveDate, rect: Rect, items: &[&Event], sv: bool) {
    if items.is_empty() {
        return;
    }
    let p = palette(ui.ctx());
    let painter = ui.painter().with_clip_rect(ui.clip_rect().intersect(rect));
    let compact = rect.width() < 115.;
    let roomy = rect.width() >= 145. && rect.height() >= 92.;
    let header = if roomy {
        34.
    } else if rect.height() < 50. {
        23.
    } else {
        27.
    };
    let pitch = if roomy {
        24.
    } else if rect.height() < 50. {
        18.
    } else {
        20.
    };
    let rows = ((rect.height() - header - 2.) / pitch).floor().max(0.) as usize;
    if rows == 0 || rect.width() < 63. {
        let center = if rect.height() >= 36. {
            rect.center_bottom() - vec2(0., 6.)
        } else {
            rect.right_top() + vec2(-7., 6.)
        };
        let count = if rect.height() >= 36. {
            items.len().min(3)
        } else {
            1
        };
        if rect.height() >= 9. && rect.width() > 24. {
            for i in 0..count {
                let x = (i as f32 - (count - 1) as f32 * 0.5) * 6.;
                painter.circle_filled(center + vec2(x, 0.), 2., p.accent);
            }
        }
        return;
    }
    let indent = if compact { 4. } else { 6. };
    // Keep at least one title visible. A compact +N in the date row accounts
    // for every hidden item even when there is only one available text row.
    if items.len() > rows {
        painter.text(
            rect.right_top() + vec2(-indent, header * 0.5),
            Align2::RIGHT_CENTER,
            format!("+{}", items.len() - rows),
            fonts::font(ui.ctx(), 11., 650.),
            p.muted,
        );
    }
    for (row, item) in items.iter().take(rows).enumerate() {
        let chip = Rect::from_min_size(
            rect.min + vec2(indent, header + row as f32 * pitch),
            vec2(rect.width() - 2. * indent, pitch - 3.),
        );
        let color = match item.completed {
            Some(true) => p.muted,
            Some(false) => p.warning,
            None if matches!(item.start, When::Date(_)) => p.accent,
            None => blend(p.accent, p.text, 0.22),
        };
        painter.rect_filled(
            chip,
            4.,
            blend(
                p.panel,
                color,
                if item.completed == Some(true) {
                    0.07
                } else {
                    0.14
                },
            ),
        );
        painter.rect_filled(
            Rect::from_min_size(chip.min, vec2(3., chip.height())),
            2.,
            color,
        );
        let text = chip_label(item, day, sv, chip.width() >= 92.);
        let ink = if item.completed == Some(true) {
            p.muted
        } else {
            p.text
        };
        let size = if roomy { 13.5 } else { 12. };
        let mut job =
            egui::text::LayoutJob::simple_singleline(text, fonts::font(ui.ctx(), size, 560.), ink);
        job.wrap = egui::text::TextWrapping::truncate_at_width(chip.width() - 10.);
        let g = painter.layout_job(job);
        painter
            .with_clip_rect(painter.clip_rect().intersect(chip))
            .galley(chip.left_center() + vec2(6., -g.size().y * 0.5), g, ink);
    }
}

impl State {
    pub(super) fn month(&mut self, ui: &mut Ui, sv: bool, events: &[Event], today: NaiveDate) {
        let bounds = ui.available_rect_before_wrap();
        if bounds.width() < 7. || bounds.height() < 7. {
            return;
        }
        let (bounds, _) = ui.allocate_exact_size(bounds.size(), Sense::hover());
        let month = Month::new(self.day, bounds);
        let cells = month.entries(events);
        let p = palette(ui.ctx());
        let border = Stroke::new(1_f32, blend(p.line, p.text, 0.19));
        let painter = ui
            .painter()
            .with_clip_rect(ui.clip_rect().intersect(bounds));
        let tight = month.cell(0).width() < 80.;
        let day_id = ui.id().with("calendar-day");
        let compact = month.cell(0).height() < 43. || month.cell(0).width() < 63.;
        for (column, label) in DAYS[sv as usize].iter().enumerate() {
            let cell = month.cell(column);
            let header = Rect::from_min_max(pos2(cell.left(), bounds.top()), cell.right_top());
            let center = if tight {
                header.center()
            } else {
                header.left_center() + vec2(11., 0.)
            };
            let align = if tight {
                Align2::CENTER_CENTER
            } else {
                Align2::LEFT_CENTER
            };
            painter.text(
                center,
                align,
                label,
                fonts::font(ui.ctx(), if tight { 11. } else { 13. }, 650.),
                p.muted,
            );
        }
        let mut pick = None;
        for (index, items) in cells.iter().enumerate().take(month.weeks * 7) {
            let rect = month.cell(index);
            let day = month.start + Days::new(index as u64);
            let enabled = (1..=9999).contains(&day.year());
            let current = day == today;
            let selected = day == self.day && self.panel;
            let response = ui.interact(
                rect,
                day_id.with(day),
                if enabled {
                    Sense::click()
                } else {
                    Sense::hover()
                },
            );
            let label = format!(
                "{} · {} {}",
                day.format("%Y-%m-%d"),
                items.len(),
                lang(sv, "items", "poster")
            );
            response.widget_info(|| {
                egui::WidgetInfo::selected(egui::WidgetType::Button, enabled, selected, &label)
            });
            if response.clicked() {
                response.request_focus();
            }
            if response.has_focus() {
                for (key, n, by_month) in [
                    (Key::ArrowLeft, -1, false),
                    (Key::ArrowRight, 1, false),
                    (Key::ArrowUp, -7, false),
                    (Key::ArrowDown, 7, false),
                    (Key::PageUp, -1, true),
                    (Key::PageDown, 1, true),
                ] {
                    if ui.input_mut(|input| input.consume_key(egui::Modifiers::NONE, key)) {
                        self.set_day(day);
                        self.move_by(n, by_month);
                        ui.memory_mut(|mem| mem.request_focus(day_id.with(self.day)));
                        ui.ctx().request_repaint();
                        break;
                    }
                }
            }
            let outside = day.month() != month.first.month();
            let fill = if response.hovered() && enabled {
                p.hover
            } else if selected || current {
                blend(p.panel, p.accent, if selected { 0.11 } else { 0.055 })
            } else if outside {
                p.bg
            } else if index % 7 >= 5 {
                blend(p.panel, p.surface, 0.72)
            } else {
                p.panel
            };
            painter.rect_filled(rect, 0., fill);
            let ink = if current {
                p.ink
            } else if outside {
                p.muted
            } else {
                p.text
            };
            let center = if compact {
                rect.center()
                    - vec2(
                        0.,
                        if !items.is_empty() && rect.height() >= 36. {
                            3.
                        } else {
                            0.
                        },
                    )
            } else if rect.height() < 50. {
                rect.min + vec2(14., 11.5)
            } else if rect.width() >= 145. && rect.height() >= 92. {
                rect.min + vec2(18., 17.)
            } else {
                rect.min + vec2(15., 14.)
            };
            let radius = if compact {
                ((rect.height() - 8.) * 0.5).clamp(6., 11.)
            } else if rect.height() >= 92. && rect.width() >= 145. {
                13.
            } else {
                11.
            };
            if current {
                painter.circle_filled(center, radius, p.accent);
            }
            if rect.height() >= 16. && rect.width() >= 19. {
                painter.text(
                    center,
                    Align2::CENTER_CENTER,
                    day.day(),
                    fonts::font(
                        ui.ctx(),
                        if compact {
                            12.
                        } else if rect.width() > 145. {
                            15.
                        } else {
                            13.
                        },
                        if outside { 450. } else { 650. },
                    ),
                    ink,
                );
            }
            paint_items(ui, day, rect, items, sv);
            painter.rect_stroke(rect, 0., border, StrokeKind::Middle);
            if selected || response.has_focus() {
                painter.rect_stroke(rect, 0., Stroke::new(2_f32, p.accent), StrokeKind::Inside);
            }
            // The first click can resize the month when a side panel opens.
            // A second click may now be over another date. Never create there
            // unless the user specifically selected that date first.
            let quick_add = response.hovered()
                && enabled
                && rect.width() >= 80.
                && rect.height() >= 50.
                && items.len() <= 1
                && !self.editing
                && self.paused.is_none();
            let plus = Rect::from_center_size(rect.right_top() + vec2(-15., 14.), vec2(23., 23.));
            if quick_add {
                let active = response.hover_pos().is_some_and(|p| plus.contains(p));
                if active {
                    painter.rect_filled(plus, 5., p.active);
                }
                wiz_ui::icons::paint(
                    &painter,
                    plus.shrink(3.),
                    wiz_ui::Icon::Plus,
                    p.text,
                    p.accent,
                );
            }
            if enabled && (response.clicked() || response.double_clicked()) {
                let instant = quick_add
                    && response
                        .interact_pointer_pos()
                        .is_some_and(|pos| plus.contains(pos));
                let twice = response.double_clicked() && selected;
                pick = Some((day, instant || twice));
            }
            response.on_hover_ui(|ui| {
                ui.set_max_width(320.);
                ui.label(fonts::heading(ui.ctx(), label));
                if quick_add {
                    ui.small(lang(
                        sv,
                        "Use + to add an event.",
                        "Klicka på + för att lägga till en händelse.",
                    ));
                }
                for item in items.iter().take(6) {
                    ui.add(
                        egui::Label::new(RichText::new(format!(
                            "{}  {}",
                            time_label(item, sv),
                            caption(item, sv)
                        )))
                        .wrap(),
                    );
                }
            });
        }
        // The middle stroke on the far edges lies outside the clip rectangle.
        painter.rect_stroke(month.grid, 0., border, StrokeKind::Inside);
        if let Some((day, quick)) = pick {
            self.open_day(day);
            if quick {
                self.start_editor(false);
            }
            ui.ctx().request_repaint();
        }
    }
}
