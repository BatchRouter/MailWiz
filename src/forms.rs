use super::*;
use egui::{CentralPanel, Frame, Margin, ScrollArea, TextEdit, Ui};
use wiz_ui::{fonts, palette};
fn text(ui: &mut Ui, epoch: u64, key: &str, value: &mut String) -> bool {
    let label = ui.label(key);
    ui.add(
        wiz_ui::text_edit(ui, value)
            .id_salt(("compose", epoch, key))
            .desired_width(f32::INFINITY)
            .char_limit(2048),
    )
    .labelled_by(label.id)
    .changed()
}
impl Desk {
    pub(super) fn calendar(&mut self, root: &mut Ui) {
        let sv = self.p.appearance.sv;
        let p = palette(root.ctx());
        CentralPanel::default()
            .frame(Frame::new().fill(p.bg).inner_margin(Margin::same(18)))
            .show_inside(root, |ui| {
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .add_enabled(
                            self.job.is_none() && !self.p.agenda.reviewing(),
                            Button::secondary(Icon::Open, t(sv, "Import .ics", "Importera .ics")),
                        )
                        .clicked()
                        && let Some(path) = rfd::FileDialog::new()
                            .add_filter("iCalendar", &["ics"])
                            .pick_file()
                    {
                        self.open(ui.ctx(), path)
                    }
                    if ui
                        .add_enabled(
                            !self.p.agenda.is_empty()
                                && self.job.is_none()
                                && !self.p.agenda.reviewing(),
                            Button::quiet(Icon::Extract, t(sv, "Export .ics", "Exportera .ics")),
                        )
                        .clicked()
                        && let Some(path) = rfd::FileDialog::new()
                            .add_filter("iCalendar", &["ics"])
                            .set_file_name("MailWiz.ics")
                            .save_file()
                    {
                        let data = self.p.agenda.export();
                        self.job = Some(Job::start(ui.ctx(), "Exporting…", move || {
                            jobs::calendar_export(&path, data)
                        }))
                    }
                    ui.label(t(sv, "Local calendar", "Lokal kalender"));
                });
                ui.add_space(8.);
                let count = self.p.agenda.len();
                let reviewing = self.p.agenda.reviewing();
                self.p.agenda.show(ui, sv);
                if reviewing && !self.p.agenda.reviewing() {
                    self.notice = if self.p.agenda.len() > count {
                        format!(
                            "{} {}",
                            self.p.agenda.len() - count,
                            t(sv, "added to calendar", "tillagda i kalendern")
                        )
                    } else {
                        t(sv, "Calendar unchanged.", "Kalendern är oförändrad.").into()
                    };
                }
                if count != self.p.agenda.len() {
                    self.dirty()
                }
            });
    }
    pub(super) fn compose(&mut self, root: &mut Ui) {
        let p = palette(root.ctx());
        CentralPanel::default()
            .frame(Frame::new().fill(p.panel).inner_margin(Margin::same(22)))
            .show_inside(root, |ui| {
                ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let width = ui.available_width().min(840.);
                        ui.vertical_centered(|ui| {
                            ui.allocate_ui_with_layout(
                                egui::vec2(width, 0.),
                                egui::Layout::top_down(egui::Align::Min),
                                |ui| {
                                    self.compose_content(ui);
                                },
                            );
                        });
                    });
            });
    }
    fn compose_content(&mut self, ui: &mut Ui) {
        let sv = self.p.appearance.sv;
        ui.spacing_mut().item_spacing.y = 7.;
        ui.horizontal(|ui| {
            ui.label(
                fonts::weight(ui.ctx(), t(sv, "New message", "Nytt meddelande"), 680.).size(23.),
            );
            if ui
                .add(Button::quiet(
                    Icon::Back,
                    t(sv, "Back to mail", "Till inkorgen"),
                ))
                .clicked()
            {
                self.go(View::Inbox)
            }
        });
        ui.add_space(8.);
        if self.p.accounts.is_empty() {
            ui.horizontal_wrapped(|ui| {
                ui.label(t(
                    sv,
                    "Connect an account to send this draft.",
                    "Anslut ett konto för att skicka.",
                ));
                if ui
                    .add(Button::secondary(
                        Icon::Plus,
                        t(sv, "Add account", "Lägg till konto"),
                    ))
                    .clicked()
                {
                    self.go(View::Accounts)
                }
            });
        }
        if self.job.is_some() {
            ui.disable()
        }
        if self.p.submission != Submission::Editing {
            self.recovery(ui);
            return;
        }
        let mut edit = false;
        let d = &mut self.p.draft;
        ui.horizontal_wrapped(|ui| {
            ui.label(t(sv, "From", "Från"));
            egui::ComboBox::from_id_salt("sender")
                .selected_text(if d.from.is_empty() {
                    t(sv, "Choose sender", "Välj avsändare")
                } else {
                    &d.from
                })
                .show_ui(ui, |ui| {
                    for a in &self.p.accounts {
                        edit |= ui
                            .selectable_value(&mut d.from, a.email.clone(), &a.email)
                            .changed();
                    }
                });
            if ui
                .add_enabled(
                    d.cc.is_empty() && d.bcc.is_empty(),
                    egui::Button::selectable(
                        self.cc || !d.cc.is_empty() || !d.bcc.is_empty(),
                        "Cc / Bcc",
                    ),
                )
                .on_hover_text(t(
                    sv,
                    "Clear Cc and Bcc to hide these fields",
                    "Töm Cc och Bcc för att dölja fälten",
                ))
                .clicked()
            {
                self.cc = !self.cc;
            }
        });
        edit |= text(
            ui,
            self.draft_epoch,
            t(
                sv,
                "To · separate addresses with commas",
                "Till · separera adresser med komma",
            ),
            &mut d.to,
        );
        if self.cc || !d.cc.is_empty() || !d.bcc.is_empty() {
            edit |= text(ui, self.draft_epoch, "Cc", &mut d.cc);
            edit |= text(ui, self.draft_epoch, "Bcc", &mut d.bcc);
        }
        edit |= text(
            ui,
            self.draft_epoch,
            t(sv, "Subject", "Ämne"),
            &mut d.subject,
        );
        ui.add_space(7.);
        edit |= ui
            .add_sized(
                [
                    ui.available_width(),
                    (ui.ctx().content_rect().height() - 455.).clamp(150., 520.),
                ],
                TextEdit::multiline(&mut d.body)
                    .margin(Margin::same(12))
                    .id_salt(("compose-body", self.draft_epoch))
                    .hint_text(t(sv, "Write a message…", "Skriv ett meddelande…"))
                    .desired_width(f32::INFINITY)
                    .char_limit(500_000),
            )
            .changed();
        if edit {
            self.confirm = Confirm::None;
        }
        ui.add_space(9.);
        let sender = self.p.accounts.iter().find(|a| a.email == d.from).cloned();
        let auth = self.sessions.get(&d.from);
        let mut submit = false;
        let mut discard = false;
        let mut signin = false;
        match self.confirm {
            Confirm::Send => {
                ui.label(format!("{} → {}", d.from, d.to));
                for (name, list) in [("Cc", &d.cc), ("Bcc", &d.bcc)] {
                    if !list.is_empty() {
                        ui.label(format!("{name}: {list}"));
                    }
                }
                ui.label(t(
                    sv,
                    "Submit this message to the mail server now?",
                    "Skicka meddelandet nu?",
                ));
                ui.horizontal(|ui| {
                    submit = ui
                        .add(Button::primary(
                            Icon::Airplane,
                            t(sv, "Send now", "Skicka nu"),
                        ))
                        .clicked();
                    if ui.button(t(sv, "Cancel", "Avbryt")).clicked() {
                        self.confirm = Confirm::None
                    }
                });
            }
            Confirm::Discard => {
                ui.horizontal(|ui| {
                    ui.label(t(sv, "Delete the draft?", "Radera utkastet?"));
                    discard = ui.button(t(sv, "Delete", "Radera")).clicked();
                    if ui.button(t(sv, "Keep", "Behåll")).clicked() {
                        self.confirm = Confirm::None
                    }
                });
            }
            _ => {
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .add_enabled(
                            !d.to.trim().is_empty()
                                && sender.is_some()
                                && auth.is_some()
                                && !self.demo,
                            Button::primary(
                                Icon::Airplane,
                                t(sv, "Review & send", "Granska och skicka"),
                            ),
                        )
                        .clicked()
                    {
                        match d.validate() {
                            Ok(()) => self.confirm = Confirm::Send,
                            Err(e) => self.notice = e,
                        }
                    }
                    if auth.is_none() && sender.is_some() {
                        signin = ui
                            .button(t(sv, "Sign in to send", "Logga in för att skicka"))
                            .clicked();
                    }
                    if ui
                        .add_enabled(
                            !self.p.signature.is_empty(),
                            Button::quiet(Icon::Plus, t(sv, "Signature", "Signatur")),
                        )
                        .clicked()
                    {
                        if d.append_signature(&self.p.signature) {
                            edit = true;
                        } else {
                            self.notice = t(
                                sv,
                                "Signature would exceed the draft limit.",
                                "Signaturen får inte plats i utkastet.",
                            )
                            .into();
                        }
                    }
                    if ui
                        .add(Button::quiet(Icon::Trash, t(sv, "Discard", "Släng")))
                        .clicked()
                    {
                        self.confirm = Confirm::Discard
                    }
                    ui.label(format!(
                        "{} {}",
                        d.body.split_whitespace().count(),
                        t(sv, "words", "ord")
                    ));
                });
            }
        }
        ui.add_space(8.);
        ui.collapsing(t(sv, "Edit signature", "Redigera signatur"), |ui| {
            edit |= ui
                .add(
                    TextEdit::multiline(&mut self.p.signature)
                        .margin(Margin::same(10))
                        .id_salt("compose-signature")
                        .char_limit(3000)
                        .desired_width(f32::INFINITY),
                )
                .changed();
        });
        if submit
            && !self.demo
            && self.job.is_none()
            && let (Some(a), Some(s)) = (sender, auth.cloned())
        {
            self.submit_reviewed(ui.ctx(), a, s);
        }
        if signin {
            self.go(View::Accounts)
        }
        if discard {
            self.reset_draft();
            self.go(View::Inbox);
            edit = true;
        }
        if edit {
            self.dirty()
        }
    }
}
