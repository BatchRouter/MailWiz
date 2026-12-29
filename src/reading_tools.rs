//! Detached readers belong to the current session. Each window borrows its
//! message again on each frame so deleting mail also dismisses the reader.
use crate::{Button, Desk, Icon, Item, read::preview, t, ui::date};
use eframe::egui::{self, Context, Label, RichText, Ui, ViewportClass, ViewportId};
use wiz_ui::{fonts, palette};

const MAX_READERS: usize = 4;
const MAX_SENTENCES: usize = 512;

#[derive(Default)]
pub(super) struct Reading {
    windows: Vec<Reader>,
    next_id: u64,
}

struct Reader {
    id: ViewportId,
    key: String,
    excerpts: bool,
    focus: bool,
    selected: std::cell::OnceCell<Vec<String>>,
}

impl Reading {
    fn open(&mut self, key: &str, excerpts: bool) -> bool {
        if key.is_empty() {
            return false;
        }
        if let Some(window) = self.windows.iter_mut().find(|r| r.key == key) {
            window.excerpts = excerpts;
            window.focus = true;
            return true;
        }
        if self.windows.len() >= MAX_READERS {
            return false;
        }
        self.next_id = self.next_id.wrapping_add(1);
        self.windows.push(Reader {
            id: ViewportId::from_hash_of(("mailwiz-reader", self.next_id)),
            key: key.to_owned(),
            excerpts,
            focus: false,
            selected: Default::default(),
        });
        true
    }

    fn retain(&mut self, mail: &[Item], mut show: impl FnMut(&mut Reader, &Item) -> bool) {
        self.windows.retain_mut(|window| {
            mail.iter()
                .find(|m| m.key == window.key)
                .is_some_and(|item| show(window, item))
        });
    }
}

impl Desk {
    pub(super) fn reading_tools(&mut self, ui: &mut Ui, index: usize) {
        let sv = self.p.appearance.sv;
        let item = &self.p.mail[index];
        let button = Button::quiet(Icon::Text, t(sv, "Read", "Läs"));
        wiz_ui::button::menu(ui, button, |ui| {
            let open = ui
                .button(t(sv, "Open in a new window", "Öppna i nytt fönster"))
                .clicked();
            let highlights = ui
                .add_enabled(
                    !item.data.body.is_empty(),
                    egui::Button::new(t(sv, "Show highlights", "Visa utdrag")),
                )
                .on_hover_text(t(
                    sv,
                    "Pick up to three sentences on this device",
                    "Välj upp till tre meningar på enheten",
                ))
                .clicked();
            if open || highlights {
                if !self.reading.open(&item.key, highlights) {
                    self.notice = t(
                        sv,
                        "Close a reading window first.",
                        "Stäng först ett läsfönster.",
                    )
                    .into();
                }
                ui.close();
            }
        });
    }

    pub(super) fn reading_windows(&mut self, ctx: &Context) {
        let prefs = &self.p.appearance;
        let sv = prefs.sv;
        self.reading.retain(&self.p.mail, |window, item| {
            // No content from the message is exposed in the OS title.
            let builder = wiz_ui::start::fit(wiz_ui::frameless(egui::ViewportBuilder::default()))
                .with_title(t(sv, "MailWiz · Reading", "MailWiz · Läsning"))
                .with_inner_size([740., 720.])
                .with_min_inner_size([375., 260.]);
            let keep = ctx.show_viewport_immediate(window.id, builder, |ui, class| {
                window.show(ui, class, item, prefs, &self.mark)
            });
            if !keep {
                ctx.request_repaint();
            }
            keep
        });
    }
}

