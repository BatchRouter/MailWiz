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
fn nav(ui: &mut Ui, active: bool, icon: Icon, label: &str, count: usize) -> bool {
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
    let right = if count > 0 { 36. } else { 7. };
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
            rect.shrink2(vec2(right, 0.))
                .union(egui::Rect::from_min_size(rect.min, vec2(40., 35.)))
                .intersect(rect),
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
impl Desk {
    pub(super) fn header(&mut self, root: &mut Ui) {
        let mark = self.mark.clone();
        let sv = self.p.appearance.sv;
        let compact = root.available_width() < 960.;
        let small = root.available_width() < 740.;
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
                    if small {
                        mail = mail.icon_only();
                        cal = cal.icon_only()
                    }
                    if ui.add(mail).clicked() {
                        self.go(View::Inbox)
                    }
                    if ui.add(cal).clicked() {
                        self.go(View::Calendar)
                    }
                });
                bar.trailing(|ui| {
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
                    if !small
                        && ui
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
    pub(super) fn status(&mut self, ui: &mut Ui) {
        let p = palette(ui.ctx());
        let sv = self.p.appearance.sv;
        egui::Panel::bottom("status")
            .exact_size(32.)
            .frame(
                Frame::new()
                    .fill(p.panel)
                    .inner_margin(Margin::symmetric(12, 0)),
            )
            .show_inside(ui, |ui| {
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    let msg = if self.original_profile_failed {
                        "Profile unavailable. Session only. Existing file preserved."
                    } else if self.save_error {
                        "Saving failed. Check free space and retry."
                    } else if let Some(job) = &self.job {
                        ui.spinner();
                        &job.name
                    } else if !self.notice.is_empty() {
                        &self.notice
                    } else if self.demo {
                        t(
                            sv,
                            "Demo mailbox · Sample messages only",
                            "Demo · Endast exempelmeddelanden",
                        )
                    } else if self.path.is_none() {
                        t(
                            sv,
                            "Session only · Changes disappear on close",
                            "Endast denna session",
                        )
                    } else if self.dirty.is_some() {
                        "Saving…"
                    } else {
                        t(
                            sv,
                            "Local mailbox · Protected by Windows",
                            "Lokal brevlåda · Skyddad av Windows",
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
                            if self.save_error || self.original_profile_failed {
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
                            if ui.small_button("Retry").clicked() {
                                self.dirty();
                                self.flush()
                            }
                            if ui.small_button("Quit without saving").clicked() {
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
            ui.add_space(15.);
            ui.separator();
            ui.add_space(12.);
            ui.label(
                fonts::weight(ui.ctx(), t(sv, "Accounts", "Konton"), 600.)
                    .color(p.muted)
                    .size(13.),
            );
            ui.add_space(5.);
            if !self.p.accounts.is_empty()
                && nav(
                    ui,
                    self.account.is_none(),
                    Icon::Grid,
                    t(sv, "Unified inbox", "Alla inkorgar"),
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
                for q in self.p.saved.clone() {
                    if nav(ui, self.query == q, Icon::Search, &q, 0) {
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
        if self
            .selected
            .is_none_or(|i| i >= self.p.mail.len() || !rows.contains(&i) && !self.full)
        {
            self.selected = rows.first().copied()
        }
        if self.selected.is_none() {
            self.full = false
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
            panel.show_inside(ui,|ui|{
 ui.horizontal(|ui|{
 if !wide||!self.p.appearance.sidebar{ui.menu_button(t(sv,"Folders","Mappar"),|ui|{ui.set_width(205.);self.sidebar(ui);});}
 let label=self.folder.label(sv);ui.label(fonts::weight(ui.ctx(),label,680.).size(19.));
 ui.with_layout(Layout::right_to_left(Align::Center),|ui|{
 if ui.add(Button::icon(Icon::Refresh,t(sv,"Check inbox","Hämta e-post"))).clicked(){self.sync(ui.ctx());}
 ui.menu_button(t(sv,"Filter","Filter"),|ui|{
 if ui.checkbox(&mut self.p.appearance.unread_only,t(sv,"Unread only","Endast olästa")).changed(){self.dirty()}
 ui.checkbox(&mut self.attached,t(sv,"Attachments","Bilagor"));
 ui.checkbox(&mut self.oldest,t(sv,"Oldest first","Äldst först"));
 if !self.query.trim().is_empty(){let saved=self.p.saved.contains(&self.query);if ui.button(if saved{"Remove saved search"}else{"Save search"}).clicked(){if saved{self.p.saved.retain(|v|v!=&self.query)}else if self.p.saved.len()<16{self.p.saved.push(self.query.clone())}self.dirty();ui.close();}}
 if ui.button(t(sv,"Clear filters","Rensa filter")).clicked(){self.attached=false;self.oldest=false;self.p.appearance.unread_only=false;self.query.clear();self.dirty();ui.close()}
 ui.separator();ui.label("from:  to:  subject:  tag:\nbefore:  after:  is:unread\nhas:attachment  has:invite");
 });
 });
 });
 ui.add_space(9.);
 let response=ui.add(SearchField::new(&mut self.query,t(sv,"Search mail","Sök e-post")).width(ui.available_width()).shortcut());
 if self.focus_search{response.request_focus();self.focus_search=false}
 if response.changed(){self.confirm=Confirm::None;self.full=false;self.selected=None;rows=self.visible();self.selected=rows.first().copied();}
 ui.add_space(7.);
 if self.attached||self.p.appearance.unread_only||!self.query.is_empty(){ui.label(format!("{} {}",rows.len(),t(sv,"matches","träffar")));}
 if rows.is_empty(){ui.add_space(32.);ui.vertical_centered(|ui|{
 ui.label(t(sv,"No messages here","Inga meddelanden här"));ui.add_space(8.);
 if ui.add(Button::quiet(Icon::Open,t(sv,"Open a file","Öppna fil"))).clicked(){self.choose(ui.ctx())}
 if !split&&ui.add(Button::primary(Icon::Plus,t(sv,"Add account","Lägg till konto"))).clicked(){self.go(View::Accounts)}
 });return}
 let h=if self.p.appearance.compact{50.}else if self.p.appearance.snippet{79.}else{62.};
 ScrollArea::vertical().id_salt("threads").auto_shrink([false,false]).show_rows(ui,h,rows.len(),|ui,range|{
 for idx in range{let i=rows[idx];if self.row(ui,i,h){self.select(i)}}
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
    fn visible(&self) -> Vec<usize> {
        let query = self.query.to_lowercase();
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
                    && r.matches(&query)
            })
            .map(|(i, _)| i)
            .collect::<Vec<_>>();
        if self.oldest {
            rows.reverse()
        }
        rows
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
                format!("{} {}", name, d.subject),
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
        let icon = if m.starred {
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
                if m.starred { p.warning } else { p.muted },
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
            let preview = d
                .body
                .split_whitespace()
                .take(14)
                .collect::<Vec<_>>()
                .join(" ");
            draw(40., 10., 12.5, 400., p.muted, &preview)
        }
        res.clicked()
    }
}
