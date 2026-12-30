//! Keyboard actions and searchable navigation. Only validated overrides live in the profile.
use crate::{Confirm, Desk, Folder, View, t};
use eframe::egui::{self, Context, Event, Id, Key, Modifiers, Ui};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use wiz_ui::{
    Button, Icon, Row, SearchField, palette,
    settings::{SettingsPage, settings_card},
};

#[derive(Clone, Copy)]
enum Action {
    Palette,
    Search,
    Open,
    Go(View),
    Folder(Folder),
    Reply(bool),
    Sidebar,
    Pane,
    Density,
}

#[derive(Clone, Copy)]
struct Command {
    id: &'static str,
    en: &'static str,
    sv: &'static str,
    icon: Icon,
    default: Option<Key>,
    action: Action,
}

impl Command {
    fn title(self, sv: bool) -> &'static str {
        t(sv, self.en, self.sv)
    }
    fn fixed(self) -> bool {
        matches!(
            self.action,
            Action::Palette | Action::Search | Action::Go(View::Appearance)
        )
    }
}

const fn entry(
    id: &'static str,
    en: &'static str,
    sv: &'static str,
    icon: Icon,
    default: Option<Key>,
    action: Action,
) -> Command {
    Command {
        id,
        en,
        sv,
        icon,
        default,
        action,
    }
}

const PALETTE: Command = entry(
    "commands",
    "Find a command",
    "Sök kommando",
    Icon::Keyboard,
    Some(Key::K),
    Action::Palette,
);
const COMMANDS: &[Command] = &[
    PALETTE,
    entry(
        "compose",
        "Compose or resume draft",
        "Skriv eller fortsätt med utkast",
        Icon::Edit,
        Some(Key::N),
        Action::Go(View::Compose),
    ),
    entry(
        "search",
        "Search mail",
        "Sök e-post",
        Icon::Search,
        Some(Key::F),
        Action::Search,
    ),
    entry(
        "reply",
        "Reply",
        "Svara",
        Icon::Back,
        Some(Key::R),
        Action::Reply(false),
    ),
    entry(
        "forward",
        "Forward",
        "Vidarebefordra",
        Icon::Forward,
        None,
        Action::Reply(true),
    ),
    entry(
        "open",
        "Open mail or calendar file",
        "Öppna brev eller kalenderfil",
        Icon::Open,
        Some(Key::O),
        Action::Open,
    ),
    entry(
        "mail",
        "Mail",
        "E-post",
        Icon::List,
        Some(Key::Num1),
        Action::Go(View::Inbox),
    ),
    entry(
        "calendar",
        "Calendar",
        "Kalender",
        Icon::Calendar,
        Some(Key::Num2),
        Action::Go(View::Calendar),
    ),
    entry(
        "people",
        "People",
        "Kontakter",
        Icon::Index,
        Some(Key::Num3),
        Action::Go(View::People),
    ),
    entry(
        "accounts",
        "Accounts",
        "Konton",
        Icon::Network,
        Some(Key::Num4),
        Action::Go(View::Accounts),
    ),
    entry(
        "settings",
        "Settings",
        "Inställningar",
        Icon::Settings,
        Some(Key::Comma),
        Action::Go(View::Appearance),
    ),
    entry(
        "inbox",
        "Inbox",
        "Inkorg",
        Icon::Folder,
        None,
        Action::Folder(Folder::Inbox),
    ),
    entry(
        "starred",
        "Starred",
        "Stjärnmärkta",
        Icon::Pin,
        None,
        Action::Folder(Folder::Starred),
    ),
    entry(
        "sent",
        "Sent",
        "Skickat",
        Icon::Airplane,
        None,
        Action::Folder(Folder::Sent),
    ),
    entry(
        "archive",
        "Archive folder",
        "Arkivmapp",
        Icon::Archive,
        None,
        Action::Folder(Folder::Archive),
    ),
    entry(
        "snoozed",
        "Snoozed",
        "Pausade",
        Icon::Alarm,
        None,
        Action::Folder(Folder::Snoozed),
    ),
    entry(
        "all",
        "All mail",
        "All e-post",
        Icon::List,
        None,
        Action::Folder(Folder::All),
    ),
    entry(
        "trash",
        "Trash folder",
        "Papperskorg",
        Icon::Trash,
        None,
        Action::Folder(Folder::Trash),
    ),
    entry(
        "sidebar",
        "Toggle folder sidebar",
        "Visa eller dölj mappanel",
        Icon::Folder,
        None,
        Action::Sidebar,
    ),
    entry(
        "pane",
        "Toggle reading pane",
        "Visa eller dölj läsfönster",
        Icon::View,
        None,
        Action::Pane,
    ),
    entry(
        "density",
        "Toggle compact rows",
        "Växla kompakta rader",
        Icon::List,
        None,
        Action::Density,
    ),
];

