#[cfg(test)]
mod interaction;
mod month;
use super::series::Frequency;
use super::{Agenda, Event, When, lang};
use chrono::{Datelike, Days, Local, Months, NaiveDate, Timelike};
use egui::{Align, Layout, RichText, ScrollArea, Ui, vec2};
use wiz_ui::{Button, Icon, fonts, palette};

const MONTHS: [[&str; 12]; 2] = [
    [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ],
    [
        "januari",
        "februari",
        "mars",
        "april",
        "maj",
        "juni",
        "juli",
        "augusti",
        "september",
        "oktober",
        "november",
        "december",
    ],
];
const DAYS: [[&str; 7]; 2] = [
    ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"],
    ["Mån", "Tis", "Ons", "Tor", "Fre", "Lör", "Sön"],
];

pub(super) struct Draft {
    pub title: String,
    pub place: String,
    pub start: String,
    pub end: String,
    pub all_day: bool,
    pub task: bool,
    pub frequency: Frequency,
    pub count: String,
}

impl Default for Draft {
    fn default() -> Self {
        Self {
            title: String::new(),
            place: String::new(),
            start: "09:00".into(),
            end: "10:00".into(),
            all_day: false,
            task: false,
            frequency: Frequency::Once,
            count: "4".into(),
        }
    }
}

pub(super) struct State {
    pub day: NaiveDate,
    pub draft: Draft,
    editing: bool,
    panel: bool,
    searching: bool,
    focus_field: bool,
    paused: Option<NaiveDate>,
    open_tasks: bool,
    query: String,
    remove: Option<usize>,
    error: Option<&'static str>,
}

impl Default for State {
    fn default() -> Self {
        Self::for_day(Local::now().date_naive())
    }
}

impl State {
    pub fn for_day(day: NaiveDate) -> Self {
        Self {
            day,
            editing: false,
            panel: false,
            searching: false,
            focus_field: false,
            paused: None,
            open_tasks: false,
            query: String::new(),
            draft: Draft::default(),
            remove: None,
            error: None,
        }
    }

    pub fn clear_confirmation(&mut self) {
        self.remove = None;
        self.error = None;
    }

    pub(super) fn after_import(&mut self, first_day: NaiveDate) {
        // Sorting invalidates removal indices. Keep an open draft on its original day.
        self.remove = None;
        if !self.editing {
            self.open_day(first_day);
        }
    }

    fn set_day(&mut self, day: NaiveDate) {
        if (1..=9999).contains(&day.year()) {
            self.pause_editor();
            self.day = day;
            self.open_tasks = false;
            self.searching = false;
            self.query.clear();
            self.clear_confirmation();
        }
    }

    pub(super) fn move_by(&mut self, delta: i32, month: bool) {
        let amount = delta.unsigned_abs();
        let next = match (month, delta < 0) {
            (true, true) => self.day.checked_sub_months(Months::new(amount)),
            (true, false) => self.day.checked_add_months(Months::new(amount)),
            (false, true) => self.day.checked_sub_days(Days::new(u64::from(amount))),
            (false, false) => self.day.checked_add_days(Days::new(u64::from(amount))),
        };
        if let Some(day) = next {
            self.set_day(day);
        }
    }

    pub(super) fn open_day(&mut self, day: NaiveDate) {
        self.set_day(day);
        self.panel = true;
    }

    fn pause_editor(&mut self) {
        if self.editing {
            self.paused = Some(self.day);
            self.editing = false;
        }
        self.focus_field = false;
    }

    fn close_panel(&mut self) {
        self.pause_editor();
        self.panel = false;
        self.open_tasks = false;
        self.searching = false;
        self.query.clear();
        self.clear_confirmation();
    }

    fn start_editor(&mut self, task: bool) {
        if self.editing {
            self.focus_field = true;
            return;
        }
        if let Some(day) = self.paused.take() {
            self.day = day;
        } else {
            self.draft.task = task;
        }
        self.panel = true;
        self.editing = true;
        self.open_tasks = false;
        self.searching = false;
        self.focus_field = true;
        self.query.clear();
        self.clear_confirmation();
    }

    fn list(&mut self, tasks: bool) {
        self.pause_editor();
        self.panel = true;
        self.open_tasks = tasks;
        self.searching = true;
        self.focus_field = !tasks;
        self.query.clear();
        self.clear_confirmation();
    }

