//! Local mailbox layout and reading preferences. The host owns profile storage.
use eframe::egui::{self, RichText, Ui};
use serde::{Deserialize, Serialize};
use wiz_ui::{
    Button, Icon, Look, Product, Slider, metrics,
    settings::{SettingsPage, SettingsState, settings_card, settings_view},
    theme,
};

const BASE: Product = Product::ShellWiz;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Theme {
    #[default]
    Wiz,
    Light,
    Dark,
    HighContrast,
    LightContrast,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Accent {
    #[default]
    Wiz,
    Sky,
    Mint,
    Iris,
    Apricot,
    Gold,
}

impl Accent {
    fn color(self) -> Option<egui::Color32> {
        Some(
            match self {
                Self::Wiz => return None,
                Self::Sky => Product::DiskWiz,
                Self::Mint => Product::FileWiz,
                Self::Iris => Product::NoteWiz,
                Self::Apricot => Product::GrepWiz,
                Self::Gold => Product::StartWiz,
            }
            .palette()
            .accent,
        )
    }
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Appearance {
    pub shortcuts: crate::commands::Bindings,
    pub sv: bool,
    pub compact: bool,
    pub avatars: bool,
    pub snippet: bool,
    pub sidebar: bool,
    pub reading_pane: bool,
    pub unread_only: bool,
    pub list_width: f32,
    pub body_size: f32,
    pub body_width: f32,
    pub line_spacing: f32,
    pub theme: Theme,
    pub accent: Accent,
    pub borders: bool,
    pub follow_borders: bool,
}

impl Default for Appearance {
    fn default() -> Self {
        Self {
            shortcuts: Default::default(),
            sv: false,
            compact: false,
            avatars: true,
            snippet: true,
            sidebar: true,
            reading_pane: true,
            unread_only: false,
            list_width: 310.,
            body_size: 16.,
            body_width: 700.,
            line_spacing: 10.,
            theme: Theme::Wiz,
            accent: Accent::Wiz,
            borders: true,
            follow_borders: true,
        }
    }
}

const BODY_SIZE: std::ops::RangeInclusive<f32> = 12.0..=30.0;
const BODY_WIDTH: std::ops::RangeInclusive<f32> = 320.0..=1100.0;
const LIST_WIDTH: std::ops::RangeInclusive<f32> = 230.0..=510.0;
const LINE_SPACING: std::ops::RangeInclusive<f32> = 0.0..=24.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Layout {
    Standard,
    Focus,
    Compact,
    LargeText,
}

#[derive(Clone, Copy, PartialEq)]
struct StyleKey(Theme, Accent, Option<bool>);

impl Appearance {
    /// Validate stored values before laying out any panels.
    pub fn normalize(&mut self) {
        self.shortcuts.normalize();
        let defaults = Self::default();
        for (value, range, fallback) in [
            (&mut self.list_width, LIST_WIDTH, defaults.list_width),
            (&mut self.body_width, BODY_WIDTH, defaults.body_width),
            (&mut self.body_size, BODY_SIZE, defaults.body_size),
            (&mut self.line_spacing, LINE_SPACING, defaults.line_spacing),
        ] {
            *value = if value.is_finite() {
                value.clamp(*range.start(), *range.end())
            } else {
                fallback
            };
        }
    }

    /// Call at startup and before painting. Only changed preferences reconfigure the context.
    pub fn apply(&self, ctx: &egui::Context) {
        let id = egui::Id::new("mailwiz.applied-style");
        let key = StyleKey(
            self.theme,
            self.accent,
            (!self.follow_borders).then_some(self.borders),
        );
        let old = ctx.data(|d| d.get_temp::<StyleKey>(id));
        if old == Some(key) {
            // A live ShellWiz update may have refreshed its border preference.
            if let Some(borders) = key.2
                && theme::settings_borders(ctx) != borders
            {
                theme::apply_settings_borders(ctx, borders);
            }
            return;
        }
        let shared = self.theme == Theme::Wiz;
        if shared {
            wiz_ui::configure_product(ctx, BASE);
        } else {
            if old.is_none_or(|last| last.0 == Theme::Wiz) {
                wiz_ui::configure_product_local(ctx, BASE);
            }
            theme::apply_look(ctx, BASE, self.look());
        }
        if let Some(borders) = key.2 {
            theme::apply_settings_borders(ctx, borders);
        } else if !shared && old.is_some_and(|last| last.2.is_some()) {
            theme::apply_settings_borders(ctx, true);
        }
        ctx.data_mut(|d| d.insert_temp(id, key));
    }

    fn look(&self) -> Look {
        Look {
            light: matches!(self.theme, Theme::Light | Theme::LightContrast),
            contrast: matches!(self.theme, Theme::HighContrast | Theme::LightContrast),
            accent: self.accent.color(),
            ..Default::default()
        }
    }

    // Derive the selection from the saved controls so old profiles and manual
    // edits stay accurate without a second source of truth.
    fn with_layout(&self, layout: Layout) -> Self {
        let defaults = Self::default();
        let focus = layout == Layout::Focus;
        let large = layout == Layout::LargeText;
        Self {
            sidebar: !focus && defaults.sidebar,
            reading_pane: !focus && defaults.reading_pane,
            compact: layout == Layout::Compact,
            avatars: defaults.avatars,
            snippet: defaults.snippet,
            list_width: defaults.list_width,
            body_size: if large { 22. } else { defaults.body_size },
            body_width: defaults.body_width,
            line_spacing: if large { 14. } else { defaults.line_spacing },
            ..self.clone()
        }
    }

    fn layouts(&mut self, ui: &mut Ui) {
        let sv = self.sv;
        let t = |en, se| if sv { se } else { en };
        let choices = [
            (
                Layout::Standard,
                t("Standard", "Standard"),
                t(
                    "Folders, previews and a side-by-side reader when space allows.",
                    "Mappar, förhandsvisningar och läsfönster när det finns plats.",
                ),
            ),
            (
                Layout::Focus,
                t("Focus", "Fokus"),
                t(
                    "Read one message at a time. Choose Folders to see your mailboxes.",
                    "Öppna ett meddelande i taget i hela fönstret. Byt mapp via Mappar.",
                ),
            ),
            (
                Layout::Compact,
                t("Compact", "Kompakt"),
                t(
                    "Short rows with just the sender and subject.",
                    "Korta rader med enbart avsändare och ämne.",
                ),
            ),
            (
                Layout::LargeText,
                t("Large text", "Stor text"),
                t(
                    "Standard layout with 22 pt text and extra space between paragraphs.",
                    "Standardlayout med 22 punkters text och större styckeavstånd.",
                ),
            ),
        ];
        let mut selected = choices
            .iter()
            .find(|(layout, ..)| self.with_layout(*layout) == *self)
            .map(|row| row.0);
        ui.horizontal_wrapped(|ui| {
            for (layout, name, explanation) in choices {
                if wiz_ui::radio_value(ui, &mut selected, Some(layout), name)
                    .on_hover_text(explanation)
                    .changed()
                {
                    *self = self.with_layout(layout);
                }
            }
        });
        let caption = choices.iter().find(|row| Some(row.0) == selected).map_or(
            t(
                "Custom layout · Adjust Inbox, Reading or Advanced.",
                "Egen layout · Anpassa Inkorg, Läsning eller Avancerat.",
            ),
            |row| row.2,
        );
        ui.add(
            egui::Label::new(
                RichText::new(caption)
                    .small()
                    .color(wiz_ui::palette(ui.ctx()).muted),
            )
            .wrap(),
        );
    }

    pub fn show(&mut self, ui: &mut Ui) {
        let sv = self.sv;
        let t = |en, se| if sv { se } else { en };
        let pages = [
            SettingsPage {
                id: "appearance",
                title: t("Appearance", "Utseende"),
                keywords: &[
                    "theme",
                    "color",
                    "colour",
                    "light",
                    "dark",
                    "contrast",
                    "accent",
                    "Wiz",
                    "language",
                    "English",
                    "Swedish",
                    "tema",
                    "färg",
                    "kontrast",
                    "språk",
                    "svenska",
                    "reset",
                    "standard",
                    "preset",
                    "focus",
                    "compact",
                    "large text",
                    "förval",
                    "fokus",
                    "kompakt",
                    "stor text",
                ],
            },
            SettingsPage {
                id: "inbox",
                title: t("Inbox", "Inkorg"),
                keywords: &[
                    "layout",
                    "density",
                    "compact",
                    "sender",
                    "avatar",
                    "preview",
                    "snippet",
                    "sidebar",
                    "folders",
                    "reading pane",
                    "unread",
                    "täthet",
                    "kompakt",
                    "avsändare",
                    "förhandsvisning",
                    "mappar",
                    "läsfönster",
                    "olästa",
                ],
            },
            SettingsPage {
                id: "reading",
                title: t("Reading", "Läsning"),
                keywords: &[
                    "text",
                    "font",
                    "size",
                    "width",
                    "paragraph spacing",
                    "line spacing",
                    "body",
                    "message",
                    "teckenstorlek",
                    "typsnitt",
                    "styckeavstånd",
                    "radavstånd",
                    "bredd",
                    "meddelande",
                ],
            },
            SettingsPage {
                id: "advanced",
                title: t("Advanced", "Avancerat"),
                keywords: &[
                    "width",
                    "list",
                    "borders",
                    "frames",
                    "settings",
                    "bredd",
                    "lista",
                    "ramar",
                    "inställningar",
                ],
            },
            crate::commands::page(self.sv),
        ];
        let id = ui.make_persistent_id("mailwiz.appearance.pages");
        let mut state = ui.data_mut(|data| data.get_temp::<SettingsState>(id).unwrap_or_default());
        if ui.available_width() < 560.0 {
            ui.horizontal_wrapped(|ui| {
                for page in &pages {
                    let chosen = state.selected(&pages).is_some_and(|p| p.id == page.id);
                    if ui.selectable_label(chosen, page.title).clicked() {
                        state.select(page.id);
                    }
                }
            });
            egui::ScrollArea::vertical()
                .id_salt(("mailwiz.narrow", state.selected(&pages).map(|p| p.id)))
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    if let Some(page) = state.selected(&pages) {
                        self.page(ui, page.id);
                    }
                });
        } else {
            settings_view(ui, &mut state, &pages, |ui, id| self.page(ui, id));
        }
        ui.data_mut(|data| data.insert_temp(id, state));
    }

    fn page(&mut self, ui: &mut Ui, id: &str) {
        let sv = self.sv;
        let t = |en, se| if sv { se } else { en };
        match id {
            "shortcuts" => self.shortcuts.settings(ui, sv),
            "appearance" => {
                settings_card(ui, t("Theme", "Tema"), None, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        for (theme, name) in [
                            (Theme::Wiz, t("Follow Wiz", "Följ Wiz")),
                            (Theme::Light, t("Light", "Ljust")),
                            (Theme::Dark, t("Dark", "Mörkt")),
                            (Theme::HighContrast, t("Dark contrast", "Mörk kontrast")),
                            (Theme::LightContrast, t("Light contrast", "Ljus kontrast")),
                        ] {
                            wiz_ui::radio_value(ui, &mut self.theme, theme, name);
                        }
                    });
                    if self.theme != Theme::Wiz {
                        ui.add_space(metrics::GAP);
                        ui.label(t("Accent colour", "Accentfärg"));
                        ui.horizontal_wrapped(|ui| {
                            for (accent, name) in [
                                (Accent::Wiz, t("Default", "Standard")),
                                (Accent::Sky, t("Sky", "Himmel")),
                                (Accent::Mint, t("Mint", "Mint")),
                                (Accent::Iris, t("Iris", "Iris")),
                                (Accent::Apricot, t("Apricot", "Aprikos")),
                                (Accent::Gold, t("Gold", "Guld")),
                            ] {
                                let response =
                                    wiz_ui::radio_value(ui, &mut self.accent, accent, name);
                                let rect = response.rect;
                                let colour = Look {
                                    accent: accent.color(),
                                    ..self.look()
                                }
                                .palette(BASE)
                                .accent;
                                ui.painter().line_segment(
                                    [
                                        rect.left_bottom() + egui::vec2(4., -1.),
                                        rect.right_bottom() - egui::vec2(4., 1.),
                                    ],
                                    egui::Stroke::new(2_f32, colour),
                                );
                            }
                        });
                    }
                });
                settings_card(ui, t("Language", "Språk"), None, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        wiz_ui::radio_value(ui, &mut self.sv, false, "English");
                        wiz_ui::radio_value(ui, &mut self.sv, true, "Svenska");
                    });
                });
                settings_card(ui, t("Layout presets", "Förvalda layouter"), None, |ui| {
                    self.layouts(ui);
                });
                if ui
                    .add(Button::quiet(
                        Icon::Refresh,
                        t("Reset appearance", "Återställ utseendet"),
                    ))
                    .clicked()
                {
                    *self = Self {
                        shortcuts: self.shortcuts.clone(),
                        sv,
                        ..Self::default()
                    };
                }
            }
            "inbox" => {
                settings_card(ui, t("Layout", "Layout"), None, |ui| {
                    wiz_ui::switch(ui, &mut self.sidebar, t("Folder sidebar", "Mappanel"));
                    wiz_ui::switch(ui, &mut self.reading_pane, t("Reading pane", "Läsfönster"));
                    wiz_ui::switch(ui, &mut self.compact, t("Compact rows", "Kompakta rader"));
                });
                settings_card(ui, t("Message list", "Meddelandelista"), None, |ui| {
                    wiz_ui::switch(
                        ui,
                        &mut self.avatars,
                        t("Sender initials", "Avsändarens initialer"),
                    );
                    wiz_ui::switch(
                        ui,
                        &mut self.snippet,
                        t("Message previews", "Förhandsvisning av meddelanden"),
                    );
                    wiz_ui::switch(ui, &mut self.unread_only, t("Unread only", "Endast olästa"));
                });
            }
            "reading" => {
                settings_card(ui, t("Message text", "Meddelandetext"), None, |ui| {
                    level(
                        ui,
                        t("Text size", "Textstorlek"),
                        &mut self.body_size,
                        BODY_SIZE,
                        1.,
                    );
                    level(
                        ui,
                        t("Paragraph spacing", "Styckeavstånd"),
                        &mut self.line_spacing,
                        LINE_SPACING,
                        1.,
                    );
                    level(
                        ui,
                        t("Maximum text width", "Största textbredd"),
                        &mut self.body_width,
                        BODY_WIDTH,
                        10.,
                    );
                });
                settings_card(ui, t("Preview", "Förhandsvisning"), None, |ui| {
                    ui.set_max_width(ui.available_width().min(self.body_width));
                    ui.spacing_mut().item_spacing.y = self.line_spacing;
                    for line in [
                        t("Hi Maya,", "Hej Maya!"),
                        t(
                            "The new sketches are ready. Can we review them after lunch?",
                            "De nya skisserna är klara. Kan vi gå igenom dem efter lunch?",
                        ),
                        t("Thanks, Alex", "Tack, Alex"),
                    ] {
                        ui.label(RichText::new(line).size(self.body_size));
                    }
                });
            }
            "advanced" => {
                settings_card(ui, t("Panel sizes", "Panelstorlekar"), None, |ui| {
                    level(
                        ui,
                        t("Message list width", "Meddelandelistans bredd"),
                        &mut self.list_width,
                        LIST_WIDTH,
                        10.,
                    );
                });
                settings_card(ui, t("Settings cards", "Inställningskort"), None, |ui| {
                    wiz_ui::switch(
                        ui,
                        &mut self.follow_borders,
                        t("Use theme default", "Använd temats standard"),
                    );
                    if !self.follow_borders {
                        wiz_ui::switch(ui, &mut self.borders, t("Show borders", "Visa ramar"));
                    }
                });
            }
            _ => {}
        }
    }
}