const MODIFIER: &str = if cfg!(target_os = "macos") {
    "⌘"
} else {
    "Ctrl+"
};
const ALLOWED: &[Key] = &[
    Key::Num1,
    Key::Num2,
    Key::Num3,
    Key::Num4,
    Key::Num5,
    Key::Num6,
    Key::Num7,
    Key::Num8,
    Key::Num9,
    Key::B,
    Key::D,
    Key::E,
    Key::G,
    Key::I,
    Key::J,
    Key::L,
    Key::N,
    Key::O,
    Key::P,
    Key::R,
    Key::T,
    Key::U,
];

fn caption(key: Option<Key>, sv: bool) -> String {
    key.map_or_else(
        || t(sv, "Off", "Av").into(),
        |k| format!("{MODIFIER}{}", k.symbol_or_name()),
    )
}

pub(super) fn page(sv: bool) -> SettingsPage<'static> {
    SettingsPage {
        id: "shortcuts",
        title: t(sv, "Shortcuts", "Kortkommandon"),
        keywords: &[
            "commands",
            "search",
            "command palette",
            "keyboard",
            "hotkey",
            "bindings",
            "Ctrl",
            "remap",
            "reset",
            "tangentbord",
            "snabbtangent",
            "kommandon",
            "sök",
            "återställ",
        ],
    }
}

/// Overrides use stable IDs and logical key names, with an empty value to disable.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub(super) struct Bindings(BTreeMap<String, String>);