    fn toolbar(&mut self, ui: &mut Ui, sv: bool, today: NaiveDate, files: impl FnOnce(&mut Ui)) {
        let width = ui.available_width();
        let short = width < 860.;
        let compact = width < 680.;
        let tight = width < 670.;
        let count_size = if compact { 18. } else { 22. };
        let nav = |ui: &mut Ui, state: &mut Self| {
            if ui
                .add(Button::icon(
                    Icon::Back,
                    lang(sv, "Previous month", "Föregående månad"),
                ))
                .clicked()
            {
                state.move_by(-1, true);
            }
            if ui
                .add(Button::icon(
                    Icon::Forward,
                    lang(sv, "Next month", "Nästa månad"),
                ))
                .clicked()
            {
                state.move_by(1, true);
            }
            let today_btn = Button::secondary(Icon::Calendar, lang(sv, "Today", "I dag"));
            if ui
                .add(if tight {
                    today_btn.icon_only()
                } else {
                    today_btn
                })
                .clicked()
            {
                state.set_day(today);
            }
        };
        let actions = |ui: &mut Ui, state: &mut Self| {
            let tasks = Button::tab(
                state.open_tasks,
                Icon::List,
                lang(sv, "Open tasks", "Öppna uppgifter"),
            );
            if ui
                .add(if short { tasks.icon_only() } else { tasks })
                .clicked()
            {
                if state.open_tasks {
                    state.close_panel();
                } else {
                    state.list(true);
                }
            }
            if ui
                .add(Button::icon(
                    Icon::Search,
                    lang(sv, "Search calendar", "Sök i kalendern"),
                ))
                .clicked()
            {
                if state.searching {
                    state.focus_field = true;
                } else {
                    state.list(false);
                }
            }
            files(ui);
            let name = if state.paused.is_some() || state.editing {
                lang(sv, "Resume draft", "Fortsätt utkast")
            } else {
                lang(sv, "New event", "Ny händelse")
            };
            let new = Button::primary(Icon::Plus, name);
            if ui
                .add(if width < 626. { new.icon_only() } else { new })
                .clicked()
            {
                state.start_editor(false);
            }
        };
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(if compact { 3. } else { 5. }, 4.);
            let month = MONTHS[sv as usize][self.day.month0() as usize];
            let title = format!("{month} {}", self.day.year());
            ui.label(fonts::heading(ui.ctx(), title).size(count_size));
            if !compact {
                ui.add_space(6.);
            }
            nav(ui, self);
            if width >= 920. {
                let remaining = ui.available_size_before_wrap().x;
                // Allow the host four icon buttons. Keep the primary action near
                // the trailing edge, with the navigation stable at the left.
                ui.add_space((remaining - if sv { 506. } else { 468. }).max(0.));
            }
            actions(ui, self);
        });
    }
}

fn task_label(event: &Event, sv: bool) -> String {
    let label = lang(sv, "Due", "Förfaller");
    let format = if matches!(event.start, When::Date(_)) {
        "%Y-%m-%d"
    } else {
        "%Y-%m-%d %H:%M"
    };
    format!("{label} · {}", event.start.local().format(format))
}

fn time_label(event: &Event, sv: bool) -> String {
    if event.completed.is_some() {
        return task_label(event, sv);
    }
    if matches!(event.start, When::Date(_)) {
        let first = event.first_day();
        let last = event.last_day();
        if first != last {
            return format!("{} – {}", first.format("%Y-%m-%d"), last.format("%Y-%m-%d"));
        }
        return lang(sv, "All day", "Hela dagen").into();
    }
    let start = event.start.local();
    let mut time = start.format("%H:%M").to_string();
    if let Some(end) = event.end {
        let end = end.local();
        time = if start.date() == end.date() {
            format!("{time} – {}", end.format("%H:%M"))
        } else {
            format!(
                "{} – {}",
                start.format("%m-%d %H:%M"),
                end.format("%m-%d %H:%M")
            )
        };
    }
    time
}

/// Always include the year and both local dates when a timed event crosses midnight.
fn review_time(event: &Event, sv: bool) -> String {
    if let Some(done) = event.completed {
        let status = if done {
            lang(sv, "Completed task", "Klar uppgift")
        } else {
            lang(sv, "Open task", "Öppen uppgift")
        };
        return format!("{status} · {}", task_label(event, sv));
    }
    let date = |day: NaiveDate| day.format("%Y-%m-%d").to_string();
    let first = event.first_day();
    if matches!(event.start, When::Date(_)) {
        let last = event.last_day();
        let dates = if first == last {
            date(first)
        } else {
            format!("{} – {}", date(first), date(last))
        };
        return format!("{dates} · {}", lang(sv, "All day", "Hela dagen"));
    }
    let clock = |when: When| {
        let time = when.local();
        let pattern = if time.second() == 0 {
            "%H:%M"
        } else {
            "%H:%M:%S"
        };
        time.format(pattern).to_string()
    };
    let start = format!("{} {}", date(first), clock(event.start));
    match event.end {
        Some(end) if end.local().date() == first => format!("{start} – {}", clock(end)),
        Some(end) => format!("{start} – {} {}", date(end.local().date()), clock(end)),
        None => start,
    }
}