impl Reader {
    fn show(
        &mut self,
        ui: &mut Ui,
        class: ViewportClass,
        item: &Item,
        prefs: &crate::appearance::Appearance,
        mark: &egui::TextureHandle,
    ) -> bool {
        let sv = prefs.sv;
        let embedded = class == ViewportClass::EmbeddedWindow;
        if !embedded {
            if ui.input(|i| i.viewport().close_requested() || i.key_pressed(egui::Key::Escape)) {
                return false;
            }
            if std::mem::take(&mut self.focus) {
                ui.send_viewport_cmd(egui::ViewportCommand::Focus);
            }
            wiz_ui::window::edges(ui);
            wiz_ui::Header::for_app("MailWiz", Some(mark))
                .window()
                .show_inside(ui, |_| {});
        }
        let mut keep = true;
        let frame = egui::Frame::new()
            .inner_margin(18.)
            .fill(palette(ui.ctx()).panel);
        egui::CentralPanel::default()
            .frame(frame)
            .show_inside(ui, |ui| {
                keep = self.controls(ui, embedded, sv);
                self.message(ui, item, prefs);
            });
        keep
    }
    fn controls(&mut self, ui: &mut Ui, embedded: bool, sv: bool) -> bool {
        let mut keep = true;
        ui.horizontal_wrapped(|ui| {
            if ui
                .add(Button::tab(
                    !self.excerpts,
                    Icon::Text,
                    t(sv, "Message", "Meddelande"),
                ))
                .clicked()
            {
                self.excerpts = false;
            }
            if ui
                .add(Button::tab(
                    self.excerpts,
                    Icon::List,
                    t(sv, "Highlights", "Utdrag"),
                ))
                .clicked()
            {
                self.excerpts = true;
            }
            if embedded
                && ui
                    .add(Button::icon(Icon::Close, t(sv, "Close", "Stäng")))
                    .clicked()
            {
                keep = false;
            }
        });
        keep
    }
    fn message(&self, ui: &mut Ui, item: &Item, prefs: &crate::appearance::Appearance) {
        let sv = prefs.sv;
        ui.add_space(12.);
        egui::ScrollArea::vertical()
            .id_salt((self.id, self.excerpts))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.set_max_width(prefs.body_width.min(ui.available_width()));
                let p = palette(ui.ctx());
                let d = &item.data;
                let subject = if d.subject.trim().is_empty() {
                    t(sv, "(No subject)", "(Inget ämne)")
                } else {
                    bounded(&d.subject, 2_048)
                };
                ui.add(
                    Label::new(fonts::weight(ui.ctx(), subject, 680.).size(24.))
                        .wrap()
                        .selectable(true),
                );
                ui.add_space(8.);
                let from = if item.sent { &d.to } else { &d.from };
                let kind = if item.sent {
                    t(sv, "To", "Till")
                } else {
                    t(sv, "From", "Från")
                };
                let address = format!("{kind} · {}", bounded(from, 1_024));
                ui.add(Label::new(address).wrap().selectable(true));
                ui.small(date(&d.date, false));
                ui.add_space(9.);
                ui.separator();
                ui.add_space(9.);
                let (body, shortened) = preview(&d.body);
                ui.spacing_mut().item_spacing.y = prefs.line_spacing;
                if self.excerpts {
                    ui.label(
                        RichText::new(t(
                            sv,
                            "Excerpts selected on this device. Check the message for context.",
                            "Utdrag valda på enheten. Läs meddelandet för sammanhang.",
                        ))
                        .color(p.muted),
                    );
                    let chosen = self.selected.get_or_init(|| {
                        highlights(body, subject)
                            .into_iter()
                            .map(str::to_owned)
                            .collect()
                    });
                    if chosen.is_empty() {
                        ui.label(t(
                            sv,
                            "No short sentences to show.",
                            "Inga korta meningar att visa.",
                        ));
                    }
                    for sentence in chosen {
                        ui.add(
                            Label::new(RichText::new(sentence.as_str()).size(prefs.body_size))
                                .wrap()
                                .selectable(true),
                        );
                    }
                } else if body.is_empty() {
                    ui.label(t(
                        sv,
                        "No readable text in this message.",
                        "Ingen läsbar text.",
                    ));
                } else {
                    for paragraph in body.split("\n\n") {
                        ui.add(
                            Label::new(RichText::new(paragraph).size(prefs.body_size))
                                .wrap()
                                .selectable(true),
                        );
                    }
                }
                if shortened {
                    ui.colored_label(
                        p.warning,
                        t(
                            sv,
                            "Only the beginning of this message is shown.",
                            "Bara början av meddelandet visas.",
                        ),
                    );
                }
            });
    }
}

fn bounded(value: &str, bytes: usize) -> &str {
    &value[..value.floor_char_boundary(bytes)]
}

/// Use complete excerpts in reading order. Score distinct subject terms,
/// questions, dates and explicit requests, skipping common quoted history.
fn highlights<'a>(body: &'a str, subject: &str) -> Vec<&'a str> {
    let topics: std::collections::HashSet<_> = bounded(subject, 2_048)
        .split(|c: char| !c.is_alphanumeric())
        .filter(|s| s.chars().count() > 3)
        .map(str::to_lowercase)
        .take(32)
        .collect();
    let mut ranked = Vec::new();
    let mut count = 0;
    for line in bounded(body, 128_000).lines().map(str::trim) {
        if matches!(line, "--" | "-----Original Message-----")
            || line.ends_with(" wrote:")
            || (line.starts_with("Den ") && line.ends_with(':') && line.contains(" skrev "))
        {
            break;
        }
        if line.is_empty() || line.starts_with('>') {
            continue;
        }
        for sentence in sentences(line) {
            if count == MAX_SENTENCES {
                break;
            }
            count += 1;
            if !(10..=560).contains(&sentence.len()) {
                continue;
            }
            let lower = sentence.to_lowercase();
            let mut action = false;
            let mut terms = std::collections::HashSet::new();
            for word in lower.split(|c: char| !c.is_alphanumeric()) {
                if topics.contains(word) {
                    terms.insert(word);
                }
                action |= matches!(
                    word,
                    "please"
                        | "confirm"
                        | "review"
                        | "deadline"
                        | "tomorrow"
                        | "today"
                        | "due"
                        | "granska"
                        | "bekräfta"
                        | "senast"
                        | "imorgon"
                        | "idag"
                        | "vänligen"
                );
            }
            let score = usize::from(ranked.is_empty()) * 2
                + usize::from(sentence.ends_with('?')) * 3
                + usize::from(action) * 4
                + usize::from(sentence.contains(|c: char| c.is_ascii_digit())) * 2
                + terms.len().min(3) * 2;
            ranked.push((score, count, sentence));
        }
        if count == MAX_SENTENCES {
            break;
        }
    }
    ranked.sort_by_key(|&(score, pos, _)| (std::cmp::Reverse(score), pos));
    let mut chosen = Vec::new();
    for (_, position, sentence) in ranked {
        if !chosen.iter().any(|&(_, prior)| prior == sentence) {
            chosen.push((position, sentence));
            if chosen.len() == 3 {
                break;
            }
        }
    }
    chosen.sort_by_key(|&(pos, _)| pos);
    chosen.into_iter().map(|(_, sentence)| sentence).collect()
}