impl Bindings {
    fn key(&self, cmd: Command) -> Option<Key> {
        self.0
            .get(cmd.id)
            .map_or(cmd.default, |value| Key::from_name(value))
    }
    fn owner(&self, key: Key) -> Option<Command> {
        COMMANDS.iter().copied().find(|&c| self.key(c) == Some(key))
    }
    pub(super) fn normalize(&mut self) {
        self.0.retain(|id, key| {
            COMMANDS.iter().any(|c| c.id == id && !c.fixed())
                && (key.is_empty() || ALLOWED.iter().any(|k| k.name() == key))
        });
        // A corrupt mapping must never make one key trigger two actions.
        let mut keys = HashSet::new();
        if COMMANDS
            .iter()
            .any(|&cmd| self.key(cmd).is_some_and(|k| !keys.insert(k)))
        {
            self.0.clear();
        }
    }
    fn assign(&mut self, cmd: Command, key: Option<Key>) {
        if cmd.fixed()
            || key.is_some_and(|k| {
                !ALLOWED.contains(&k) || self.owner(k).is_some_and(|other| other.id != cmd.id)
            })
        {
            return;
        }
        if cmd.default == key {
            self.0.remove(cmd.id);
        } else {
            self.0
                .insert(cmd.id.into(), key.map_or("", |k| k.name()).into());
        }
    }
    pub(super) fn settings(&mut self, ui: &mut Ui, sv: bool) {
        settings_card(
            ui,
            t(sv, "Keyboard shortcuts", "Kortkommandon"),
            Some(t(
                sv,
                "Free a key by selecting Off. Search follows the current view.",
                "Välj Av för att frigöra en tangent. Sökning följer den aktuella vyn.",
            )),
            |ui| {
                if ui
                    .add_enabled(
                        !self.0.is_empty(),
                        Button::quiet(
                            Icon::Refresh,
                            t(sv, "Reset shortcuts", "Återställ kortkommandon"),
                        ),
                    )
                    .clicked()
                {
                    self.0.clear();
                }
                for &cmd in COMMANDS {
                    let key = self.key(cmd);
                    let name = cmd.title(sv);
                    ui.push_id(cmd.id, |ui| {
                        Row::new(name).show_with(ui, |ui| {
                            if cmd.fixed() {
                                ui.label(
                                    egui::RichText::new(caption(key, sv))
                                        .color(palette(ui.ctx()).muted),
                                );
                                return;
                            }
                            egui::ComboBox::from_id_salt("binding")
                                .selected_text(caption(key, sv))
                                .width(92.)
                                .show_ui(ui, |ui| {
                                    if ui
                                        .selectable_label(key.is_none(), t(sv, "Off", "Av"))
                                        .clicked()
                                    {
                                        self.assign(cmd, None);
                                    }
                                    for &k in ALLOWED {
                                        let chosen = Some(k) == key;
                                        let owner = self.owner(k);
                                        if let Some(other) = owner
                                            && !chosen
                                        {
                                            ui.add_enabled(
                                                false,
                                                egui::Label::new(caption(Some(k), sv)),
                                            )
                                            .on_disabled_hover_text(other.title(sv));
                                        } else if ui
                                            .selectable_label(chosen, caption(Some(k), sv))
                                            .clicked()
                                        {
                                            self.assign(cmd, Some(k));
                                        }
                                    }
                                })
                                .response
                                .on_hover_text(name);
                        });
                    });
                }
            },
        );
    }
}

/// Prefer exact titles and word prefixes. Fall back to ordered initials and
/// missing letters. Only static local labels participate in this search.
fn score(query: &str, title: &str) -> Option<usize> {
    let title = title.to_lowercase();
    if query == title {
        return Some(0);
    }
    if title.starts_with(query) {
        return Some(1);
    }
    if title.contains(query) {
        return Some(2);
    }
    let mut letters = title.chars();
    let mut cost = 3;
    for c in query.chars().filter(|c| !c.is_whitespace()) {
        cost += letters.position(|v| v == c)?;
    }
    Some(cost)
}

#[derive(Default, Clone)]
struct Palette {
    query: String,
    cursor: usize,
    fresh: bool,
    message: Option<String>,
    epoch: u64,
}

fn palette_id() -> Id {
    Id::new("mailwiz.commands")
}

