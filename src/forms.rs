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

/// Replace only an incomplete final token. Never rewrite a completed mailbox,
/// add a duplicate or let a stored display name become a delivery address.
fn completed(value: &str, email: &str) -> Option<String> {
    let (prefix, token) = value.rsplit_once(',').unwrap_or(("", value));
    if mailwiz_delivery::validate_mailbox(email).is_err()
        || email.contains([',', ';'])
        || mailwiz_delivery::validate_mailbox(token.trim()).is_ok()
        || prefix
            .split(',')
            .any(|s| s.trim().eq_ignore_ascii_case(email))
    {
        return None;
    }
    let next = if value.contains(',') {
        format!("{prefix}, {email}")
    } else {
        email.to_owned()
    };
    (next.chars().count() <= Draft::RECIPIENT_LIMIT).then_some(next)
}

fn recipient(
    ui: &mut Ui,
    epoch: u64,
    key: &str,
    value: &mut String,
    book: &people::Book,
    sv: bool,
) -> bool {
    let label = ui.label(key);
    let response = ui
        .add(
            wiz_ui::text_edit(ui, value)
                .id_salt(("compose", epoch, key))
                .desired_width(f32::INFINITY)
                // Keep one extra character so an oversized paste cannot
                // silently turn into a different, deliverable address.
                .char_limit(Draft::RECIPIENT_LIMIT + 1),
        )
        .labelled_by(label.id);
    let mut changed = response.changed();
    let popup = egui::Popup::from_response(&response);
    let id = egui::Popup::default_response_id(&response);
    if value.chars().count() > Draft::RECIPIENT_LIMIT {
        egui::Popup::close_id(ui.ctx(), id);
        ui.label(t(
            sv,
            "Too long. Check the last address and use up to 2,048 characters.",
            "För långt. Kontrollera sista adressen och använd högst 2 048 tecken.",
        ));
        return changed;
    }
    let active = changed || response.clicked() || response.gained_focus();
    if !ui.is_enabled() || (!active && !egui::Popup::is_id_open(ui.ctx(), id)) {
        return changed;
    }
    let term = value.rsplit(',').next().unwrap_or("").trim();
    let candidates: Vec<_> = book
        .matches(term)
        .into_iter()
        .filter_map(|c| completed(value, &c.email).map(|replacement| (c, replacement)))
        .take(4)
        .collect();
    if candidates.is_empty() {
        egui::Popup::close_id(ui.ctx(), id);
        return changed;
    }
    // A pointer press can focus the text box a frame before its click.
    // Do not let the release of that same click dismiss the suggestions.
    popup
        .close_behavior(if response.clicked() {
            egui::PopupCloseBehavior::IgnoreClicks
        } else {
            egui::PopupCloseBehavior::CloseOnClick
        })
        .open_memory(active.then_some(egui::SetOpenCommand::Bool(true)))
        .show(|ui| {
            ui.set_width((response.rect.width() - 24.).clamp(170., 465.));
            ui.small(t(sv, "From People", "Från Kontakter"));
            for (c, replacement) in candidates {
                let name = if c.name.is_empty() {
                    c.email.clone()
                } else {
                    format!("{}  ·  {}", c.name, c.email)
                };
                if ui
                    .add(egui::Button::new(name).wrap().frame(false))
                    .clicked()
                {
                    *value = replacement;
                    changed = true;
                    ui.close();
                }
            }
        });
    changed
}

fn send_label(sv: bool, delay: u8) -> String {
    if delay == 0 {
        t(sv, "Send now", "Skicka nu").to_owned()
    } else {
        format!("{} {delay} s", t(sv, "Send in", "Skicka om"))
    }
}

/// Resolve one unambiguous wall time. During a daylight-saving transition
/// a local minute may be missing, or may refer to two different instants.
fn resolve_time<T: chrono::TimeZone>(
    value: &str,
    zone: &T,
) -> Option<chrono::DateTime<chrono::Utc>> {
    let local = chrono::NaiveDateTime::parse_from_str(value.trim(), "%Y-%m-%d %H:%M").ok()?;
    zone.from_local_datetime(&local)
        .single()
        .map(|d| d.to_utc())
}

