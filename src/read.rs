use super::*;
use crate::sandbox::{Letter, Style};
use crate::ui::{avatar, date, sender, title};
use egui::{Align, Layout, RichText, ScrollArea, Ui};
use wiz_ui::{SearchField, fonts, icons, palette};
// Bound the preview before layout and search, including messages without paragraph breaks.
pub(super) fn preview(text: &str) -> (&str, bool) {
    let end = text.floor_char_boundary(128_000);
    let prefix = &text[..end];
    let shown = prefix
        .match_indices("\n\n")
        .nth(2047)
        .map_or(prefix, |(i, _)| &prefix[..i]);
    (shown, shown.len() < text.len())
}

// A fixed set of native text styles. Every section references decoded text.
// No sender-supplied font, size, color, URL action or image is instantiated.
fn paragraph(
    ui: &Ui,
    value: &str,
    base: usize,
    blocks: &[sandbox::Block],
    size: f32,
    highlight: bool,
) -> egui::text::LayoutJob {
    let p = palette(ui.ctx());
    let mut job = egui::text::LayoutJob::default();
    let mut append = |piece: &str, style: Option<Style>| {
        let body = RichText::new(piece).size(size).color(p.text);
        let mut text = match style {
            Some(Style::Heading) => fonts::weight(ui.ctx(), body.size(size * 1.4), 710.),
            Some(Style::Subheading) => fonts::weight(ui.ctx(), body.size(size * 1.18), 650.),
            Some(Style::Strong) => fonts::weight(ui.ctx(), body, 680.),
            Some(Style::Emphasis) => body.italics(),
            Some(Style::Quote) => body.italics().color(p.muted),
            Some(Style::Destination) => body.size(size * 0.9).color(p.muted),
            Some(Style::Code) => body.monospace().background_color(p.panel),
            Some(Style::Cell) => body.monospace(),
            None => body,
        };
        if highlight {
            text = text.background_color(p.active);
        }
        text.append_to(
            &mut job,
            ui.style(),
            egui::FontSelection::Default,
            Align::Center,
        );
    };
    let first = blocks.partition_point(|b| b.end <= base);
    let mut cursor = 0;
    for b in &blocks[first..] {
        if b.start >= base + value.len() {
            break;
        }
        let begin = b.start.saturating_sub(base);
        let end = b.end.saturating_sub(base).min(value.len());
        if begin < cursor
            || begin >= end
            || !value.is_char_boundary(begin)
            || !value.is_char_boundary(end)
        {
            continue;
        }
        if begin > cursor {
            append(&value[cursor..begin], None);
        }
        append(&value[begin..end], Some(b.style));
        cursor = end;
    }
    if cursor < value.len() || value.is_empty() {
        append(&value[cursor..], None);
    }
    job
}

fn active_extension(name: &str) -> bool {
    let Some((_, ext)) = name.trim_end_matches([' ', '.']).rsplit_once('.') else {
        return false;
    };
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "exe"
            | "cmd"
            | "bat"
            | "js"
            | "jse"
            | "vbs"
            | "vbe"
            | "wsf"
            | "hta"
            | "lnk"
            | "scr"
            | "cpl"
            | "dll"
            | "msi"
            | "ps1"
            | "reg"
            | "url"
            | "com"
            | "html"
            | "htm"
            | "svg"
            | "docm"
            | "xlsm"
            | "pptm"
            | "sh"
            | "app"
            | "desktop"
            | "iso"
            | "dmg"
            | "jar"
            | "apk"
    )
}

// Conservative display check for an ASCII web authority. Ambiguous forms
// get a warning. A normal-looking hostname never earns a trust indicator.
fn web_host(value: &str) -> Option<&str> {
    let (scheme, address) = value.split_once("://")?;
    if !scheme.eq_ignore_ascii_case("https") && !scheme.eq_ignore_ascii_case("http") {
        return None;
    }
    let host = address.split(['/', '?', '#']).next()?;
    (host.len() <= 253
        && host.contains('.')
        && host.split('.').all(|part| {
            (1..=63).contains(&part.len())
                && !part.starts_with('-')
                && !part.ends_with('-')
                && part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        }))
    .then_some(host)
}