fn sentences(mut text: &str) -> impl Iterator<Item = &str> {
    std::iter::from_fn(move || {
        text = text.trim_start();
        if text.is_empty() {
            return None;
        }
        let end = text
            .match_indices(['.', '?', '!'])
            .map(|(i, _)| i + 1)
            .find(|&at| text[at..].chars().next().is_none_or(char::is_whitespace))
            .unwrap_or(text.len());
        let (part, rest) = text.split_at(end);
        text = rest;
        Some(part)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn excerpts_are_verbatim_deduplicated_in_order_and_skip_quoted_history() {
        let text = "Good morning everyone. A generic filler sentence. Please review the timetable by 12:00. Please review the timetable by 12:00.\n> Confirm this urgent matter today!\nCan we meet tomorrow?\nOn Friday, Alex wrote:\nPlease open the link today.";
        assert_eq!(
            highlights(text, "Timetable"),
            [
                "Good morning everyone.",
                "Please review the timetable by 12:00.",
                "Can we meet tomorrow?"
            ]
        );
    }
    #[test]
    fn unicode_abbreviations_and_hostile_fragments_preserve_boundaries() {
        let text =
            "Kan du bekräfta före 13.00? Läs mer på example.invalid. Återkom senast imorgon!";
        assert_eq!(
            highlights(text, "Påminnelse"),
            [
                "Kan du bekräfta före 13.00?",
                "Läs mer på example.invalid.",
                "Återkom senast imorgon!"
            ]
        );
        assert!(highlights("", "").is_empty());
        assert!(highlights(&"å".repeat(75_000), "").is_empty());
        assert!(highlights(&"x.\n".repeat(20_000), "").is_empty());
    }
    #[test]
    fn embedded_view_keeps_navigation_independent_and_releases_message() {
        let ctx = egui::Context::default();
        ctx.set_embed_viewports(true);
        let mut desk = Desk::new(&ctx, true, crate::View::Inbox);
        let key = desk.p.mail[0].key.clone();
        let other = desk.p.mail[1].key.clone();
        assert!(desk.reading.open(&key, true));
        assert!(desk.reading.open(&other, false));
        // Exercise two embedded fallback windows on the same display.
        for sv in [false, true] {
            desk.p.appearance.sv = sv;
            let _ = ctx.run_ui(Default::default(), |root| {
                desk.reading_tools(root, 0);
                desk.reading_windows(root.ctx());
            });
            assert!(desk.reading.windows[0].selected.get().is_some());
            assert!(desk.reading.windows[1].selected.get().is_none());
        }
        desk.p.mail.clear();
        let _ = ctx.run_ui(Default::default(), |root| desk.reading_windows(root.ctx()));
        assert!(desk.reading.windows.is_empty());
    }
    #[test]
    fn windows_follow_keys_after_reordering_and_close_after_permanent_deletion() {
        let mut profile = crate::demo::load();
        let mut reading = Reading::default();
        for m in &profile.mail[..MAX_READERS] {
            assert!(reading.open(&m.key, false));
        }
        assert!(!reading.open(&profile.mail[MAX_READERS].key, false));
        let key = profile.mail[1].key.clone();
        let id = reading.windows[1].id;
        assert!(reading.open(&key, true));
        assert_eq!(reading.windows.len(), MAX_READERS);
        assert!(reading.windows[1].excerpts);
        assert_eq!(reading.windows[1].id, id);
        profile.mail.remove(0);
        profile.mail.reverse();
        reading.retain(&profile.mail, |r, m| {
            assert_eq!(r.key, m.key);
            r.key != key
        });
        assert_eq!(reading.windows.len(), MAX_READERS - 2);
        assert!(reading.windows.iter().all(|w| w.key != key));
    }
}