impl Agenda {
    fn show_review(&mut self, ui: &mut Ui, sv: bool) {
        let Some(review) = &self.pending else { return };
        let colors = palette(ui.ctx());
        let count = review.events.len();
        let add_label = if review.events.iter().any(|e| e.completed.is_some()) {
            if sv {
                format!("Lägg till {count} poster")
            } else {
                format!("Add {count} items")
            }
        } else {
            match (sv, count) {
                (false, 1) => "Add 1 event".to_owned(),
                (true, 1) => "Lägg till 1 händelse".to_owned(),
                (false, n) => format!("Add {n} events"),
                (true, n) => format!("Lägg till {n} händelser"),
            }
        };
        let mut accept = false;
        let mut cancel = false;
        let title = lang(sv, "Review calendar import", "Granska kalenderimport");
        let safety = lang(
            sv,
            "Check the sender and details before saving. Times are local. Adding entries sends no reply.",
            "Kontrollera avsändaren och uppgifterna innan du sparar. Tider visas lokalt. Inget svar skickas.",
        );
        ScrollArea::vertical()
            .id_salt(("mailwiz.calendar.review", &review.events[0].uid))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.add_space(8.);
                ui.set_max_width(ui.available_width().min(740.));
                ui.label(fonts::heading(ui.ctx(), title).size(20.));
                ui.add(egui::Label::new(safety).wrap());
                if review.duplicates > 0 {
                    let skipped = lang(sv, "Duplicates skipped", "Överhoppade dubbletter");
                    let text = format!("{skipped}: {}", review.duplicates);
                    ui.label(RichText::new(text).color(colors.muted));
                }
                ui.add_space(4.);
                ui.horizontal_wrapped(|ui| {
                    let close = Button::secondary(Icon::Close, lang(sv, "Cancel", "Avbryt"));
                    cancel = ui.add(close).clicked();
                    accept = ui.add(Button::primary(Icon::Check, &add_label)).clicked();
                });
                ui.add_space(8.);
                for (i, event) in review.events.iter().enumerate() {
                    if i > 0 {
                        ui.add_space(6.);
                    }
                    wiz_ui::card(ui, None, |ui| {
                        let time = fonts::weight(ui.ctx(), review_time(event, sv), 600.);
                        ui.add(egui::Label::new(time.color(colors.accent)).wrap());
                        let title = if event.title.is_empty() {
                            lang(sv, "Untitled event", "Namnlös händelse")
                        } else {
                            &event.title
                        };
                        let name = fonts::heading(ui.ctx(), title).size(16.);
                        ui.add(egui::Label::new(name).wrap());
                        if !event.place.is_empty() {
                            let place = RichText::new(&event.place).color(colors.muted);
                            ui.add(egui::Label::new(place).wrap());
                        }
                    });
                }
            });
        if cancel {
            self.cancel_review();
        } else if accept {
            self.confirm_review();
        }
    }

    /// Handle Escape when the host has routed keyboard input to the calendar.
    pub fn escape(&mut self) -> bool {
        if self.reviewing() {
            self.cancel_review();
        } else if self.state.remove.is_some() {
            self.state.clear_confirmation();
        } else if self.state.panel || self.state.editing {
            self.state.close_panel();
        } else {
            return false;
        }
        true
    }

    /// Restore the full month around today. Saved events and pending imports are untouched.
    pub fn reset_view(&mut self) {
        self.state.close_panel();
        self.state.set_day(Local::now().date_naive());
    }

    /// Draw the local calendar and return whether the profile needs saving.
    pub fn show(&mut self, ui: &mut Ui, sv: bool) -> bool {
        self.show_with_files(ui, sv, |_| {})
    }

    /// The caller can place compact import and export buttons in the toolbar.
    /// No file actions are exposed during an outstanding review.
    pub fn show_with_files(&mut self, ui: &mut Ui, sv: bool, files: impl FnOnce(&mut Ui)) -> bool {
        let count = self.len();
        if self.reviewing() {
            self.show_review(ui, sv);
            return self.len() != count;
        }
        let today = Local::now().date_naive();
        self.state.toolbar(ui, sv, today, files);
        ui.add_space(8.);
        let available = ui.available_rect_before_wrap();
        let open = self.state.panel || self.state.editing;
        let wide = available.width() >= 900.;
        let mut details = available;
        let mut grid = available;
        if open && wide {
            let width = (available.width() * 0.32).clamp(335., 450.);
            details.min.x = available.max.x - width;
            grid.max.x = details.min.x - 12.;
        }
        if !open || wide {
            let mut month = ui.new_child(
                egui::UiBuilder::new()
                    .id_salt("mailwiz.month")
                    .max_rect(grid)
                    .layout(Layout::top_down(Align::Min)),
            );
            month.shrink_clip_rect(grid);
            self.state.month(&mut month, sv, &self.events, today);
        }
        let mut changed = false;
        if open {
            let mut side = ui.new_child(
                egui::UiBuilder::new()
                    .id_salt("mailwiz.day")
                    .max_rect(details)
                    .layout(Layout::top_down(Align::Min)),
            );
            side.shrink_clip_rect(details);
            side.horizontal_wrapped(|ui| {
                let close = if wide {
                    Button::icon(Icon::Close, lang(sv, "Close", "Stäng"))
                } else {
                    Button::quiet(Icon::Back, lang(sv, "Month", "Månad"))
                };
                if ui.add(close).clicked() {
                    self.state.close_panel();
                    ui.ctx().request_repaint();
                }
                let day = self.state.day;
                let month = MONTHS[sv as usize][day.month0() as usize];
                let title = if self.state.open_tasks {
                    lang(sv, "Open tasks", "Öppna uppgifter").to_owned()
                } else if self.state.searching {
                    lang(sv, "Search calendar", "Sök i kalendern").to_owned()
                } else {
                    let dow = DAYS[sv as usize][day.weekday().num_days_from_monday() as usize];
                    let display = if day == today {
                        lang(sv, "Today", "I dag")
                    } else {
                        dow
                    };
                    format!("{display}, {} {month}", day.day())
                };
                ui.label(fonts::heading(ui.ctx(), title).size(18.));
            });
            side.add_space(6.);
            ScrollArea::vertical()
                .id_salt((
                    "mailwiz.calendar.details",
                    self.state.day,
                    self.state.editing,
                    self.state.searching,
                    self.state.open_tasks,
                ))
                .auto_shrink([false, false])
                .show(&mut side, |ui| {
                    changed |= self.day_view(ui, sv);
                });
        }
        ui.advance_cursor_after_rect(available);
        changed || count != self.len()
    }

    fn day_view(&mut self, ui: &mut Ui, sv: bool) -> bool {
        let mut changed = false;
        let colors = palette(ui.ctx());
        let day = self.state.day;
        if self.state.editing {
            wiz_ui::card(ui, None, |ui| self.editor(ui, sv));
            return false;
        }
        if self.state.searching {
            let search = wiz_ui::text_edit(ui, &mut self.state.query)
                .hint_text(lang(sv, "Title or location", "Titel eller plats"))
                .desired_width(f32::INFINITY)
                .char_limit(90);
            let r = ui.add(search);
            if self.state.focus_field {
                r.request_focus();
                self.state.focus_field = false;
            }
            if r.changed() {
                self.state.clear_confirmation();
            }
            if wiz_ui::checkbox(
                ui,
                &mut self.state.open_tasks,
                lang(sv, "Open tasks only", "Bara öppna uppgifter"),
            )
            .changed()
            {
                self.state.clear_confirmation();
            }
        } else {
            ui.horizontal_wrapped(|ui| {
                if self.state.paused.is_some() {
                    if ui
                        .add(Button::secondary(
                            Icon::Edit,
                            lang(sv, "Resume draft", "Fortsätt utkast"),
                        ))
                        .clicked()
                    {
                        self.state.start_editor(false);
                    }
                } else {
                    for (task, icon, label) in [
                        (false, Icon::Plus, lang(sv, "New event", "Ny händelse")),
                        (true, Icon::Check, lang(sv, "New task", "Ny uppgift")),
                    ] {
                        if ui.add(Button::secondary(icon, label)).clicked() {
                            self.state.start_editor(task);
                        }
                    }
                }
            });
        }
        ui.add_space(8.);
        let query = self.state.query.trim().to_lowercase();
        let tasks = self.state.open_tasks;
        let mut remove = None;
        let mut visible = 0;
        for (index, event) in self.events.iter_mut().enumerate().filter(|(_, e)| {
            if tasks && e.completed != Some(false) {
                return false;
            }
            if query.is_empty() {
                self.state.searching || e.occurs(day)
            } else {
                e.title.to_lowercase().contains(&query) || e.place.to_lowercase().contains(&query)
            }
        }) {
            visible += 1;
            ui.push_id(index, |ui| {
                wiz_ui::card(ui, None, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            fonts::weight(
                                ui.ctx(),
                                if self.state.searching && !tasks {
                                    review_time(event, sv)
                                } else {
                                    time_label(event, sv)
                                },
                                600.,
                            )
                            .color(colors.accent),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if event.origin.is_some() {
                                ui.small(lang(sv, "Synced", "Synkad"));
                            } else if ui
                                .add(Button::icon(Icon::Trash, lang(sv, "Remove", "Ta bort")))
                                .clicked()
                            {
                                self.state.remove = Some(index);
                            }
                        });
                    });
                    let name = if event.title.is_empty() {
                        lang(sv, "Untitled event", "Namnlös händelse")
                    } else {
                        &event.title
                    };
                    ui.add(egui::Label::new(fonts::heading(ui.ctx(), name).size(16.)).wrap());
                    if !event.place.is_empty() {
                        ui.add(
                            egui::Label::new(RichText::new(&event.place).color(colors.muted))
                                .wrap(),
                        );
                    }
                    if let Some(done) = &mut event.completed
                        && event.origin.is_none()
                    {
                        let before = *done;
                        wiz_ui::checkbox(ui, done, lang(sv, "Completed", "Klar"));
                        if before != *done {
                            changed = true;
                            self.state.remove = None;
                        }
                    }
                    if self.state.remove == Some(index) && event.origin.is_none() {
                        ui.label(lang(
                            sv,
                            "Remove this item from your local calendar?",
                            "Ta bort posten från din lokala kalender?",
                        ));
                        ui.horizontal_wrapped(|ui| {
                            if ui
                                .add(Button::secondary(
                                    Icon::Trash,
                                    lang(sv, "Remove", "Ta bort"),
                                ))
                                .clicked()
                            {
                                remove = Some(index);
                            }
                            if ui
                                .add(Button::quiet(Icon::Close, lang(sv, "Cancel", "Avbryt")))
                                .clicked()
                            {
                                self.state.remove = None;
                            }
                        });
                    }
                });
            });
            ui.add_space(5.);
        }
        if let Some(index) = remove {
            self.events.remove(index);
            self.state.remove = None;
        }
        if visible == 0 && !self.state.editing {
            ui.label(if !query.is_empty() {
                lang(sv, "No matches.", "Inga träffar.")
            } else if tasks {
                lang(sv, "No open tasks.", "Inga öppna uppgifter.")
            } else {
                lang(
                    sv,
                    "Nothing planned for this day.",
                    "Inget planerat för den här dagen.",
                )
            });
        }
        changed
    }

    fn editor(&mut self, ui: &mut Ui, sv: bool) {
        let draft = &mut self.state.draft;
        ui.label(lang(sv, "Title", "Rubrik"));
        let title = wiz_ui::text_edit(ui, &mut draft.title)
            .desired_width(f32::INFINITY)
            .char_limit(180);
        let response = ui.add(title);
        if self.state.focus_field {
            response.request_focus();
            self.state.focus_field = false;
        }
        ui.label(lang(sv, "Location (optional)", "Plats (valfritt)"));
        let place = wiz_ui::text_edit(ui, &mut draft.place)
            .desired_width(f32::INFINITY)
            .char_limit(180);
        ui.add(place);
        if draft.task {
            ui.label(format!(
                "{} · {}",
                lang(sv, "Due", "Förfaller"),
                self.state.day.format("%Y-%m-%d")
            ));
        } else {
            wiz_ui::checkbox(ui, &mut draft.all_day, lang(sv, "All day", "Hela dagen"));
        }
        if !draft.task && !draft.all_day {
            ui.horizontal_wrapped(|ui| {
                ui.label(lang(sv, "From", "Från"));
                ui.add(
                    wiz_ui::text_edit(ui, &mut draft.start)
                        .desired_width(52.)
                        .char_limit(5),
                );
                ui.label(lang(sv, "To", "Till"));
                ui.add(
                    wiz_ui::text_edit(ui, &mut draft.end)
                        .desired_width(52.)
                        .char_limit(5),
                );
            });
        }
        ui.horizontal_wrapped(|ui| {
            ui.label(lang(sv, "Repeat", "Upprepa"));
            for f in [
                Frequency::Once,
                Frequency::Daily,
                Frequency::Weekly,
                Frequency::Monthly,
                Frequency::Yearly,
            ] {
                wiz_ui::radio_value(ui, &mut draft.frequency, f, f.label(sv));
            }
        });
        if draft.frequency != Frequency::Once {
            ui.horizontal_wrapped(|ui| {
                ui.label(lang(sv, "Occurrences", "Tillfällen"));
                ui.add(
                    wiz_ui::text_edit(ui, &mut draft.count)
                        .desired_width(42.)
                        .char_limit(3),
                );
                ui.small(lang(
                    sv,
                    "Including this day · saved separately",
                    "Inklusive denna dag · sparas separat",
                ));
            });
        }
        if let Some(why) = self.state.error {
            ui.colored_label(palette(ui.ctx()).danger, why);
        }
        ui.horizontal_wrapped(|ui| {
            if ui
                .add(Button::primary(Icon::Check, lang(sv, "Save", "Spara")))
                .clicked()
            {
                self.state.error = self.create(sv).err();
            }
            if ui
                .add(Button::quiet(Icon::Close, lang(sv, "Cancel", "Avbryt")))
                .clicked()
            {
                self.state = State::for_day(self.state.day);
                self.state.panel = true;
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeat_editor_shows_in_both_languages() {
        for (width, sv) in [(280., true), (900., false)] {
            let mut agenda = Agenda::default();
            agenda.state.editing = true;
            agenda.state.draft.frequency = Frequency::Weekly;
            let ctx = egui::Context::default();
            wiz_ui::configure_product_local(&ctx, wiz_ui::Product::ShellWiz);
            let output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(width, 1200.),
                    )),
                    ..Default::default()
                },
                |ui| {
                    assert!(!agenda.show(ui, sv));
                },
            );
            let mut found = false;
            for shape in output.shapes {
                if let egui::Shape::Text(t) = shape.shape
                    && !t.galley.text().is_empty()
                {
                    let r = t.visual_bounding_rect();
                    assert!(r.right() <= width + 1., "{width} {} {r:?}", t.galley.text());
                    found |= t.galley.text() == lang(sv, "Occurrences", "Tillfällen");
                }
            }
            assert!(found);
        }
    }

    #[test]
    fn importing_during_edit_preserves_the_draft_day_and_clears_removal() {
        let mut agenda = Agenda::default();
        agenda.state.day = NaiveDate::from_ymd_opt(2028, 6, 15).unwrap();
        agenda.state.editing = true;
        agenda.state.draft.title = "Local draft".into();
        agenda.state.remove = Some(0);
        agenda
            .import("BEGIN:VCALENDAR\nBEGIN:VEVENT\nDTSTART:20280301\nEND:VEVENT\nEND:VCALENDAR")
            .unwrap();
        assert_eq!(agenda.state.remove, None);
        agenda.create(false).unwrap();
        assert_eq!(agenda.events[1].title, "Local draft");
        assert_eq!(
            agenda.events[1].first_day(),
            NaiveDate::from_ymd_opt(2028, 6, 15).unwrap()
        );
    }

    #[test]
    fn both_review_actions_leave_an_open_draft_on_its_day() {
        let mut agenda = Agenda::default();
        let original = NaiveDate::from_ymd_opt(2028, 6, 15).unwrap();
        agenda.state.day = original;
        agenda.state.editing = true;
        agenda.state.draft.title = "Local draft".into();
        agenda.state.draft.place = "Room 9".into();
        let source = "BEGIN:VCALENDAR\nBEGIN:VEVENT\nDTSTART:20280301\nEND:VEVENT\nEND:VCALENDAR";
        agenda.review(source, false).unwrap();
        agenda.cancel_review();
        assert_eq!(agenda.state.day, original);
        assert!(agenda.state.editing);
        agenda.review(source, true).unwrap();
        agenda.confirm_review();
        assert!(agenda.state.editing);
        assert_eq!(agenda.state.day, original);
        assert_eq!(agenda.state.draft.place, "Room 9");
        agenda.create(false).unwrap();
        assert_eq!(agenda.events[1].title, "Local draft");
        assert_eq!(agenda.events[1].first_day(), original);
    }
}