impl Palette {
    fn open(ctx: &Context, selected: Option<String>) {
        let state = Self {
            fresh: true,
            message: selected,
            epoch: ctx.cumulative_frame_nr(),
            ..Default::default()
        };
        // Defer focus until the search widget exists in the accessibility tree.
        ctx.data_mut(|d| d.insert_temp(palette_id(), state));
        ctx.request_repaint();
    }
    fn search_id(&self) -> Id {
        palette_id().with(("find", self.epoch))
    }
    fn show(&mut self, ctx: &Context, desk: &Desk) -> Option<Command> {
        let sv = desk.p.appearance.sv;
        let mut activate = None;
        let mut close = false;
        let (up, down, enter) = ctx.input_mut(|input| {
            (
                input.consume_key(Modifiers::NONE, Key::ArrowUp),
                input.consume_key(Modifiers::NONE, Key::ArrowDown),
                input.consume_key(Modifiers::NONE, Key::Enter),
            )
        });
        let modal = egui::Modal::new(palette_id()).show(ctx, |ui| {
            ui.set_width((ctx.content_rect().width() - 56.).clamp(172., 500.));
            ui.spacing_mut().item_spacing.y = 5.;
            ui.horizontal(|ui| {
                ui.heading(PALETTE.title(sv));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    close = ui
                        .add(Button::icon(Icon::Close, t(sv, "Close", "Stäng")))
                        .clicked();
                });
            });
            let id = self.search_id();
            // The modal's initial sizing pass can release text focus. Reacquire
            // it when no control owns it, while preserving Tab navigation.
            if self.fresh || ui.memory(|m| m.focused().is_none()) {
                ui.memory_mut(|m| m.request_focus(id));
                self.fresh = false;
            }
            let search = ui.add(
                SearchField::new(&mut self.query, t(sv, "Search commands", "Sök kommandon")).id(id),
            );
            if ui.memory(|m| m.focused().is_none()) {
                search.request_focus();
            }
            if search.changed() {
                self.cursor = 0;
                self.query.truncate(self.query.floor_char_boundary(160));
            }
            let query = self.query.trim().to_lowercase();
            let mut rows: Vec<_> = COMMANDS
                .iter()
                .copied()
                .filter(|c| {
                    !matches!(c.action, Action::Palette)
                        && desk.available(c.action, self.message.as_deref())
                })
                .filter_map(|cmd| {
                    let rank = score(&query, cmd.title(sv))
                        .or_else(|| score(&query, cmd.title(!sv)).map(|n| n + 100))?;
                    Some((rank, cmd))
                })
                .collect();
            rows.sort_by_key(|r| r.0);
            let count = rows.len();
            self.cursor = self.cursor.min(count.saturating_sub(1));
            if count != 0 {
                if up {
                    self.cursor = (self.cursor + count - 1) % count;
                }
                if down {
                    self.cursor = (self.cursor + 1) % count;
                }
                if enter {
                    activate = Some(rows[self.cursor].1);
                }
                if up || down || enter {
                    search.request_focus();
                }
            }
            let height = (ctx.content_rect().height() - 162.).clamp(50., 342.);
            egui::ScrollArea::vertical()
                .max_height(height)
                .min_scrolled_height(40.)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    if rows.is_empty() {
                        ui.add_space(12.);
                        ui.label(t(sv, "No matching command", "Inga matchande kommandon"));
                    }
                    for (idx, (_, cmd)) in rows.into_iter().enumerate() {
                        let chosen = self.cursor == idx;
                        let response = ui
                            .push_id(cmd.id, |ui| {
                                Row::new(cmd.title(sv))
                                    .icon(cmd.icon)
                                    .chosen(chosen)
                                    .clickable()
                                    .show_with(ui, |ui| {
                                        if let Some(key) = desk.p.appearance.shortcuts.key(cmd) {
                                            ui.label(
                                                egui::RichText::new(caption(Some(key), sv))
                                                    .small()
                                                    .color(palette(ctx).muted),
                                            );
                                        }
                                    })
                                    .response
                            })
                            .inner;
                        if response.clicked() {
                            activate = Some(cmd);
                        }
                        if chosen && (up || down || search.changed()) {
                            response.scroll_to_me(None)
                        }
                    }
                });
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                ui.small(t(sv, "↑ ↓ Select", "↑ ↓ Välj"));
                ui.small(t(sv, "Enter Run", "Retur Kör"));
                ui.small(t(sv, "Esc Close", "Esc Stäng"));
            });
        });
        if close || modal.should_close() || activate.is_some() {
            ctx.memory_mut(|m| m.surrender_focus(self.search_id()));
            ctx.request_repaint();
            activate
        } else {
            ctx.data_mut(|d| d.insert_temp(palette_id(), self.clone()));
            None
        }
    }
}

fn shortcut(event: &Event) -> Option<Key> {
    if let Event::Key {
        key,
        modifiers,
        pressed: true,
        repeat: false,
        ..
    } = event
        && modifiers.command
        && !modifiers.alt
        && !modifiers.shift
        && !(modifiers.mac_cmd && modifiers.ctrl)
    {
        Some(*key)
    } else {
        None
    }
}