fn level(
    ui: &mut Ui,
    label: &str,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    step: f64,
) {
    let title = ui.label(label);
    ui.add(Slider::new(value, range).step(step).unit(" pt"))
        .labelled_by(title.id);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn existing_preferences_keep_their_values_and_fill_missing_fields() {
        let mut prefs: Appearance = serde_json::from_str(r#"{"compact":true,"sv":true}"#).unwrap();
        assert!(prefs.sv && prefs.compact && prefs.snippet && prefs.avatars);
        assert!(prefs.sidebar && prefs.reading_pane && !prefs.unread_only);
        assert_eq!(prefs.list_width, 310.);
        prefs.theme = Theme::LightContrast;
        prefs.accent = Accent::Iris;
        let saved = serde_json::to_string(&prefs).unwrap();
        assert_eq!(prefs, serde_json::from_str(&saved).unwrap());
    }

    #[test]
    fn layout_choices_keep_colours_language_filters_and_frames() {
        let custom = Appearance {
            shortcuts: Default::default(),
            sv: true,
            compact: true,
            snippet: false,
            avatars: false,
            sidebar: false,
            reading_pane: false,
            unread_only: true,
            body_size: 26.,
            line_spacing: 5.,
            body_width: 410.,
            list_width: 475.,
            theme: Theme::HighContrast,
            accent: Accent::Mint,
            follow_borders: false,
            borders: false,
        };
        let standard = Appearance {
            sv: true,
            unread_only: true,
            theme: Theme::HighContrast,
            accent: Accent::Mint,
            follow_borders: false,
            borders: false,
            ..Default::default()
        };
        assert_eq!(custom.with_layout(Layout::Standard), standard);
        for layout in [
            Layout::Standard,
            Layout::Focus,
            Layout::Compact,
            Layout::LargeText,
        ] {
            let mut selected = custom.with_layout(layout);
            assert_eq!(selected.with_layout(Layout::Standard), standard);
            assert_eq!(selected.with_layout(layout), selected);
            selected.normalize();
            assert_eq!(selected, custom.with_layout(layout));
            let saved = serde_json::to_string(&selected).unwrap();
            assert_eq!(selected, serde_json::from_str(&saved).unwrap());
        }
    }

    #[test]
    fn reject_invalid_dimensions_and_preserve_fractional_sizes() {
        let mut prefs = Appearance {
            body_size: f32::NAN,
            body_width: f32::INFINITY,
            list_width: -40.,
            line_spacing: 4.5,
            ..Default::default()
        };
        prefs.normalize();
        assert_eq!(prefs.body_size, 16.);
        assert_eq!(prefs.body_width, 700.);
        assert_eq!(prefs.list_width, 230.);
        assert_eq!(prefs.line_spacing, 4.5);
    }

    #[test]
    fn local_looks_and_borders_are_isolated_between_contexts() {
        let app = egui::Context::default();
        let other = egui::Context::default();
        wiz_ui::configure_product_local(&other, BASE);
        let mut prefs = Appearance {
            theme: Theme::LightContrast,
            accent: Accent::Mint,
            follow_borders: false,
            borders: false,
            ..Default::default()
        };
        prefs.apply(&app);
        assert!(wiz_ui::palette(&app).light);
        assert_eq!(theme::look(&app), prefs.look());
        assert!(!theme::settings_borders(&app));
        assert!(theme::settings_borders(&other));
        assert!(!wiz_ui::palette(&other).light);
        theme::apply_settings_borders(&app, true);
        prefs.apply(&app);
        assert!(!theme::settings_borders(&app));
        prefs.theme = Theme::Dark;
        prefs.follow_borders = true;
        prefs.apply(&app);
        assert!(!wiz_ui::palette(&app).light);
        assert!(theme::settings_borders(&app));
    }

    #[test]
    fn narrow_layout_accepts_mouse_and_keyboard_and_keeps_language_on_reset() {
        let context = egui::Context::default();
        let mut prefs = Appearance {
            theme: Theme::Light,
            ..Default::default()
        };
        prefs.apply(&context);
        let frame = |prefs: &mut Appearance, events| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(440., 760.),
                )),
                events,
                ..Default::default()
            };
            context.run_ui(input, |ui| prefs.show(ui))
        };
        let click = |prefs: &mut Appearance, name: &str| {
            let output = frame(prefs, vec![]);
            let at = output
                .shapes
                .iter()
                .find_map(|shape| match &shape.shape {
                    egui::Shape::Text(t) if t.galley.text() == name => {
                        Some(t.pos + t.galley.size() / 2.)
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("Missing control: {name}"));
            for pressed in [true, false] {
                frame(
                    prefs,
                    vec![
                        egui::Event::PointerMoved(at),
                        egui::Event::PointerButton {
                            pos: at,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: egui::Modifiers::NONE,
                        },
                    ],
                );
            }
        };
        click(&mut prefs, "Focus");
        assert!(!prefs.reading_pane && !prefs.sidebar);
        click(&mut prefs, "Compact");
        assert!(prefs.compact && prefs.reading_pane && prefs.sidebar);
        click(&mut prefs, "Standard");
        assert!(!prefs.compact);
        click(&mut prefs, "Mint");
        assert_eq!(prefs.accent, Accent::Mint);
        let key = |prefs: &mut Appearance, key| {
            let events = [true, false].map(|pressed| egui::Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            });
            frame(prefs, Vec::from(events));
        };
        // Use the keyboard to reach the Inbox tab, then edit a row by pointer.
        key(&mut prefs, egui::Key::Tab);
        key(&mut prefs, egui::Key::Tab);
        frame(&mut prefs, vec![]);
        key(&mut prefs, egui::Key::Space);
        click(&mut prefs, "Compact rows");
        assert!(prefs.compact);
        click(&mut prefs, "Appearance");
        click(&mut prefs, "Svenska");
        assert!(prefs.sv);
        click(&mut prefs, "Stor text");
        assert_eq!(prefs.body_size, 22.);
        assert_eq!(prefs.line_spacing, 14.);
        assert!(prefs.sv && prefs.accent == Accent::Mint);
        click(&mut prefs, "Återställ utseendet");
        assert_eq!(
            prefs,
            Appearance {
                sv: true,
                ..Default::default()
            }
        );
    }

    #[test]
    fn settings_search_opens_a_matching_page_and_handles_no_results() {
        let context = egui::Context::default();
        let mut prefs = Appearance {
            theme: Theme::Dark,
            ..Default::default()
        };
        prefs.apply(&context);
        let frame = |prefs: &mut Appearance, events| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(840., 600.),
                )),
                events,
                ..Default::default()
            };
            let output = context.run_ui(input, |ui| prefs.show(ui));
            output
                .shapes
                .into_iter()
                .filter_map(|s| match s.shape {
                    egui::Shape::Text(t) => Some(t.galley.text().to_owned()),
                    _ => None,
                })
                .collect::<Vec<_>>()
                .join(" ")
        };
        let key = |key, modifiers| egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        };
        frame(&mut prefs, vec![]);
        frame(
            &mut prefs,
            vec![key(egui::Key::F, egui::Modifiers::COMMAND)],
        );
        frame(&mut prefs, vec![egui::Event::Text("spacing".to_string())]);
        assert!(frame(&mut prefs, vec![]).contains("Paragraph spacing"));
        frame(&mut prefs, vec![egui::Event::Text("xyz".to_string())]);
        assert!(frame(&mut prefs, vec![]).contains("No settings match"));
        frame(
            &mut prefs,
            vec![key(egui::Key::Escape, egui::Modifiers::NONE)],
        );
        assert!(frame(&mut prefs, vec![]).contains("Paragraph spacing"));
    }

    #[test]
    fn both_locales_fit_compact_and_desktop_layouts() {
        for width in [340., 560., 800.] {
            for sv in [false, true] {
                let context = egui::Context::default();
                let mut prefs = Appearance {
                    sv,
                    theme: Theme::Light,
                    body_size: 30.,
                    ..Default::default()
                };
                prefs.apply(&context);
                for layout in [
                    Layout::Standard,
                    Layout::Compact,
                    Layout::Focus,
                    Layout::LargeText,
                ] {
                    let mut sample = prefs.with_layout(layout);
                    let input = egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(width, 840.),
                        )),
                        ..Default::default()
                    };
                    let output = context.run_ui(input, |ui| {
                        sample.page(ui, "appearance");
                        assert!(
                            ui.min_rect().width() <= width + 1.,
                            "{width} {layout:?} {sv}"
                        );
                    });
                    let name = if sv { "Stor text" } else { "Large text" };
                    assert!(
                        output.shapes.iter().any(|s| {
                            matches!(&s.shape, egui::Shape::Text(txt) if txt.galley.text() == name)
                        }),
                        "{width} {layout:?} {name}"
                    );
                }
                for page in ["appearance", "inbox", "reading", "advanced", "shortcuts"] {
                    let input = egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(width, 420.),
                        )),
                        ..Default::default()
                    };
                    let output = context.run_ui(input, |ui| {
                        let id = ui.make_persistent_id("mailwiz.appearance.pages");
                        ui.data_mut(|d| d.insert_temp(id, SettingsState::on_page(page)));
                        prefs.show(ui);
                        assert!(
                            ui.min_rect().width() <= width + 1.,
                            "{width} {page} {sv}: {:?}",
                            ui.min_rect()
                        );
                    });
                    assert!(!output.shapes.is_empty());
                }
            }
        }
    }
}