#[derive(Clone, Default)]
struct TimeEditor {
    input: String,
    editing: bool,
}

impl TimeEditor {
    fn choose(&mut self, when: chrono::DateTime<chrono::Utc>) {
        self.input = when
            .with_timezone(&chrono::Local)
            .format("%Y-%m-%d %H:%M")
            .to_string();
        self.editing = false;
    }
}

fn schedule_controls(
    ui: &mut Ui,
    sv: bool,
    epoch: u64,
    schedule: &mut Option<chrono::DateTime<chrono::Utc>>,
    undo_seconds: u8,
) -> (bool, bool) {
    let previous = *schedule;
    let now = chrono::Utc::now();
    let id = egui::Id::new(("delivery-time", epoch));
    let mut editor = ui
        .data_mut(|d| d.get_temp::<TimeEditor>(id))
        .unwrap_or_else(|| {
            let mut editor = TimeEditor::default();
            editor.choose(schedule.unwrap_or(now + chrono::Duration::hours(1)));
            editor
        });
    ui.collapsing(t(sv, "Send later", "Skicka senare"), |ui| {
        ui.small(t(sv,
            "Keep Compose open and your computer awake. Leaving this view or closing the app cancels delivery.",
            "Låt skrivvyn vara öppen och håll datorn vaken. Om du byter vy eller avslutar avbryts sändningen."
        ));
        ui.horizontal_wrapped(|ui| {
            for (minutes, label) in [
                (15,t(sv,"In 15 min","Om 15 min")),
                (60,t(sv,"In 1 hour","Om 1 timme")),
                (1440,t(sv,"In 24 hours","Om 24 timmar"))
            ] {
                if ui.button(label).clicked() {
                    let when = now + chrono::Duration::minutes(minutes);
                    *schedule = Some(when);
                    editor.choose(when);
                }
            }
        });
        let response = ui.label(t(sv,"Local time · YYYY-MM-DD HH:MM", "Lokal tid · ÅÅÅÅ-MM-DD TT:MM"));
        ui.horizontal_wrapped(|ui| {
            editor.editing |= ui.add(wiz_ui::text_edit(ui,&mut editor.input)
                .id_salt(id)
                .desired_width(176.)
                .char_limit(16))
                .labelled_by(response.id).changed();
            let custom = resolve_time(&editor.input, &chrono::Local)
                .filter(|target|submission::schedule_delay(*target, now, undo_seconds).is_some());
            if ui.add_enabled(custom.is_some(),Button::quiet(Icon::Check,t(sv,"Set time","Välj tid"))).clicked() {
                *schedule = custom;
                editor.editing=false;
            }
            if custom.is_none() {
                ui.label(t(sv,
                    "Choose a unique future time within seven days.",
                    "Välj en entydig tid inom sju dagar."
                ));
            }
        });
    });
    if editor.editing || schedule.is_some() {
        ui.horizontal_wrapped(|ui| {
            if editor.editing {
                ui.label(t(
                    sv,
                    "Set or clear the time to continue.",
                    "Välj eller ta bort tid för att fortsätta.",
                ));
            } else if let Some(target) = *schedule {
                ui.label(format!(
                    "{} · {}",
                    t(sv, "Send at", "Skicka"),
                    submission::local_time(target)
                ));
            }
            if ui
                .add(Button::quiet(
                    Icon::Back,
                    t(sv, "Clear time", "Ta bort tid"),
                ))
                .clicked()
            {
                *schedule = None;
                editor.editing = false;
            }
        });
    }
    let editing = editor.editing;
    ui.data_mut(|d| d.insert_temp(id, editor));
    (previous != *schedule, editing)
}