impl Desk {
    fn commands_blocked(&self) -> bool {
        self.confirm != Confirm::None
            || self.pending_send.is_some()
            || self.people.editing()
            || self.calendar_dialog.is_some()
            || self.p.agenda.reviewing()
            || self.p.organize.is_open()
            || self.migration.is_some()
            || self.view == View::Accounts && self.login.in_progress()
    }
    fn command_target(&self) -> Option<&str> {
        (self.view == View::Inbox)
            .then_some(self.selected)
            .flatten()
            .and_then(|i| self.p.mail.get(i))
            .map(|m| m.key.as_str())
    }
    fn available(&self, action: Action, message: Option<&str>) -> bool {
        match action {
            Action::Reply(_) => message.is_some() && self.command_target() == message,
            Action::Open => self.job.is_none(),
            _ => true,
        }
    }
    fn run_command(&mut self, ctx: &Context, c: Command) {
        match c.action {
            Action::Palette => Palette::open(ctx, self.command_target().map(str::to_owned)),
            Action::Search => {
                self.go(View::Inbox);
                self.focus_search = true;
            }
            Action::Open => self.choose(ctx),
            Action::Go(v) => self.go(v),
            Action::Folder(f) => self.folder(f),
            Action::Reply(forward) => {
                if let Some(i) = self.selected {
                    self.reply(i, forward)
                }
            }
            Action::Sidebar | Action::Pane | Action::Density => {
                let prefs = &mut self.p.appearance;
                match c.action {
                    Action::Sidebar => prefs.sidebar = !prefs.sidebar,
                    Action::Pane => prefs.reading_pane = !prefs.reading_pane,
                    _ => prefs.compact = !prefs.compact,
                }
                self.dirty();
            }
        }
        ctx.request_repaint();
    }
    #[cfg(debug_assertions)]
    pub(super) fn demo_commands(&self, ctx: &Context) {
        if self.demo {
            Palette::open(ctx, self.command_target().map(str::to_owned));
        }
    }

