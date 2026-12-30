use super::*;
use egui::{
    Align, Align2, Color32, Frame, Layout, Margin, RichText, ScrollArea, Sense, Stroke, Ui, vec2,
};
use wiz_ui::{SearchField, fonts, icons, palette};
pub(super) fn date(s: &str, short: bool) -> String {
    if let Ok(d) = chrono::DateTime::parse_from_rfc3339(s) {
        let d = d.with_timezone(&chrono::Local);
        let format = if !short {
            "%Y-%m-%d  %H:%M"
        } else if d.date_naive() == chrono::Local::now().date_naive() {
            "%H:%M"
        } else {
            "%d %b"
        };
        return d.format(format).to_string();
    }
    String::new()
}
pub(super) fn title(d: &sandbox::Letter) -> &str {
    if d.subject.trim().is_empty() {
        "(No subject)"
    } else {
        &d.subject
    }
}
pub(super) fn sender(d: &sandbox::Letter) -> &str {
    let name = d.from.split('<').next().unwrap_or("").trim();
    if name.is_empty() {
        "Unknown sender"
    } else {
        name
    }
}
pub(super) fn avatar(ui: &Ui, name: &str, pos: egui::Pos2, r: f32) {
    let c = [0x92e4d7, 0xaacaff, 0xffcb93, 0xd1bbff, 0xffacb7, 0xc0e693];
    let value = c[name.bytes().map(usize::from).sum::<usize>() % c.len()];
    let color = Color32::from_rgb((value >> 16) as u8, (value >> 8) as u8, value as u8);
    let initials = name
        .split('@')
        .next()
        .unwrap_or("")
        .split_whitespace()
        .take(2)
        .filter_map(|s| s.chars().next())
        .collect::<String>()
        .to_uppercase();
    ui.painter().circle_filled(pos, r, color);
    ui.painter().text(
        pos,
        Align2::CENTER_CENTER,
        initials,
        fonts::font(ui.ctx(), r * 0.76, 680.),
        Color32::from_rgb(27, 39, 51),
    );
}
pub(super) fn nav(ui: &mut Ui, active: bool, icon: Icon, label: &str, count: usize) -> bool {
    let p = palette(ui.ctx());
    let (rect, res) = ui.allocate_exact_size(vec2(ui.available_width(), 35.), Sense::click());
    res.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, active, label)
    });
    if active || res.hovered() || res.has_focus() {
        ui.painter()
            .rect_filled(rect, 7., if active { p.active } else { p.hover });
    }
    let color = if active { p.accent } else { p.text };
    let pos = rect.left_center();
    icons::paint(
        ui.painter(),
        egui::Rect::from_center_size(pos + vec2(18., 0.), vec2(17., 17.)),
        icon,
        color,
        color,
    );
    if res.has_focus() {
        ui.painter().rect_stroke(
            rect,
            7.,
            Stroke::new(1.5_f32, p.accent),
            egui::StrokeKind::Inside,
        );
    }
    let right = if count > 0 {
        14. + 8. * count.to_string().len() as f32
    } else {
        7.
    };
    if count > 0 {
        ui.painter().text(
            rect.right_center() - vec2(11., 0.),
            Align2::RIGHT_CENTER,
            count.to_string(),
            fonts::font(ui.ctx(), 12., 600.),
            color,
        );
    }
    ui.painter()
        .with_clip_rect(
            egui::Rect::from_min_max(rect.min, rect.max - vec2(right, 0.))
                .intersect(ui.clip_rect()),
        )
        .text(
            pos + vec2(35., 0.),
            Align2::LEFT_CENTER,
            label,
            fonts::font(ui.ctx(), 14., if active { 680. } else { 460. }),
            color,
        );
    res.on_hover_text(label).clicked()
}
impl Folder {
    fn label(self, sv: bool) -> &'static str {
        match self {
            Self::Inbox => t(sv, "Inbox", "Inkorg"),
            Self::Starred => t(sv, "Starred", "Stjärnmärkta"),
            Self::Snoozed => t(sv, "Snoozed", "Pausade"),
            Self::Sent => t(sv, "Sent", "Skickat"),
            Self::Archive => t(sv, "Archive", "Arkiv"),
            Self::Trash => t(sv, "Trash", "Papperskorg"),
            Self::All => t(sv, "All mail", "All e-post"),
        }
    }
}
fn list_target(rows: &[usize], current: Option<usize>, key: Key) -> Option<usize> {
    let last = rows.len().checked_sub(1)?;
    let position = current.and_then(|id| rows.iter().position(|&i| i == id));
    match key {
        Key::Home => Some(0),
        Key::End => Some(last),
        Key::ArrowUp => Some(position.map_or(last, |p| p.saturating_sub(1))),
        Key::ArrowDown => Some(position.map_or(0, |p| (p + 1).min(last))),
        _ => None,
    }
}