fn check_link(label: &str, target: &str) -> bool {
    let Some(host) = web_host(target) else {
        let Some(address) = target
            .get(7..)
            .filter(|_| target[..7].eq_ignore_ascii_case("mailto:"))
        else {
            return true;
        };
        let display = label.trim();
        return address.contains(['?', '#', '%'])
            || mailwiz_delivery::validate_mailbox(address).is_err()
            || display.contains("://")
            || display.contains('@') && !display.eq_ignore_ascii_case(address);
    };
    if target
        .get(..5)
        .is_some_and(|s| s.eq_ignore_ascii_case("http:"))
        || host
            .split('.')
            .any(|p| p.get(..4).is_some_and(|s| s.eq_ignore_ascii_case("xn--")))
        || host.bytes().all(|c| c.is_ascii_digit() || c == b'.')
    {
        return true;
    }
    let label = label.trim();
    if label.contains("://") {
        return web_host(label).is_none_or(|shown| !shown.eq_ignore_ascii_case(host));
    }
    let shown = label.split('/').next().unwrap_or_default();
    shown.contains('.') && !shown.contains(char::is_whitespace) && !shown.eq_ignore_ascii_case(host)
}

fn review_links(d: &Letter) -> Vec<(&str, bool)> {
    d.links
        .iter()
        .take(64)
        .filter_map(|l| {
            let target = d.body.get(l.start..l.end)?;
            let label = d.body.get(l.label..l.start)?.trim_end_matches(" [");
            Some((target, check_link(label, target)))
        })
        .collect()
}

fn different_reply(d: &Letter) -> bool {
    d.reply_to.as_deref().is_some_and(|reply| {
        reply.is_empty()
            || d.from_addr
                .as_deref()
                .is_none_or(|from| !from.eq_ignore_ascii_case(reply))
    })
}