    pub(super) fn command_button(&self, ui: &mut Ui) {
        let sv = self.p.appearance.sv;
        let label = format!("{}  {}", PALETTE.title(sv), caption(PALETTE.default, sv));
        if ui
            .add_enabled(
                !self.commands_blocked(),
                Button::icon(Icon::Keyboard, &label),
            )
            .clicked()
        {
            Palette::open(ui.ctx(), self.command_target().map(str::to_owned));
        }
    }
    // Before the main panels. Only consume an exact first press. Local search,
    // popups, contact drafts and the existing Escape/undo rules keep priority.
    pub(super) fn command_input(&mut self, ctx: &Context) -> bool {
        if ctx.data(|d| d.get_temp::<Palette>(palette_id()).is_some()) {
            if ctx.input_mut(|i| {
                i.consume_key(Modifiers::NONE, Key::Escape)
                    || i.consume_key(Modifiers::COMMAND, Key::K)
            }) {
                ctx.data_mut(|d| d.remove::<Palette>(palette_id()));
                ctx.memory_mut(|m| m.stop_text_input());
                ctx.request_repaint();
            }
            return true;
        }
        if self.commands_blocked()
            || egui::Popup::is_any_open(ctx)
            || ctx.memory(|m| m.top_modal_layer().is_some())
        {
            return false;
        }
        let editing = ctx.text_edit_focused();
        let pressed = ctx.input(|i| i.events.iter().find_map(shortcut));
        let Some(key) = pressed else {
            return editing;
        };
        if key == Key::F && matches!(self.view, View::People | View::Appearance) {
            // SearchField and DesignWiz settings own Ctrl+F on these pages.
            return true;
        }
        if editing && !(key == Key::F && self.view == View::Inbox) {
            return true;
        }
        let Some(c) = self.p.appearance.shortcuts.owner(key) else {
            return false;
        };
        if self.available(c.action, self.command_target()) {
            ctx.input_mut(|i| i.events.retain(|e| shortcut(e) != Some(key)));
            self.run_command(ctx, c);
        }
        true
    }
    pub(super) fn command_overlay(&mut self, ctx: &Context) {
        let Some(mut state) = ctx.data_mut(|d| d.remove_temp::<Palette>(palette_id())) else {
            return;
        };
        if self.commands_blocked() || ctx.input(|i| i.viewport().close_requested()) {
            ctx.memory_mut(|m| m.surrender_focus(state.search_id()));
            return;
        }
        if let Some(cmd) = state.show(ctx, self) {
            self.run_command(ctx, cmd);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Pos2, RawInput, Rect, vec2};

    fn cmd(id: &str) -> Command {
        COMMANDS.iter().find(|c| c.id == id).copied().unwrap()
    }
    fn key(key: Key, modifiers: Modifiers) -> Event {
        Event::Key {
            key,
            modifiers,
            physical_key: None,
            pressed: true,
            repeat: false,
        }
    }
    fn chord(key_code: Key) -> Event {
        key(key_code, Modifiers::COMMAND)
    }
    fn frame(ctx: &Context, desk: &mut Desk, mut events: Vec<Event>) -> egui::FullOutput {
        // The integration infers repeats from key state in consecutive frames.
        // Simulate taps including their releases when reopening the palette.
        let releases: Vec<_> = events
            .iter()
            .filter_map(|event| {
                if let Event::Key { key, modifiers, .. } = event {
                    Some(Event::Key {
                        key: *key,
                        modifiers: *modifiers,
                        physical_key: None,
                        pressed: false,
                        repeat: false,
                    })
                } else {
                    None
                }
            })
            .collect();
        events.extend(releases);
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(440., 495.))),
            events,
            ..Default::default()
        };
        ctx.run_ui(input, |ui| {
            desk.shortcut(ui);
            desk.command_overlay(ui.ctx());
        })
    }

    #[test]
    fn opening_after_the_last_panel_defers_focus_to_the_overlay() {
        let ctx = Context::default();
        let _ = ctx.run_ui(RawInput::default(), |ui| {
            Palette::open(ui.ctx(), None);
            assert!(ui.memory(|m| m.focused().is_none()));
        });
    }

    #[test]
    fn overrides_round_trip_and_reject_duplicates_or_unsafe_keys() {
        let mut b = Bindings::default();
        for &c in COMMANDS {
            if let Some(k) = c.default {
                assert_eq!(b.owner(k).unwrap().id, c.id);
                assert!(ALLOWED.contains(&k) || c.fixed());
            }
        }
        let compose = cmd("compose");
        b.assign(compose, Some(Key::Num1));
        b.assign(compose, Some(Key::X));
        b.assign(PALETTE, None);
        assert!(b.0.is_empty());
        b.assign(compose, None);
        b.assign(cmd("sent"), Some(Key::N));
        let json = serde_json::to_string(&b).unwrap();
        let mut read: Bindings = serde_json::from_str(&json).unwrap();
        read.normalize();
        assert_eq!(read, b);
        assert!(read.key(compose).is_none());
        assert_eq!(read.owner(Key::N).unwrap().id, "sent");
        let mut bad: Bindings =
            serde_json::from_str(r#"{"compose":"K","settings":"","reply":"Delete","bogus":"G"}"#)
                .unwrap();
        bad.normalize();
        assert_eq!(bad, Bindings::default());
        bad.0.insert("compose".into(), "O".into());
        bad.normalize();
        assert_eq!(bad, Bindings::default());
    }

    #[test]
    fn exact_shortcuts_ignore_repeats_and_extra_modifiers() {
        assert_eq!(shortcut(&chord(Key::K)), Some(Key::K));
        for mods in [
            Modifiers::NONE,
            Modifiers::COMMAND | Modifiers::SHIFT,
            Modifiers::COMMAND | Modifiers::ALT,
        ] {
            assert_eq!(shortcut(&key(Key::K, mods)), None);
        }
        let mut repeated = chord(Key::K);
        if let Event::Key { repeat, .. } = &mut repeated {
            *repeat = true;
        }
        assert_eq!(shortcut(&repeated), None);
    }

    #[test]
    fn swedish_query_and_arrow_selection_in_a_narrow_palette() {
        let ctx = Context::default();
        let mut desk = Desk::new(&ctx, true, View::Inbox);
        desk.p.appearance.sv = true;
        frame(&ctx, &mut desk, vec![chord(Key::K)]);
        frame(&ctx, &mut desk, vec![]);
        frame(&ctx, &mut desk, vec![Event::Text("KLNDR".into())]);
        assert_eq!(
            ctx.data(|d| d.get_temp::<Palette>(palette_id()).unwrap().query),
            "KLNDR"
        );
        frame(&ctx, &mut desk, vec![key(Key::Enter, Modifiers::NONE)]);
        assert!(desk.view == View::Calendar);
        assert!(ctx.data(|d| d.get_temp::<Palette>(palette_id()).is_none()));
        frame(&ctx, &mut desk, vec![]);
        frame(&ctx, &mut desk, vec![chord(Key::K)]);
        frame(&ctx, &mut desk, vec![]);
        frame(&ctx, &mut desk, vec![key(Key::ArrowDown, Modifiers::NONE)]);
        assert_eq!(
            ctx.data(|d| d.get_temp::<Palette>(palette_id()).unwrap().cursor),
            1
        );
        frame(&ctx, &mut desk, vec![key(Key::Escape, Modifiers::NONE)]);
        assert!(desk.view == View::Calendar);
        assert!(ctx.data(|d| d.get_temp::<Palette>(palette_id()).is_none()));
    }

    #[test]
    fn confirmations_text_fields_and_local_review_keep_priority() {
        let ctx = Context::default();
        let mut desk = Desk::new(&ctx, true, View::Compose);
        desk.confirm = Confirm::Send;
        frame(&ctx, &mut desk, vec![chord(Key::K), chord(Key::Num1)]);
        assert!(desk.view == View::Compose && desk.confirm == Confirm::Send);
        assert!(ctx.data(|d| d.get_temp::<Palette>(palette_id()).is_none()));
        desk.confirm = Confirm::None;
        let mut body = String::from("sample");
        let _ = ctx.run_ui(Default::default(), |ui| {
            ui.text_edit_singleline(&mut body).request_focus();
        });
        assert!(ctx.text_edit_focused());
        frame(&ctx, &mut desk, vec![chord(Key::Num2)]);
        assert!(desk.view == View::Compose);
        desk.go(View::People);
        desk.people
            .start(&desk.p.book, "Example", "sample@example.invalid");
        frame(&ctx, &mut desk, vec![chord(Key::N)]);
        assert!(desk.view == View::People && desk.people.editing());
    }

    #[test]
    fn missing_result_and_changed_selection_never_target_another_message() {
        let ctx = Context::default();
        let mut desk = Desk::fixture(&ctx, View::Inbox);
        desk.selected = Some(0);
        let marker = desk.command_target().unwrap().to_string();
        desk.selected = None;
        assert!(!desk.available(Action::Reply(false), Some(&marker)));
        frame(&ctx, &mut desk, vec![chord(Key::K)]);
        frame(&ctx, &mut desk, vec![]);
        frame(&ctx, &mut desk, vec![Event::Text("xyzzy".into())]);
        frame(&ctx, &mut desk, vec![key(Key::Enter, Modifiers::NONE)]);
        assert!(desk.view == View::Inbox);
        assert!(ctx.data(|d| d.get_temp::<Palette>(palette_id()).is_some()));
        assert!(desk.job.is_none() && desk.p.draft.empty());
    }

    #[test]
    fn both_locales_fit_shortcut_settings_at_phone_width() {
        for sv in [true, false] {
            let ctx = Context::default();
            let _ = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(335., 840.))),
                    ..Default::default()
                },
                |ui| {
                    let mut b = Bindings::default();
                    b.settings(ui, sv);
                    assert!(ui.min_rect().width() <= 336.);
                },
            );
        }
    }
}