/// Bound preview layout independently of the size of the editable message.
fn formatted_preview(ui: &mut Ui, sv: bool, body: &str) {
    use mailwiz_delivery::outgoing::{Style, spans};
    let text: String = body.chars().take(4096).collect();
    let mut job = egui::text::LayoutJob::default();
    let mut add = |style: Style, text: &str| {
        let font = egui::TextStyle::Body.resolve(ui.style());
        let font_id = match style {
            Style::Title => egui::TextStyle::Heading.resolve(ui.style()),
            Style::Bold => egui::TextStyle::Button.resolve(ui.style()),
            _ => font,
        };
        let format = egui::TextFormat {
            font_id,
            color: match style {
                Style::Title | Style::Bold => palette(ui.ctx()).accent,
                Style::Quote => palette(ui.ctx()).muted,
                _ => palette(ui.ctx()).text,
            },
            italics: matches!(style, Style::Italic | Style::Quote),
            ..Default::default()
        };
        if style == Style::Bullet {
            job.append("• ", 0., format.clone());
        }
        if style == Style::Quote {
            job.append("│ ", 0., format.clone());
        }
        job.append(text, 0., format);
    };
    for line in text.lines() {
        spans(line, &mut add);
        add(Style::Text, "\n");
    }
    ui.label(job);
    if text.len() < body.len() {
        ui.small(t(
            sv,
            "Preview shows the first 4,096 characters.",
            "Förhandsvisningen visar de första 4 096 tecknen.",
        ));
    }
}

fn signature_option(
    ui: &mut Ui,
    sv: bool,
    from: &str,
    base: &mut String,
    overrides: &mut std::collections::BTreeMap<String, String>,
) -> bool {
    let mut custom = overrides.contains_key(from);
    let mut changed = false;
    if !from.is_empty()
        && wiz_ui::checkbox(
            ui,
            &mut custom,
            t(
                sv,
                "Separate signature for this sender",
                "Egen signatur för denna avsändare",
            ),
        )
        .changed()
    {
        if custom {
            overrides.insert(from.to_owned(), base.clone());
        } else {
            overrides.remove(from);
        }
        changed = true;
    }
    let label = if custom {
        ui.label(format!("{} · {from}", t(sv, "Signature", "Signatur")))
    } else {
        ui.label(t(sv, "Default signature", "Standardsignatur"))
    };
    let signature = overrides.get_mut(from).unwrap_or(base);
    // Keep undo history isolated when switching sender or signature scope.
    changed |= ui
        .add(
            TextEdit::multiline(signature)
                .margin(Margin::same(10))
                .id_salt(("compose-signature", custom.then_some(from)))
                .char_limit(3000)
                .desired_rows(3)
                .desired_width(f32::INFINITY),
        )
        .labelled_by(label.id)
        .changed();
    changed
}

fn sending_options(ui: &mut Ui, sv: bool, seconds: &mut u8) -> bool {
    let before = *seconds;
    ui.label(t(sv, "Undo send", "Ångra skickande"));
    ui.horizontal_wrapped(|ui| {
        for (n, label) in [
            (0, t(sv, "Off", "Av")),
            (5, "5 s"),
            (10, "10 s"),
            (20, "20 s"),
            (30, "30 s"),
        ] {
            wiz_ui::radio_value(ui, seconds, n, label);
        }
    });
    ui.small(t(
        sv,
        "Time to cancel after you confirm. Sending starts when the timer ends.",
        "Tid att ångra efter bekräftelse. Meddelandet skickas när tiden är ute.",
    ));
    ui.add_space(6.);
    before != *seconds
}

fn outgoing_files(ui: &mut Ui, d: &Draft, sv: bool, review: bool) -> Option<usize> {
    if d.files.is_empty() {
        return None;
    }
    let mut remove = None;
    let total = d
        .files
        .iter()
        .map(|f| f.size())
        .sum::<usize>()
        .div_ceil(1024);
    let title = t(sv, "Attachments", "Bilagor");
    ui.label(format!(
        "{title} · {}/8 · {total} / 8192 KiB",
        d.files.len()
    ));
    for (i, file) in d.files.iter().enumerate() {
        ui.horizontal(|ui| {
            if review {
                wiz_ui::icons::show(ui, Icon::File, 17., palette(ui.ctx()).accent);
            } else if ui
                .add(Button::quiet(Icon::Close, t(sv, "Remove", "Ta bort")))
                .clicked()
            {
                remove = Some(i);
            }
            ui.add(egui::Label::new(format!("{} · {} B", file.name(), file.size())).wrap());
        });
    }
    remove
}