fn reading_safety(ui: &mut Ui, d: &Letter, key: &str, sent: bool, sv: bool) -> bool {
    let p = palette(ui.ctx());
    if !sent && different_reply(d) {
        ui.colored_label(
            p.warning,
            t(
                sv,
                "Check the reply address before sharing anything.",
                "Kontrollera svarsadressen innan du delar något.",
            ),
        );
    } else if !sent && d.from_addr.as_deref() == Some("") {
        ui.colored_label(
            p.warning,
            t(
                sv,
                "The sender address is missing or ambiguous.",
                "Avsändaradressen saknas eller är tvetydig.",
            ),
        );
    }
    if !d.html && d.links.is_empty() {
        return false;
    }
    let links = review_links(d);
    let flagged = links.iter().filter(|(_, warning)| *warning).count();
    let format_id = ui.make_persistent_id(("mailwiz.plain", key));
    let mut plain = ui.data(|data| data.get_temp::<bool>(format_id).unwrap_or_default());
    ui.horizontal_wrapped(|ui| {
        icons::show(ui, Icon::Lock, 15., p.accent);
        ui.label(
            RichText::new(t(
                sv,
                "Links inactive · Images blocked",
                "Länkar inaktiva · Bilder blockerade",
            ))
            .size(12.)
            .color(p.muted),
        );
        if !d.blocks.is_empty()
            && ui
                .selectable_label(plain, t(sv, "Plain text", "Oformaterad text"))
                .clicked()
        {
            plain = !plain;
            ui.data_mut(|data| data.insert_temp(format_id, plain));
        }
    });
    if !links.is_empty() {
        let title = if flagged > 0 {
            let name = t(sv, "Check suspicious links", "Granska misstänkta länkar");
            RichText::new(format!("{name} · {flagged}")).color(p.warning)
        } else {
            let name = t(sv, "Review destinations", "Granska länkmål");
            RichText::new(format!("{name} · {}", links.len())).color(p.text)
        };
        egui::CollapsingHeader::new(title)
            .id_salt(("review", key))
            .show(ui, |ui| {
                for (target, warning) in links {
                    if warning {
                        ui.colored_label(
                            p.warning,
                            t(
                                sv,
                                "Check this link’s address or label",
                                "Kontrollera länkens adress eller text",
                            ),
                        );
                    }
                    let display = web_host(target)
                        .unwrap_or_else(|| target.split(['?', '#']).next().unwrap_or_default());
                    ui.add(
                        egui::Label::new(RichText::new(display).monospace())
                            .wrap()
                            .selectable(true),
                    );
                }
            });
    }
    !plain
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
        self.server_controls(ui, i);
        ui.horizontal_wrapped(|ui| {
            self.reading_tools(ui, i);
            self.follow_up_controls(ui, i);
        });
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
                let styled = reading_safety(ui, d, &item.key, item.sent, sv);
                ui.add_space(9.);
                ui.scope(|ui| {
                    ui.spacing_mut().item_spacing.y = a.line_spacing;
                    let mut offset = 0;
                    for para in body.split("\n\n") {
                        let highlight = !filter.is_empty() && para.to_lowercase().contains(&filter);
                        let blocks = if styled { &d.blocks[..] } else { &[] };
                        let job = paragraph(ui, para, offset, blocks, a.body_size, highlight);
                        ui.add(egui::Label::new(job).wrap().selectable(true));
                        offset += para.len() + 2;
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
                    ui.label(t(sv, "Attachments", "Bilagor"));
                    for (n, part) in d.attachments.iter().enumerate() {
                        ui.horizontal_wrapped(|ui| {
                            let caution = active_extension(&part.name);
                            icons::show(ui, if caution { Icon::Warning } else { Icon::File }, 17., if caution {p.warning} else {p.accent});
                            ui.add(egui::Label::new(&part.name).wrap().selectable(true));
                            ui.label(
                                RichText::new(format!("{} · {} B", part.mime, part.size))
                                    .size(12.)
                                    .color(p.muted),
                            );
                        });
                        if active_extension(&part.name) {
                            ui.colored_label(p.warning, t(sv, "Potentially active file. Verify its source.", "Potentiellt aktiv fil. Kontrollera källan."));
                        }
                        if let Some(preview) = d.previews.iter().find(|f| f.part == n) {
                            ui.push_id((&item.key, n), |ui| {
                                ui.collapsing(t(sv, "Preview as text", "Förhandsvisa som text"), |ui| {
                                    ui.add(egui::Label::new(RichText::new(&preview.text).monospace().size(a.body_size)).wrap().selectable(true));
                                });
                            });
                        }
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
    use super::*;

    #[test]
    fn sender_and_destination_checks_are_local_and_conservative() {
        let mut letter = Letter {
            from_addr: Some("ada@example.test".into()),
            ..Default::default()
        };
        assert!(!different_reply(&letter));
        letter.reply_to = Some("ada@other.test".into());
        assert!(different_reply(&letter));
        letter.reply_to = Some("".into());
        assert!(different_reply(&letter));
        for target in [
            "https://other.test/pay",
            "https://example.test@other.test/pay",
            "https://example.test\\@other.test/",
            "https://xn--example.test/",
            "http://example.test/",
            "https://127.0.0.1/",
            "link omitted",
            "https://example.test:99/",
            "https://exаmple.test/",
        ] {
            assert!(check_link("https://example.test", target), "{target:?}");
        }
        assert!(!check_link(
            "https://EXAMPLE.test/orders",
            "https://example.test/orders"
        ));
        assert!(!check_link("See my orders", "https://example.test/"));
        assert!(check_link("team@example.test", "mailto:other@example.test"));
        assert!(check_link(
            "Contact",
            "mailto:team@example.test?bcc=other@example.test"
        ));
        assert!(!check_link("Contact", "mailto:team@example.test"));
        assert!(active_extension("report.pdf.eXe ."));
        assert!(!active_extension("report.pdf"));
    }

    #[test]
    fn review_uses_actual_html_destination_without_launching_an_action() {
        let d = sandbox::parse(
            b"Subject: Review\nContent-Type: text/html\n\n\
            <a href='https://actual.example.test/path?a=2'>https://shown.example.test</a>\
            <a href='https://news.example.test'>News</a>",
        )
        .unwrap()
        .remove(0);
        assert_eq!(
            review_links(&d),
            vec![
                ("https://actual.example.test/path?a=2", true),
                ("https://news.example.test", false)
            ]
        );
    }

    #[test]
    fn styled_unicode_at_preview_edges_preserves_all_displayed_bytes() {
        let ctx = egui::Context::default();
        let _ = ctx.run_ui(Default::default(), |ui| {
            let blocks = [
                sandbox::Block {
                    start: 0,
                    end: 8,
                    style: Style::Strong,
                },
                sandbox::Block {
                    start: 8,
                    end: 29,
                    style: Style::Code,
                },
            ];
            let job = paragraph(ui, "å abc🦀", 4, &blocks, 16., true);
            assert_eq!(job.text, "å abc🦀");
            assert_eq!(job.sections.len(), 2);
            let job = paragraph(ui, "å abc🦀", 4, &[], 16., false);
            assert_eq!(job.text, "å abc🦀");
        });
    }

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
