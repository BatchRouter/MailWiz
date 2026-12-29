use super::*;
use crate::ui::{avatar, date, sender, title};
use egui::{Align, Layout, RichText, ScrollArea, Ui};
use wiz_ui::{SearchField, fonts, icons, palette};
// Bound the preview before layout and search, including messages without paragraph breaks.
fn preview(text: &str) -> (&str, bool) {
    let end = text.floor_char_boundary(128_000);
    let prefix = &text[..end];
    let shown = prefix
        .match_indices("\n\n")
        .nth(2047)
        .map_or(prefix, |(i, _)| &prefix[..i]);
    (shown, shown.len() < text.len())
}

impl Desk {
    pub(super) fn read(&mut self, ui: &mut Ui, i: usize, split: bool) {
        let p = palette(ui.ctx());
        let sv = self.p.appearance.sv;
        let compact = ui.available_width() < 570.;
        let mut focus_find = false;
        let mut save_sender = false;
        ui.horizontal(|ui| {
            if !split
                && ui
                    .add(Button::icon(Icon::Back, t(sv, "Back", "Tillbaka")))
                    .clicked()
            {
                self.full = false;
                self.confirm = Confirm::None;
                self.search_body = false;
            }
            if ui
                .add(Button::secondary(Icon::Back, t(sv, "Reply", "Svara")))
                .clicked()
            {
                self.reply(i, false)
            }
            let forward = Button::quiet(Icon::Forward, t(sv, "Forward", "Vidarebefordra"));
            if ui
                .add(if compact {
                    forward.icon_only()
                } else {
                    forward
                })
                .clicked()
            {
                self.reply(i, true)
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let m = &mut self.p.mail[i];
                let mut changed = false;
                let mut move_out = false;
                let mut delete = false;
                let mut find = self.search_body;
                ui.menu_button(t(sv, "More", "Mer"), |ui| {
                    if ui
                        .button(if m.read {
                            t(sv, "Mark unread", "Markera oläst")
                        } else {
                            t(sv, "Mark read", "Markera läst")
                        })
                        .clicked()
                    {
                        m.read = !m.read;
                        changed = true;
                        ui.close()
                    }
                    if ui
                        .button(t(sv, "Find in message", "Sök i meddelande"))
                        .clicked()
                    {
                        find = true;
                        focus_find = true;
                        ui.close()
                    }
                    if ui.button(t(sv, "Copy message", "Kopiera text")).clicked() {
                        ui.ctx().copy_text(m.data.body.clone());
                        ui.close()
                    }
                    if ui
                        .button(t(sv, "Copy sender", "Kopiera avsändare"))
                        .clicked()
                    {
                        ui.ctx().copy_text(m.data.from.clone());
                        ui.close()
                    }
                    if !m.sent
                        && let Some(addr) = m.data.from_addr.as_deref()
                        && mailwiz_delivery::validate_mailbox(addr).is_ok()
                        && ui
                            .button(t(
                                sv,
                                "Save sender to People…",
                                "Spara avsändare i Kontakter…",
                            ))
                            .clicked()
                    {
                        save_sender = true;
                        ui.close();
                    }
                    if !m.trash {
                        if m.snooze > now() {
                            if ui.button(t(sv, "Return to inbox", "Till inkorg")).clicked() {
                                m.snooze = 0;
                                m.archived = false;
                                move_out = true;
                                ui.close()
                            }
                        } else if ui
                            .button(t(sv, "Snooze for a day", "Pausa ett dygn"))
                            .clicked()
                        {
                            m.snooze = now() + 86400;
                            move_out = true;
                            ui.close()
                        }
                    } else if ui
                        .button(t(sv, "Delete local copy…", "Radera lokal kopia…"))
                        .clicked()
                    {
                        delete = true;
                        ui.close()
                    }
                    ui.separator();
                    ui.label(t(sv, "Label", "Etikett"));
                    if ui
                        .add(
                            egui::TextEdit::singleline(&mut m.tag)
                                .desired_width(140.)
                                .char_limit(36),
                        )
                        .changed()
                    {
                        changed = true;
                    }
                });
                self.search_body = find;
                if delete {
                    self.confirm = Confirm::Delete(m.key.clone());
                }
                if ui
                    .add(Button::icon(
                        if m.trash { Icon::Recovery } else { Icon::Trash },
                        if m.trash {
                            t(sv, "Restore", "Återställ")
                        } else {
                            t(sv, "Move to trash", "Till papperskorg")
                        },
                    ))
                    .clicked()
                {
                    m.trash = !m.trash;
                    move_out = true;
                }
                if !m.trash
                    && ui
                        .add(Button::icon(
                            Icon::Archive,
                            if m.archived {
                                t(sv, "Unarchive", "Återställ")
                            } else {
                                t(sv, "Archive", "Arkivera")
                            },
                        ))
                        .clicked()
                {
                    m.archived = !m.archived;
                    move_out = true;
                }
                if ui
                    .add(
                        Button::tab(
                            m.starred,
                            Icon::Pin,
                            if m.starred {
                                t(sv, "Unstar", "Ta bort stjärna")
                            } else {
                                t(sv, "Star", "Stjärnmärk")
                            },
                        )
                        .icon_only(),
                    )
                    .clicked()
                {
                    m.starred = !m.starred;
                    changed = true
                }
                if move_out {
                    self.full = false;
                    self.selected = None;
                    self.confirm = Confirm::None;
                    self.search_body = false;
                    self.body_query.clear();
                }
                if changed && !move_out {
                    // A read, star or tag edit can remove the open message from the active filter.
                    self.full = true;
                }
                if move_out || changed {
                    self.dirty()
                }
            });
        });
        if save_sender {
            let letter = &self.p.mail[i].data;
            if let Some(addr) = &letter.from_addr {
                // A sender can propose a name but cannot write to the address
                // book or replace a stored name. Ignore the Reply-To header.
                let name = if letter.from.contains('<') {
                    sender(letter)
                } else {
                    ""
                };
                self.people.start(&self.p.book, name, addr);
                self.go(View::People);
                self.notice = t(
                    sv,
                    "Verify the sender and address before saving.",
                    "Kontrollera avsändaren och adressen innan du sparar.",
                )
                .into();
            }
            return;
        }
        if self.p.mail[i].trash
            && matches!(&self.confirm,Confirm::Delete(key) if *key==self.p.mail[i].key)
        {
            let mut remove = false;
            ui.horizontal_wrapped(|ui| {
                ui.label(t(
                    sv,
                    "Delete this local copy permanently?",
                    "Radera den lokala kopian?",
                ));
                if ui.button(t(sv, "Cancel", "Avbryt")).clicked() {
                    self.confirm = Confirm::None;
                    self.search_body = false;
                    self.body_query.clear();
                }
                remove = ui.button(t(sv, "Delete", "Radera")).clicked();
            });
            if remove {
                self.p.mail.remove(i);
                self.selected = None;
                self.full = false;
                self.confirm = Confirm::None;
                self.dirty();
                return;
            }
        }
        ui.add_space(9.);
        ui.separator();
        let item = &self.p.mail[i];
        let d = &item.data;
        let a = &self.p.appearance;
        let (body, shortened) = preview(&d.body);
        let mut filter = String::new();
        if self.search_body {
            ui.horizontal(|ui| {
                let field = ui.add(
                    SearchField::new(
                        &mut self.body_query,
                        t(sv, "Find in message", "Sök i meddelande"),
                    )
                    .width((ui.available_width() - 105.).max(90.)),
                );
                if focus_find {
                    field.request_focus();
                }
                filter = self.body_query.to_lowercase();
                if !filter.is_empty() {
                    let hits = body
                        .split("\n\n")
                        .map(|para| para.to_lowercase().matches(&filter).count())
                        .sum::<usize>();
                    ui.label(hits.to_string()).on_hover_text(t(
                        sv,
                        "Matches in displayed text",
                        "Träffar i visad text",
                    ));
                }
                if ui
                    .add(Button::icon(
                        Icon::Close,
                        t(sv, "Close search", "Stäng sökning"),
                    ))
                    .clicked()
                {
                    self.search_body = false;
                }
            });
        }
        let mut add = false;
        ScrollArea::vertical()
            .id_salt(("body", &item.key))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.set_max_width(a.body_width.min(ui.available_width()));
                ui.add_space(17.);
                ui.add(
                    egui::Label::new(
                        fonts::weight(ui.ctx(), title(d), 710.)
                            .size(24.)
                            .color(p.text),
                    )
                    .wrap()
                    .selectable(true),
                );
                ui.add_space(14.);
                let display = sender(d);
                ui.horizontal(|ui| {
                    if a.avatars {
                        let (r, _) =
                            ui.allocate_exact_size(egui::vec2(44., 44.), egui::Sense::hover());
                        avatar(ui, display, r.center(), 21.);
                    }
                    ui.vertical(|ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(fonts::weight(ui.ctx(), display, 650.).size(15.));
                            ui.label(RichText::new(date(&d.date, false)).size(12.).color(p.muted));
                        });
                        ui.add(
                            egui::Label::new(RichText::new(&d.from).size(13.).color(p.muted))
                                .wrap()
                                .selectable(true),
                        );
                    });
                });
                ui.add_space(4.);
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(format!("{}  {}", t(sv, "To", "Till"), d.to))
                            .size(13.)
                            .color(p.muted),
                    );
                    if let Some(reply) = &d.reply_to {
                        let description = if reply.is_empty() {
                            t(sv, "Check the reply address manually", "Kontrollera svarsadressen manuellt")
                        } else { reply.as_str() };
                        ui.add(egui::Label::new(format!("Reply-To: {description}")).wrap().selectable(true));
                    }
                    let cc=if item.sent { &item.cc } else { &d.cc };
                    for (name, value) in [("Cc", cc), ("Bcc", &item.bcc)] {
                        if !value.is_empty() {
                            ui.add(egui::Label::new(format!("{name}: {value}")).wrap().selectable(true));
                        }
                    }
                    if !item.tag.is_empty() {
                        ui.label(RichText::new(&item.tag).color(p.accent));
                    }
                });
                ui.add_space(12.);
                if !d.calendar.is_empty()
                    && ui
                        .add(Button::secondary(
                            Icon::Calendar,
                            t(sv, "Review invitation", "Granska inbjudan"),
                        ))
                        .on_hover_text(t(sv, "Local event only. No reply is sent.", "Endast lokal händelse. Inget svar skickas."))
                        .clicked()
                {
                    add = true;
                }
                if d.html {
                    ui.horizontal_wrapped(|ui| {
                        icons::show(ui, Icon::Lock, 15., p.accent);
                        ui.label(
                            RichText::new(t(
                                sv,
                                "HTML shown as text · Links inactive",
                                "HTML visas som text · Länkar inaktiva",
                            ))
                            .size(12.)
                            .color(p.muted),
                        );
                    });
                }
                ui.add_space(9.);
                ui.scope(|ui| {
                    ui.spacing_mut().item_spacing.y = a.line_spacing;
                    for para in body.split("\n\n") {
                        let highlight = !filter.is_empty() && para.to_lowercase().contains(&filter);
                        let mut text = RichText::new(para).size(a.body_size).color(p.text);
                        if highlight {
                            text = text.background_color(p.active);
                        }
                        ui.add(egui::Label::new(text).wrap().selectable(true));
                    }
                    if shortened {
                        ui.colored_label(
                            p.warning,
                            t(sv, "Long message shortened. Use Copy message for the complete text.", "Långt meddelande förkortat. Välj Kopiera text för hela meddelandet."),
                        );
                    }
                    if d.body.is_empty() {
                        ui.label(t(
                            sv,
                            "No readable text in this message.",
                            "Ingen läsbar text.",
                        ));
                    }
                });
                ui.add_space(15.);
                if !d.attachments.is_empty() {
                    ui.separator();
                    ui.label(t(sv, "Attachments · names only", "Bilagor · endast namn"));
                    for part in &d.attachments {
                        ui.horizontal_wrapped(|ui| {
                            icons::show(ui, Icon::File, 17., p.accent);
                            ui.label(&part.name);
                            ui.label(
                                RichText::new(format!("{} · {} B", part.mime, part.size))
                                    .size(12.)
                                    .color(p.muted),
                            );
                        });
                    }
                }
                ui.add_space(10.);
            });
        if add {
            let data = d.calendar.clone();
            self.import(&data)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::preview;

    #[test]
    fn long_first_paragraph_keeps_a_readable_unicode_prefix() {
        let body = format!("{}ö and more", "x".repeat(127_999));
        let (shown, shortened) = preview(&body);
        assert!(shortened);
        assert_eq!(shown, &body[..127_999]);
        assert_eq!(preview("hello\n\nworld"), ("hello\n\nworld", false));
    }

    #[test]
    fn paragraph_limit_only_warns_when_text_is_omitted() {
        let at_limit = format!("{}end", "abc\n\n".repeat(2047));
        assert_eq!(preview(&at_limit), (at_limit.as_str(), false));
        assert_eq!(
            preview(&format!("{at_limit}\n\nmore")),
            (at_limit.as_str(), true)
        );
    }
}