impl Desk {
    pub(super) fn calendar(&mut self, root: &mut Ui) {
        let sv = self.p.appearance.sv;
        let p = palette(root.ctx());
        CentralPanel::default()
            .frame(Frame::new().fill(p.bg).inner_margin(Margin::same(12)))
            .show_inside(root, |ui| {
                let count = self.p.agenda.len();
                let reviewing = self.p.agenda.reviewing();
                let ready = self.job.is_none();
                let (mut import, mut export, mut sync) = (false, false, false);
                if self.p.agenda.show_with_files(ui, sv, |ui| {
                    import = ui
                        .add_enabled(
                            ready,
                            Button::icon(
                                Icon::Open,
                                t(sv, "Import calendar", "Importera kalender"),
                            ),
                        )
                        .clicked();
                    export = ui
                        .add_enabled(
                            ready && count > 0,
                            Button::icon(Icon::Extract, t(sv, "Export .ics", "Exportera .ics")),
                        )
                        .clicked();
                    let action = Button::secondary(Icon::Refresh, t(sv, "Sync", "Synka"));
                    sync = ui
                        .add_enabled(
                            ready,
                            if ui.max_rect().width() < 950. {
                                action.icon_only()
                            } else {
                                action
                            },
                        )
                        .clicked();
                }) {
                    self.dirty();
                }
                if import
                    && let Some(path) = rfd::FileDialog::new()
                        .add_filter(t(sv, "Calendar", "Kalender"), crate::calendar_sync::FORMATS)
                        .pick_file()
                {
                    self.open(ui.ctx(), path)
                }
                if export
                    && let Some(path) = rfd::FileDialog::new()
                        .add_filter("iCalendar", &["ics"])
                        .set_file_name("MailWiz.ics")
                        .save_file()
                {
                    let data = self.p.agenda.export();
                    self.job = Some(Job::start(
                        ui.ctx(),
                        t(sv, "Exporting…", "Exporterar…"),
                        move || jobs::calendar_export(&path, data),
                    ))
                }
                if sync {
                    self.calendar_dialog = Some(Default::default());
                }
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
        edit |= recipient(
            ui,
            self.draft_epoch,
            t(
                sv,
                "To · type a name or separate addresses with commas",
                "Till · skriv ett namn eller separera adresser med komma",
            ),
            &mut d.to,
            &self.p.book,
            sv,
        );
        if self.cc || !d.cc.is_empty() || !d.bcc.is_empty() {
            edit |= recipient(ui, self.draft_epoch, "Cc", &mut d.cc, &self.p.book, sv);
            edit |= recipient(ui, self.draft_epoch, "Bcc", &mut d.bcc, &self.p.book, sv);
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
                    (ui.ctx().content_rect().height() - 555.).clamp(150., 520.),
                ],
                TextEdit::multiline(&mut d.body)
                    .margin(Margin::same(12))
                    .id_salt(("compose-body", self.draft_epoch))
                    .hint_text(t(sv, "Write a message…", "Skriv ett meddelande…"))
                    .desired_width(f32::INFINITY)
                    .char_limit(500_000),
            )
            .changed();
        ui.horizontal_wrapped(|ui| {
            edit |= wiz_ui::checkbox(ui, &mut d.formatted, t(sv, "Format text", "Formatera text"))
                .changed();
            if d.formatted {
                ui.small(t(
                    sv,
                    "**bold** · _italic_ · # Heading · - Bullet · > Quote",
                    "**fet** · _kursiv_ · # Rubrik · - Punkt · > Citat",
                ));
            }
        });
        if d.formatted {
            ui.collapsing(
                t(sv, "Formatting preview", "Förhandsvisa formatering"),
                |ui| formatted_preview(ui, sv, &d.body),
            );
        }
        let mut time_editing = false;
        if self.confirm == Confirm::None {
            let (time_changed, editing_time) = schedule_controls(
                ui,
                sv,
                self.draft_epoch,
                &mut self.schedule_time,
                self.p.undo_seconds,
            );
            edit |= time_changed;
            time_editing = editing_time;
        }
        if edit {
            self.confirm = Confirm::None;
        }
        ui.add_space(9.);
        let sender = self.p.accounts.iter().find(|a| a.email == d.from).cloned();
        let auth = self.sessions.get(&d.from);
        let mut attach = false;
        let allow_id = ui.make_persistent_id(("session-send", self.draft_epoch));
        let mut allow_session = false;
        let mut submit = false;
        let mut discard = false;
        let mut signin = false;
        match self.confirm {
            Confirm::Send => {
                ui.label(fonts::weight(
                    ui.ctx(),
                    t(sv, "Review message", "Granska meddelandet"),
                    650.,
                ));
                ui.add(egui::Label::new(format!("{} → {}", d.from, d.to)).wrap());
                for (name, list) in [("Cc", &d.cc), ("Bcc", &d.bcc)] {
                    if !list.is_empty() {
                        ui.add(egui::Label::new(format!("{name}: {list}")).wrap());
                    }
                }
                let _ = outgoing_files(ui, d, sv, true);
                if d.formatted {
                    ui.label(t(
                        sv,
                        "Formatted message with a plain-text copy",
                        "Formaterat meddelande med en kopia i klartext",
                    ));
                    formatted_preview(ui, sv, &d.body);
                }
                let temporary = self.path.is_none() && !self.demo;
                if temporary {
                    ui.label(egui::RichText::new(t(sv,
                        "Session only. Closing loses the draft and delivery record. If interrupted, check your provider before trying again.",
                        "Endast denna session. Om du stänger försvinner utkast och leveransstatus. Kontrollera hos din leverantör efter avbrott."
                    )).color(palette(ui.ctx()).warning));
                    allow_session = ui
                        .data_mut(|data| data.get_temp::<bool>(allow_id))
                        .unwrap_or(false);
                    if wiz_ui::checkbox(
                        ui,
                        &mut allow_session,
                        t(
                            sv,
                            "Allow this message without recovery",
                            "Tillåt detta meddelande utan återställning",
                        ),
                    )
                    .changed()
                    {
                        ui.data_mut(|data| data.insert_temp(allow_id, allow_session));
                    }
                }
                let label = if let Some(target) = self.schedule_time {
                    ui.label(format!(
                        "{} · {}",
                        t(sv, "Local time", "Lokal tid"),
                        submission::local_time(target)
                    ));
                    ui.small(t(sv,
                        "Keep Compose open and stay signed in. Leaving cancels the schedule. You can undo until this time.",
                        "Stanna kvar här och förbli inloggad. Om du byter vy avbryts schemat. Du kan ångra fram till angiven tid."
                    ));
                    t(sv, "Confirm schedule", "Bekräfta tid").to_owned()
                } else {
                    send_label(sv, self.p.undo_seconds)
                };
                ui.horizontal_wrapped(|ui| {
                    submit = ui
                        .add_enabled(
                            !self.demo
                                && sender.is_some()
                                && auth.is_some()
                                && (!temporary || allow_session),
                            Button::primary(Icon::Airplane, &label),
                        )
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
                if let Some(i) = outgoing_files(ui, d, sv, false) {
                    d.files.remove(i);
                    edit = true;
                }
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .add_enabled(
                            !time_editing
                                && !d.to.trim().is_empty()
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
                            Ok(()) => {
                                ui.data_mut(|data| data.remove::<bool>(allow_id));
                                self.confirm = Confirm::Send;
                            }
                            Err(e) => self.notice = e,
                        }
                    }
                    if auth.is_none() && sender.is_some() {
                        signin = ui
                            .button(t(sv, "Sign in to send", "Logga in för att skicka"))
                            .clicked();
                    }
                    attach = ui
                        .add_enabled(
                            !self.demo && d.files.len() < 8,
                            Button::quiet(Icon::File, t(sv, "Attach file", "Bifoga fil")),
                        )
                        .on_hover_text(t(
                            sv,
                            "Up to 8 files · 8 MiB total",
                            "Högst 8 filer · 8 MiB totalt",
                        ))
                        .on_disabled_hover_text(if self.demo {
                            t(
                                sv,
                                "Open MailWiz outside the demo to attach a file.",
                                "Starta MailWiz utanför demoläget för att bifoga en fil.",
                            )
                        } else {
                            t(sv, "Remove a file first.", "Ta bort en fil först.")
                        })
                        .clicked();
                    let signature = self
                        .p
                        .signature_by_sender
                        .get(&d.from)
                        .unwrap_or(&self.p.signature);
                    if ui
                        .add_enabled(
                            !signature.trim().is_empty(),
                            Button::quiet(Icon::Plus, t(sv, "Signature", "Signatur")),
                        )
                        .clicked()
                    {
                        if d.append_signature(signature) {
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
        ui.collapsing(t(sv, "Sending options", "Sändningsalternativ"), |ui| {
            edit |= sending_options(ui, sv, &mut self.p.undo_seconds);
            edit |= signature_option(
                ui,
                sv,
                &d.from,
                &mut self.p.signature,
                &mut self.p.signature_by_sender,
            );
        });
        if edit {
            self.confirm = Confirm::None;
            self.dirty();
            return;
        }
        if attach && !self.demo && self.job.is_none() {
            self.confirm = Confirm::None;
            if let Some(path) = rfd::FileDialog::new().pick_file() {
                self.attach_file(ui.ctx(), path);
            }
            return;
        }
        if submit
            && !self.demo
            && self.job.is_none()
            && let (Some(a), Some(s)) = (sender, auth.cloned())
        {
            ui.data_mut(|data| data.remove::<bool>(allow_id));
            self.submit_reviewed(ui.ctx(), a, s, allow_session);
        }
        if signin {
            self.go(View::Accounts)
        }
        if discard {
            self.reset_draft();
            self.go(View::Inbox);
            self.dirty()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mailwiz_delivery::OutgoingFile;

    #[test]
    fn choosing_a_saved_contact_by_pointer_replaces_only_the_search_term() {
        let ctx = egui::Context::default();
        let book = people::Book::demo();
        let mut value = String::from("first@example.org, mir");
        let mut frame = |events| {
            ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(440., 300.),
                    )),
                    events,
                    ..Default::default()
                },
                |root| {
                    CentralPanel::default().show_inside(root, |ui| {
                        recipient(ui, 0, "To", &mut value, &book, false);
                    });
                },
            )
        };
        let locate = |out: egui::FullOutput, target: &str| {
            out.shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Text(txt) if txt.galley.text().contains(target) => {
                        Some(txt.pos + txt.galley.size() / 2.)
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("Missing {target}"))
        };
        for target in ["first@example.org", "mira@example.org"] {
            frame(vec![]);
            let pos = locate(frame(vec![]), target);
            for pressed in [true, false] {
                frame(vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        pressed,
                        button: egui::PointerButton::Primary,
                        modifiers: egui::Modifiers::NONE,
                    },
                ]);
            }
        }
        assert_eq!(value, "first@example.org, mira@example.org");
    }

    #[test]
    fn completion_preserves_committed_recipients_and_limits() {
        let email = "mira@example.org";
        assert_eq!(completed("mi", email).as_deref(), Some(email));
        assert_eq!(
            completed("a@example.org, mi", email).as_deref(),
            Some("a@example.org, mira@example.org")
        );
        for v in [
            "a@example.org",
            "MIRA@example.org, mi",
            "a@example.org, b@example.org",
        ] {
            assert!(completed(v, email).is_none());
        }
        assert!(completed("mi", "mira@example.org,b@example.org").is_none());
        assert!(completed(&format!("{}, mi", "x".repeat(2040)), email).is_none());
    }
    #[test]
    fn narrow_delivery_picker_can_set_and_clear_a_time_in_both_languages() {
        for sv in [false, true] {
            let ctx = egui::Context::default();
            wiz_ui::configure_product_local(&ctx, wiz_ui::Product::ShellWiz);
            ctx.global_style_mut(|s| s.animation_time = 0.);
            let mut selected = None;
            let mut frame = |events| {
                ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(342., 760.),
                        )),
                        events,
                        ..Default::default()
                    },
                    |root| {
                        egui::CentralPanel::default().show_inside(root, |ui| {
                            schedule_controls(ui, sv, 0, &mut selected, 10);
                        });
                    },
                )
            };
            for label in [
                t(sv, "Send later", "Skicka senare"),
                t(sv, "In 1 hour", "Om 1 timme"),
                t(sv, "Clear time", "Ta bort tid"),
            ] {
                frame(vec![]);
                let point = frame(vec![])
                    .shapes
                    .iter()
                    .find_map(|s| match &s.shape {
                        egui::Shape::Text(txt) if txt.galley.text() == label => {
                            Some(txt.pos + txt.galley.size() / 2.)
                        }
                        _ => None,
                    })
                    .unwrap_or_else(|| panic!("Missing delivery choice {label}"));
                for pressed in [true, false] {
                    frame(vec![
                        egui::Event::PointerMoved(point),
                        egui::Event::PointerButton {
                            pos: point,
                            pressed,
                            button: egui::PointerButton::Primary,
                            modifiers: egui::Modifiers::NONE,
                        },
                    ]);
                }
            }
            assert!(selected.is_none());
        }
    }

    #[test]
    fn preview_treats_html_as_text_and_warns_when_truncated() {
        let ctx = egui::Context::default();
        wiz_ui::configure_product_local(&ctx, wiz_ui::Product::ShellWiz);
        let source = format!(
            "**Hej** <script>\n# Notes\n- Agenda\n> Quote\n{}",
            "x".repeat(4096)
        );
        let out = ctx.run_ui(egui::RawInput::default(), |root| {
            egui::CentralPanel::default().show_inside(root, |ui| {
                formatted_preview(ui, false, &source);
            });
        });
        let mut shown = String::new();
        for entry in out.shapes {
            if let egui::Shape::Text(txt) = entry.shape {
                shown.push_str(txt.galley.text());
            }
        }
        assert!(shown.contains("Hej <script>"));
        assert!(!shown.contains("**") && shown.contains("4,096"));
    }

    #[test]
    fn custom_schedule_parses_local_time_and_rejects_bad_dates() {
        let zone = chrono::FixedOffset::east_opt(7200).unwrap();
        let target = resolve_time("2027-01-02 09:00", &zone).unwrap();
        assert_eq!(target.to_rfc3339(), "2027-01-02T07:00:00+00:00");
        for bad in [
            "2027-02-29 12:00",
            "2027-01-02 24:00",
            "2027-01-02 09:00 UTC",
            "",
        ] {
            assert!(resolve_time(bad, &zone).is_none());
        }
    }

    #[test]
    fn send_confirmation_names_the_configured_delay_in_both_languages() {
        assert_eq!(send_label(false, 0), "Send now");
        assert_eq!(send_label(true, 0), "Skicka nu");
        for n in [5, 10, 20, 30] {
            assert_eq!(send_label(false, n), format!("Send in {n} s"));
            assert_eq!(send_label(true, n), format!("Skicka om {n} s"));
        }
    }

    #[test]
    fn review_keeps_long_file_names_and_sizes_visible_without_remove_actions() {
        let name = format!("Möte-{}.pdf", "x".repeat(220));
        let draft = Draft {
            files: vec![
                OutgoingFile::from_bytes(&name, vec![0; 3019]).unwrap(),
                OutgoingFile::from_bytes("agenda.txt", vec![0; 16]).unwrap(),
            ],
            ..Default::default()
        };
        for (sv, width) in [(true, 340.), (false, 650.)] {
            let ctx = egui::Context::default();
            wiz_ui::configure_product_local(&ctx, wiz_ui::Product::ShellWiz);
            let output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(width, 720.),
                    )),
                    ..Default::default()
                },
                |root| {
                    egui::CentralPanel::default().show_inside(root, |ui| {
                        assert!(outgoing_files(ui, &draft, sv, true).is_none());
                    });
                },
            );
            let mut labels = String::new();
            for shape in output.shapes {
                if let egui::Shape::Text(txt) = shape.shape {
                    assert!(txt.visual_bounding_rect().right() <= width + 1.);
                    labels.push_str(txt.galley.text());
                }
            }
            assert!(labels.contains(t(sv, "Attachments", "Bilagor")));
            assert!(labels.contains(&name) && labels.contains("3019 B"));
            assert!(labels.contains("agenda.txt") && labels.contains("16 B"));
            assert!(!labels.contains(t(sv, "Remove", "Ta bort")));
        }
    }
}