impl Desk {
    pub(super) fn header(&mut self, root: &mut Ui) {
        let mark = self.mark.clone();
        let sv = self.p.appearance.sv;
        let compact = root.available_width() < 960.;
        let small = root.available_width() < 860.;
        wiz_ui::Header::for_app("MailWiz", Some(&mark))
            .window()
            .show_inside(root, |bar| {
                bar.leading(|ui| {
                    let mut mail = Button::tab(
                        self.view == View::Inbox,
                        Icon::List,
                        t(sv, "Mail", "E-post"),
                    );
                    let mut cal = Button::tab(
                        self.view == View::Calendar,
                        Icon::Calendar,
                        t(sv, "Calendar", "Kalender"),
                    );
                    let mut contacts = Button::tab(
                        self.view == View::People,
                        Icon::Index,
                        t(sv, "People", "Kontakter"),
                    );
                    if small {
                        mail = mail.icon_only();
                        cal = cal.icon_only();
                        contacts = contacts.icon_only();
                    }
                    if ui.add(mail).clicked() {
                        self.go(View::Inbox)
                    }
                    if ui.add(cal).clicked() {
                        self.go(View::Calendar)
                    }
                    if ui.add(contacts).clicked() {
                        self.go(View::People)
                    }
                });
                bar.trailing(|ui| {
                    if !small {
                        self.command_button(ui);
                    }
                    if ui
                        .add(Button::icon(
                            Icon::Settings,
                            t(sv, "Settings", "Inställningar"),
                        ))
                        .clicked()
                    {
                        self.go(View::Appearance)
                    }
                    if ui
                        .add(Button::icon(Icon::Network, t(sv, "Accounts", "Konton")))
                        .clicked()
                    {
                        self.go(View::Accounts)
                    }
                    if ui
                        .add(Button::icon(
                            Icon::Open,
                            t(sv, "Open mail or calendar", "Öppna brev eller kalender"),
                        ))
                        .clicked()
                    {
                        self.choose(ui.ctx())
                    }
                    if self.view != View::Compose {
                        let mut b = Button::primary(Icon::Edit, t(sv, "Compose", "Skriv"));
                        if compact {
                            b = b.icon_only()
                        }
                        if ui.add(b).clicked() {
                            self.go(View::Compose)
                        }
                    }
                });
            });
    }
    // Keep retry instructions visible alongside the running task and its result.
    pub(super) fn file_feedback(&mut self, ui: &mut Ui) {
        if let Some(message) = self.file_notice {
            egui::Panel::bottom("file_feedback").show_inside(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.colored_label(palette(ui.ctx()).warning, message);
                    if ui.small_button("OK").clicked() {
                        self.file_notice = None;
                    }
                });
            });
        }
    }
    pub(super) fn status(&mut self, ui: &mut Ui) {
        self.file_feedback(ui);
        let p = palette(ui.ctx());
        let sv = self.p.appearance.sv;
        egui::Panel::bottom("status")
            .exact_size(if self.original_profile_failed { 56. } else { 32. })
            .frame(
                Frame::new()
                    .fill(p.panel)
                    .inner_margin(Margin::symmetric(12, 0)),
            )
            .show_inside(ui, |ui| {
                if self.original_profile_failed {
                    ui.add_space(3.);
                    ui.colored_label(p.warning, t(
                        sv,
                        "Profile unavailable · Changes will be lost on close · Existing file preserved",
                        "Profilen kan inte öppnas · Ändringar försvinner vid avslut · Filen bevaras",
                    ));
                }
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    let msg = if self.save_error {
                        t(sv, "Saving failed. Check free space and retry.", "Kunde inte spara. Kontrollera ledigt utrymme och försök igen.")
                    } else if let Some(job) = &self.job {
                        ui.spinner();
                        &job.name
                    } else if !self.notice.is_empty() {
                        &self.notice
                    } else if self.demo {
                        t(
                            sv,
                            "Offline demo · Changes disappear on close",
                            "Offlinedemo · Ändringar försvinner vid avslut",
                        )
                    } else if self.original_profile_failed {
                        t(sv, "Session only", "Endast denna session")
                    } else if self.path.is_none() {
                        t(
                            sv,
                            "Session only · Changes disappear on close",
                            "Endast denna session",
                        )
                    } else if self.dirty.is_some() {
                        t(sv, "Saving…", "Sparar…")
                    } else {
                        t(
                            sv,
                            "Local mailbox · Encrypted",
                            "Lokal brevlåda · Krypterad",
                        )
                    };
                    let has_notice = !self.notice.is_empty() || self.save_error;
                    let width = (ui.available_width()
                        - if self.save_error {
                            235.
                        } else if has_notice {
                            64.
                        } else if ui.available_width() > 710. {
                            300.
                        } else {
                            4.
                        })
                    .max(60.);
                    ui.add_sized(
                        [width, 25.],
                        egui::Label::new(RichText::new(msg).size(12.).color(
                            if self.save_error {
                                p.warning
                            } else {
                                p.muted
                            },
                        ))
                        .halign(Align::Min)
                        .truncate(),
                    )
                    .on_hover_text(msg);
                    if self.job.is_none() {
                        if self.save_error {
                            if ui.small_button(t(sv,"Retry","Försök igen")).clicked() {
                                self.dirty();
                                self.flush()
                            }
                            if ui.small_button(t(sv,"Quit without saving","Avsluta utan att spara")).clicked() {
                                self.quit_unsaved = true;
                                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close)
                            }
                        } else if has_notice {
                            if ui.small_button("OK").clicked() {
                                self.notice.clear()
                            }
                        } else if ui.available_width() > 230. {
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.label(
                                    RichText::new(t(
                                        sv,
                                        "Remote images blocked",
                                        "Fjärrbilder blockerade",
                                    ))
                                    .color(p.muted)
                                    .size(12.),
                                );
                                icons::show(ui, Icon::Lock, 14., p.accent);
                            });
                        }
                    }
                });
            });
    }
    fn sidebar(&mut self, ui: &mut Ui) {
        let sv = self.p.appearance.sv;
        let p = palette(ui.ctx());
        ScrollArea::vertical().id_salt("folders").show(ui, |ui| {
            ui.add_space(7.);
            ui.label(fonts::weight(ui.ctx(), t(sv, "Mailboxes", "Brevlådor"), 680.).size(16.));
            ui.add_space(9.);
            ui.spacing_mut().item_spacing.y = 3.;
            for (f, icon) in [
                (Folder::Inbox, Icon::Folder),
                (Folder::Starred, Icon::Pin),
                (Folder::Snoozed, Icon::Alarm),
                (Folder::Sent, Icon::Airplane),
                (Folder::Archive, Icon::Archive),
                (Folder::Trash, Icon::Trash),
                (Folder::All, Icon::List),
            ] {
                let current = now();
                let count = if f == Folder::Inbox {
                    self.p
                        .mail
                        .iter()
                        .filter(|m| {
                            !m.read
                                && f.accepts(m, current)
                                && self.account.as_ref().is_none_or(|a| &m.account == a)
                        })
                        .count()
                } else {
                    0
                };
                if nav(ui, f == self.folder, icon, f.label(sv), count) {
                    self.folder(f)
                }
            }
            if !self.p.draft.empty() && nav(ui, false, Icon::Edit, t(sv, "Draft", "Utkast"), 1) {
                self.go(View::Compose)
            }
            self.smart_folders(ui);
            ui.add_space(15.);
            ui.separator();
            ui.add_space(12.);
            ui.label(
                fonts::weight(ui.ctx(), t(sv, "Accounts", "Konton"), 600.)
                    .color(p.muted)
                    .size(13.),
            );
            ui.add_space(5.);
            if (self.account.is_some() || !self.p.accounts.is_empty())
                && nav(
                    ui,
                    self.account.is_none(),
                    Icon::Grid,
                    t(sv, "All accounts", "Alla konton"),
                    0,
                )
            {
                self.account = None;
                self.folder(Folder::Inbox)
            }
            let accounts = self
                .p
                .accounts
                .iter()
                .map(|a| a.email.clone())
                .collect::<Vec<_>>();
            for name in accounts {
                if nav(
                    ui,
                    self.account.as_ref() == Some(&name),
                    Icon::Network,
                    &name,
                    0,
                ) {
                    self.account = Some(name);
                    self.folder(Folder::Inbox)
                }
            }
            if nav(
                ui,
                self.account.as_deref() == Some(""),
                Icon::Drive,
                t(sv, "On this device", "På den här enheten"),
                0,
            ) {
                self.account = Some(String::new());
                self.folder(Folder::Inbox)
            }
            if nav(
                ui,
                false,
                Icon::Plus,
                t(sv, "Add account", "Lägg till konto"),
                0,
            ) {
                self.go(View::Accounts)
            }
            if !self.p.saved.is_empty() {
                ui.add_space(12.);
                ui.label(t(sv, "Saved searches", "Sparade sökningar"));
                ui.small(t(
                    sv,
                    "Search All mail for the current account selection.",
                    "Sök i All e-post för valda konton.",
                ));
                if self.p.appearance.unread_only {
                    ui.small(t(sv, "Unread only is on.", "Endast olästa är aktivt."));
                }
                for q in self.p.saved.clone() {
                    if nav(
                        ui,
                        self.folder == Folder::All && self.query == q,
                        Icon::Search,
                        &q,
                        0,
                    ) {
                        self.folder(Folder::All);
                        self.query = q;
                    }
                }
            }
        });
    }
    pub(super) fn inbox(&mut self, ui: &mut Ui) {
        let p = palette(ui.ctx());
        let sv = self.p.appearance.sv;
        let wide = ui.available_width() > 1010.;
        if wide && self.p.appearance.sidebar {
            egui::Panel::left("folders")
                .exact_size(194.)
                .frame(
                    Frame::new()
                        .fill(p.panel)
                        .inner_margin(Margin::symmetric(12, 14)),
                )
                .show_inside(ui, |ui| self.sidebar(ui));
        }
        let split = ui.available_width() >= 755. && self.p.appearance.reading_pane;
        let mut rows = self.visible();
        // Keep a just-opened unread message in the reader after marking it read.
        if self
            .selected
            .is_none_or(|i| i >= self.p.mail.len() || !self.full && !rows.contains(&i))
        {
            self.reset_selection(&rows);
        }
        let list = split || !self.full;
        if list {
            let width = if split {
                self.p
                    .appearance
                    .list_width
                    .min(ui.available_width() - 430.)
            } else {
                ui.available_width()
            };
            let panel = egui::Panel::left("messages").exact_size(width).frame(
                Frame::new()
                    .fill(p.bg)
                    .inner_margin(Margin::symmetric(12, 14)),
            );
            panel.show_inside(ui, |ui| {
                let mut refresh_rows = false;
                let was_oldest = self.oldest;
                ui.horizontal(|ui| {
                    if !wide || !self.p.appearance.sidebar {
                        ui.menu_button(t(sv, "Folders", "Mappar"), |ui| {
                            ui.set_width(205.);
                            self.sidebar(ui);
                            refresh_rows = self.selected.is_none();
                        });
                    }
                    let label = self.folder.label(sv);
                    let width = (ui.available_width() - 91.).max(32.);
                    ui.add_sized(
                        [width, 32.],
                        egui::Label::new(fonts::weight(ui.ctx(), label, 680.).size(19.))
                            .truncate()
                            .halign(Align::Min),
                    )
                    .on_hover_text(label);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add(Button::icon(
                                Icon::Refresh,
                                t(sv, "Check inbox", "Hämta e-post"),
                            ))
                            .clicked()
                        {
                            self.sync(ui.ctx());
                        }
                        let filter = Button::tab(
                            self.filtered() || self.oldest,
                            Icon::Filter,
                            t(sv, "Filter and sort", "Filtrera och sortera"),
                        )
                        .icon_only();
                        wiz_ui::button::menu(ui, filter, |ui| {
                            refresh_rows |= self.filters(ui);
                        });
                    });
                });
                ui.add_space(9.);
                let response = ui.add(SearchField::new(
                    &mut self.query,
                    t(sv, "Search mail", "Sök e-post"),
                ));
                if self.focus_search {
                    response.request_focus();
                    self.focus_search = false;
                }
                // A popup can change the folder, account, saved search or filters in this pass.
                if response.changed() || refresh_rows {
                    rows = self.visible();
                    self.reset_selection(&rows);
                } else if was_oldest != self.oldest {
                    // Sorting changes only the list order. Keep the open message and reader state.
                    rows = self.visible();
                }
                ui.add_space(7.);
                if self.filtered() {
                    ui.horizontal_wrapped(|ui| {
                        let count = match (sv, rows.len()) {
                            (true, 1) => "1 träff".to_owned(),
                            (false, 1) => "1 match".to_owned(),
                            (true, n) => format!("{n} träffar"),
                            (false, n) => format!("{n} matches"),
                        };
                        ui.label(RichText::new(count).color(p.muted));
                        if ui
                            .add(Button::quiet(
                                Icon::Close,
                                t(sv, "Clear filters", "Rensa filter"),
                            ))
                            .clicked()
                        {
                            self.clear_filters();
                            rows = self.visible();
                            self.reset_selection(&rows);
                        }
                    });
                }
                if rows.is_empty() {
                    ui.add_space(32.);
                    ui.vertical_centered(|ui| {
                        if self.filtered() {
                            ui.label(t(sv, "No matching messages", "Inga matchande meddelanden"));
                        } else {
                            ui.label(t(sv, "No messages here", "Inga meddelanden här"));
                            if ui
                                .add(Button::quiet(Icon::Open, t(sv, "Open a file", "Öppna fil")))
                                .clicked()
                            {
                                self.choose(ui.ctx())
                            }
                            if !split
                                && ui
                                    .add(Button::primary(
                                        Icon::Plus,
                                        t(sv, "Add account", "Lägg till konto"),
                                    ))
                                    .clicked()
                            {
                                self.go(View::Accounts)
                            }
                        }
                    });
                    return;
                }
                let h = if self.p.appearance.compact {
                    50.
                } else if self.p.appearance.snippet {
                    79.
                } else {
                    62.
                };
                let mut scroll = ScrollArea::vertical()
                    .id_salt("threads")
                    .auto_shrink([false, false]);
                // Do not steal navigation keys from inputs, popups or focused widgets.
                if self.view == View::Inbox
                    && self.confirm == Confirm::None
                    && !ui.ctx().egui_wants_keyboard_input()
                    && !egui::Popup::is_any_open(ui.ctx())
                {
                    let key = ui.input_mut(|input| {
                        [
                            Key::ArrowUp,
                            Key::ArrowDown,
                            Key::Home,
                            Key::End,
                            Key::Enter,
                        ]
                        .into_iter()
                        .find(|&key| input.consume_key(egui::Modifiers::NONE, key))
                    });
                    if key == Some(Key::Enter)
                        && let Some(i) = self.selected
                        && rows.contains(&i)
                    {
                        self.select(i);
                    } else if let Some(pos) = key.and_then(|k| list_target(&rows, self.selected, k))
                    {
                        self.reset_selection(&rows[pos..]);
                        let pitch = h + ui.spacing().item_spacing.y;
                        let center = pos as f32 * pitch + h * 0.5;
                        scroll = scroll
                            .vertical_scroll_offset((center - ui.available_height() / 2.).max(0.));
                    }
                }
                scroll.show_rows(ui, h, rows.len(), |ui, range| {
                    for &i in &rows[range] {
                        if self.row(ui, i, h) {
                            self.select(i)
                        }
                    }
                });
            });
        }
        if split || !list {
            egui::CentralPanel::default()
                .frame(
                    Frame::new()
                        .fill(p.panel)
                        .inner_margin(Margin::symmetric(if wide { 26 } else { 16 }, 15)),
                )
                .show_inside(ui, |ui| {
                    if let Some(i) = self.selected {
                        self.read(ui, i, split)
                    } else if self.filtered() || !self.p.mail.is_empty() {
                        ui.centered_and_justified(|ui| {
                            ui.label(t(sv, "No message selected", "Inget meddelande valt"));
                        });
                    } else {
                        ui.add_space((ui.available_height() * 0.22).max(5.));
                        ui.vertical_centered(|ui| {
                            ui.image((self.mark.id(), vec2(72., 72.)));
                            ui.add_space(16.);
                            ui.label(
                                fonts::weight(
                                    ui.ctx(),
                                    t(sv, "Welcome to MailWiz", "Välkommen till MailWiz"),
                                    680.,
                                )
                                .size(25.),
                            );
                            ui.add_space(7.);
                            ui.label(t(
                                sv,
                                "Read email without loading remote content.",
                                "Läs e-post utan att ladda fjärrinnehåll.",
                            ));
                            ui.add_space(18.);
                            if ui
                                .add(Button::primary(
                                    Icon::Plus,
                                    t(sv, "Add account", "Lägg till konto"),
                                ))
                                .clicked()
                            {
                                self.go(View::Accounts)
                            }
                            if self.p.accounts.is_empty() {
                                self.thunderbird_button(ui);
                            }
                            if ui
                                .add(Button::quiet(
                                    Icon::Open,
                                    t(
                                        sv,
                                        "Open a message or mailbox",
                                        "Öppna ett brev eller en brevlåda",
                                    ),
                                ))
                                .clicked()
                            {
                                self.choose(ui.ctx())
                            }
                        });
                    }
                });
        }
    }
    fn filtered(&self) -> bool {
        self.attached || self.p.appearance.unread_only || !self.query.trim().is_empty()
    }

    fn reset_selection(&mut self, rows: &[usize]) {
        self.confirm = Confirm::None;
        self.search_body = false;
        self.body_query.clear();
        self.full = false;
        self.selected = rows.first().copied();
    }

    fn clear_filters(&mut self) {
        self.attached = false;
        self.oldest = false;
        self.query.clear();
        if self.p.appearance.unread_only {
            self.p.appearance.unread_only = false;
            self.dirty();
        }
    }

    fn filters(&mut self, ui: &mut Ui) -> bool {
        let sv = self.p.appearance.sv;
        ui.set_min_width(195.);
        let mut changed = wiz_ui::checkbox(
            ui,
            &mut self.p.appearance.unread_only,
            t(sv, "Unread only", "Endast olästa"),
        )
        .changed();
        if changed {
            self.dirty();
        }
        changed |= wiz_ui::checkbox(
            ui,
            &mut self.attached,
            t(sv, "With attachments", "Med bilagor"),
        )
        .changed();
        let _ = wiz_ui::checkbox(ui, &mut self.oldest, t(sv, "Oldest first", "Äldst först"));
        changed |= self.organize_filters(ui);
        self.older_control(ui);
        ui.separator();
        if !self.query.trim().is_empty() {
            ui.small(t(
                sv,
                "Only the search text is saved.",
                "Endast söktexten sparas.",
            ));
            let saved = self.p.saved.contains(&self.query);
            let label = if saved {
                t(sv, "Remove saved search", "Ta bort sparad sökning")
            } else {
                t(sv, "Save search", "Spara sökning")
            };
            if ui
                .add_enabled(saved || self.p.saved.len() < 16, egui::Button::new(label))
                .on_disabled_hover_text(t(
                    sv,
                    "Remove a saved search first",
                    "Ta bort en sparad sökning först",
                ))
                .clicked()
            {
                if saved {
                    self.p.saved.retain(|v| v != &self.query)
                } else {
                    self.p.saved.push(self.query.clone())
                }
                self.dirty();
                ui.close();
            }
        }
        if ui.button(t(sv, "Clear filters", "Rensa filter")).clicked() {
            changed |= self.filtered();
            self.clear_filters();
            ui.close();
        }
        ui.separator();
        ui.label(
            "from:  to:  subject:  tag:\nbefore:  after:  is:unread\nhas:attachment  has:invite",
        );
        changed
    }

    pub(super) fn visible(&self) -> Vec<usize> {
        let query = crate::organize::Query::new(&self.query);
        let time = now();
        let mut rows = self
            .p
            .mail
            .iter()
            .enumerate()
            .filter(|(_, r)| {
                self.folder.accepts(r, time)
                    && self.account.as_ref().is_none_or(|a| &r.account == a)
                    && (!self.attached || !r.data.attachments.is_empty())
                    && (!self.p.appearance.unread_only || !r.read)
                    && query.matches(r)
            })
            .map(|(i, _)| i)
            .collect::<Vec<_>>();
        self.sort_by_date(&mut rows);
        self.p.organize.group(&self.p.mail, &mut rows);
        rows
    }

    fn sort_by_date(&self, rows: &mut [usize]) {
        use std::cmp::Ordering;

        // Stable ties retain mailbox order. Undated messages go last in either direction.
        rows.sort_by(|&left, &right| {
            match (self.p.mail[left].timestamp, self.p.mail[right].timestamp) {
                (Some(a), Some(b)) if self.oldest => a.cmp(&b),
                (Some(a), Some(b)) => b.cmp(&a),
                (Some(_), None) => Ordering::Less,
                (None, Some(_)) => Ordering::Greater,
                (None, None) => Ordering::Equal,
            }
        });
    }
    fn row(&self, ui: &mut Ui, i: usize, h: f32) -> bool {
        let p = palette(ui.ctx());
        let m = &self.p.mail[i];
        let d = &m.data;
        let name = if m.sent { &d.to } else { sender(d) };
        let selected = self.selected == Some(i);
        let (r, res) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::click());
        res.widget_info(|| {
            egui::WidgetInfo::selected(
                egui::WidgetType::SelectableLabel,
                true,
                selected,
                format!(
                    "{} · {} · {}",
                    name,
                    title(d),
                    if m.read {
                        t(self.p.appearance.sv, "Read", "Läst")
                    } else {
                        t(self.p.appearance.sv, "Unread", "Oläst")
                    }
                ),
            )
        });
        if selected || res.hovered() {
            ui.painter()
                .rect_filled(r, 8., if selected { p.active } else { p.hover });
        }
        if res.has_focus() {
            ui.painter().rect_stroke(
                r,
                8.,
                Stroke::new(1.5_f32, p.accent),
                egui::StrokeKind::Inside,
            );
        }
        let face = self.p.appearance.avatars && !self.p.appearance.compact && r.width() > 242.;
        if face {
            avatar(ui, name, r.left_top() + vec2(28., 28.), 16.)
        }
        let left = r.left() + if face { 55. } else { 14. };
        let y = r.top() + if self.p.appearance.compact { 13. } else { 18. };
        if !m.read {
            ui.painter()
                .circle_filled(egui::pos2(r.left() + 6., y), 3., p.accent);
        }
        let clip = |w: f32| {
            ui.painter().with_clip_rect(
                egui::Rect::from_min_max(r.min, r.max - vec2(w, 0.)).intersect(ui.clip_rect()),
            )
        };
        let draw = |offset: f32, w: f32, size: f32, weight: f32, color: Color32, text: &str| {
            let rect = egui::Rect::from_min_max(
                egui::pos2(left, y + offset - 10.),
                egui::pos2(r.right() - w, y + offset + 10.),
            );
            let mut job = egui::text::LayoutJob::simple_singleline(
                text.chars().take(160).collect(),
                fonts::font(ui.ctx(), size, weight),
                color,
            );
            job.wrap = egui::text::TextWrapping::truncate_at_width(rect.width().max(10.));
            let g = ui.painter().layout_job(job);
            clip(w).galley(rect.left_center() - vec2(0., g.size().y / 2.), g, color);
        };
        draw(0., 63., 14., if m.read { 560. } else { 740. }, p.text, name);
        ui.painter().text(
            egui::pos2(r.right() - 10., y),
            Align2::RIGHT_CENTER,
            date(&d.date, true),
            fonts::font(ui.ctx(), 11.5, 460.),
            if m.read { p.muted } else { p.accent },
        );
        let icon = if m.follow_up > 0 {
            Some(Icon::Alarm)
        } else if m.starred {
            Some(Icon::Pin)
        } else if !d.calendar.is_empty() {
            Some(Icon::Calendar)
        } else if !d.attachments.is_empty() {
            Some(Icon::File)
        } else {
            None
        };
        if let Some(ic) = icon {
            icons::paint(
                ui.painter(),
                egui::Rect::from_center_size(egui::pos2(r.right() - 17., y + 20.), vec2(14., 14.)),
                ic,
                if m.starred || (m.follow_up > 0 && m.follow_up <= now()) {
                    p.warning
                } else {
                    p.muted
                },
                p.accent,
            )
        }
        draw(
            20.,
            if icon.is_some() { 32. } else { 10. },
            13.5,
            if m.read { 450. } else { 640. },
            p.text,
            title(d),
        );
        if h > 68. {
            let preview = d.body[..d.body.floor_char_boundary(320)]
                .split_whitespace()
                .take(14)
                .collect::<Vec<_>>()
                .join(" ");
            draw(40., 10., 12.5, 400., p.muted, &preview)
        }
        if res.clicked() {
            res.surrender_focus();
            true
        } else {
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn list_keys_follow_filtered_order_and_stop_at_edges() {
        let rows = [81, 3, 44];
        assert_eq!(list_target(&rows, Some(3), Key::Home), Some(0));
        assert_eq!(list_target(&rows, Some(3), Key::End), Some(2));
        assert_eq!(list_target(&rows, Some(81), Key::ArrowUp), Some(0));
        assert_eq!(list_target(&rows, Some(81), Key::ArrowDown), Some(1));
        assert_eq!(list_target(&rows, Some(44), Key::ArrowDown), Some(2));
        assert_eq!(list_target(&rows, Some(5), Key::ArrowUp), Some(2));
        assert_eq!(list_target(&[], None, Key::End), None);
    }

    #[test]
    fn mailbox_has_visible_search_and_readable_subjects_across_layouts() {
        for (width, height) in [(610., 440.), (855., 540.), (1015., 680.), (1230., 770.)] {
            for sv in [false, true] {
                let ctx = egui::Context::default();
                let mut desk = Desk::fixture(&ctx, View::Inbox);
                desk.p.appearance.sv = sv;
                let sample = desk.p.mail[0].data.subject.clone();
                let frame = |desk: &mut Desk| {
                    ctx.run_ui(
                        egui::RawInput {
                            screen_rect: Some(egui::Rect::from_min_size(
                                egui::Pos2::ZERO,
                                vec2(width, height),
                            )),
                            ..Default::default()
                        },
                        |root| {
                            desk.header(root);
                            desk.status(root);
                            desk.inbox(root);
                            assert!(
                                root.min_rect().width() <= width + 1.,
                                "{width}, {sv}, {:?}",
                                root.min_rect()
                            );
                        },
                    )
                };
                frame(&mut desk);
                let out = frame(&mut desk);
                let labels = out
                    .shapes
                    .iter()
                    .filter_map(|s| match &s.shape {
                        egui::Shape::Text(txt)
                            if txt.visual_bounding_rect().intersects(s.clip_rect) =>
                        {
                            Some(txt.galley.text())
                        }
                        _ => None,
                    })
                    .collect::<Vec<_>>()
                    .join(" ");
                assert!(labels.contains(&sample), "{width}, {sv}, {labels}");
                assert!(
                    labels.contains(t(sv, "Search mail", "Sök e-post")),
                    "{width}, {sv}, {labels}"
                );
            }
        }
    }

    #[test]
    fn date_order_uses_instants_across_accounts_and_keeps_undated_mail_last() {
        let ctx = egui::Context::default();
        let mut desk = Desk::fixture(&ctx, View::Inbox);
        desk.p.mail = [
            ("", "bad date"),
            ("work@example.invalid", "2026-03-02T10:00:00+02:00"),
            ("home@example.invalid", "2026-03-02T08:30:00Z"),
            ("", ""),
            ("", "2026-03-02T08:00:00Z"),
            ("work@example.invalid", "2026-03-01T22:00:00-03:00"),
        ]
        .into_iter()
        .map(|(account, date)| {
            Item::new(
                sandbox::Letter {
                    date: date.into(),
                    ..Default::default()
                },
                account,
            )
        })
        .collect();
        let mut rows = desk.visible();
        assert_eq!(rows, [2, 1, 4, 5, 0, 3]);
        desk.select(2);
        desk.oldest = true;
        desk.sort_by_date(&mut rows);
        assert_eq!(rows, [5, 1, 4, 2, 0, 3]);
        assert_eq!(desk.visible(), rows);
        assert_eq!(desk.selected, Some(2));
        assert!(desk.full);
        desk.account = Some("work@example.invalid".into());
        assert_eq!(desk.visible(), [5, 1]);
    }

    #[test]
    fn filtering_resets_the_reader_and_cancels_pending_delete() {
        let ctx = egui::Context::default();
        let mut desk = Desk::fixture(&ctx, View::Inbox);
        desk.select(0);
        desk.confirm = Confirm::Delete(desk.p.mail[0].key.clone());
        desk.search_body = true;
        desk.body_query = "old".into();
        desk.query = "is:unread".into();
        let rows = desk.visible();
        assert_eq!(rows, [1, 2, 4]);
        desk.reset_selection(&rows);
        assert_eq!(desk.selected, Some(1));
        assert!(!desk.full && !desk.search_body && desk.body_query.is_empty());
        assert!(desk.confirm == Confirm::None);
        desk.p.appearance.unread_only = true;
        desk.select(1);
        assert!(desk.full && desk.selected == Some(1));
        assert_eq!(desk.visible(), [2, 4]);
        desk.attached = true;
        desk.query = "-has:attachment".into();
        assert!(desk.visible().is_empty());
        desk.clear_filters();
        assert!(!desk.filtered());
        assert_eq!(desk.visible().len(), desk.p.mail.len());
        assert!(desk.dirty.is_some());
    }
}
