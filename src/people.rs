//! Personal contacts. Only the book lives in the profile. Sender suggestions,
//! searches and uncommitted changes belong to the current view.
use crate::t;
use eframe::egui::{self, Ui};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use wiz_ui::{Button, Empty, Icon, Row, SearchField, fonts, palette};

const CAPACITY: usize = 1000;
const NAME_LIMIT: usize = 96;

#[derive(Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Contact {
    pub name: String,
    pub email: String,
    pub favorite: bool,
}

#[derive(Default, Serialize, Deserialize)]
pub struct Book {
    contacts: Vec<Contact>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Issue {
    Name,
    Email,
    Duplicate,
    Full,
    Missing,
}

impl Issue {
    fn message(self, sv: bool) -> &'static str {
        match self {
            Self::Name => t(
                sv,
                "Use up to 96 visible characters for the name.",
                "Ange högst 96 synliga tecken i namnet.",
            ),
            Self::Email => t(
                sv,
                "Enter one email address, such as mira@example.org.",
                "Ange en e-postadress, till exempel mira@example.org.",
            ),
            Self::Duplicate => t(
                sv,
                "This address is already in People.",
                "E-postadressen finns redan i Kontakter.",
            ),
            Self::Full => t(
                sv,
                "You have 1,000 contacts. Remove one to add another.",
                "Du har 1 000 kontakter. Ta bort en för att lägga till en ny.",
            ),
            Self::Missing => t(
                sv,
                "The contact changed. Open it again.",
                "Kontakten har ändrats. Öppna den igen.",
            ),
        }
    }
}

fn valid_name(name: &str) -> bool {
    name.chars().count() <= NAME_LIMIT
        && !name.chars().any(|c| {
            c.is_control()
                || matches!(c, '\u{ad}' | '\u{61c}' | '\u{200b}'..='\u{200f}'
        | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}')
        })
}

fn valid_email(email: &str) -> bool {
    !email.contains([',', ';', '<', '>']) && mailwiz_delivery::validate_mailbox(email).is_ok()
}

impl Contact {
    fn check(&self) -> Result<(), Issue> {
        if self.name.trim() != self.name || !valid_name(&self.name) {
            return Err(Issue::Name);
        }
        if !valid_email(&self.email) {
            return Err(Issue::Email);
        }
        Ok(())
    }
}

impl Book {
    pub fn validate(&self) -> anyhow::Result<()> {
        anyhow::ensure!(self.contacts.len() <= CAPACITY, "Too many saved contacts");
        let mut seen = HashSet::new();
        for contact in &self.contacts {
            contact
                .check()
                .map_err(|e| anyhow::anyhow!(e.message(false)))?;
            anyhow::ensure!(
                seen.insert(contact.email.to_lowercase()),
                "Duplicate saved contact"
            );
        }
        Ok(())
    }

    pub fn matches(&self, query: &str) -> Vec<&Contact> {
        let query = query.trim().to_lowercase();
        let mut list: Vec<_> = self
            .contacts
            .iter()
            .filter(|c| {
                query.is_empty()
                    || c.name.to_lowercase().contains(&query)
                    || c.email.to_lowercase().contains(&query)
            })
            .collect();
        list.sort_by_cached_key(|c| {
            let label = if c.name.is_empty() { &c.email } else { &c.name };
            (!c.favorite, label.to_lowercase(), c.email.to_lowercase())
        });
        list
    }

    // Validate the replacement before touching the original. Never merge
    // names or replace recipients because a display name happens to match.
    fn save(&mut self, original: Option<&Contact>, mut value: Contact) -> Result<(), Issue> {
        // The text box admits one extra character to detect an oversized
        // paste. Check before trimming so a clipped value cannot pass.
        if value.email.len() > 254 {
            return Err(Issue::Email);
        }
        value.name = value.name.trim_matches(' ').to_owned();
        value.email = value.email.trim_matches(' ').to_owned();
        value.check()?;
        let key = value.email.to_lowercase();
        if self
            .contacts
            .iter()
            .any(|c| Some(c) != original && c.email.to_lowercase() == key)
        {
            return Err(Issue::Duplicate);
        }
        if let Some(old) = original {
            *self
                .contacts
                .iter_mut()
                .find(|c| *c == old)
                .ok_or(Issue::Missing)? = value;
        } else {
            if self.contacts.len() >= CAPACITY {
                return Err(Issue::Full);
            }
            self.contacts.push(value);
        }
        Ok(())
    }

    pub fn demo() -> Self {
        let contacts = [
            ("Mira Lind", "mira", true),
            ("Jonas Bell", "jonas", false),
            ("Studio North", "studio", false),
            ("Lina Zhou", "lina", true),
            ("Eli Anders", "eli", false),
            ("Noah Ellis", "noah", false),
        ]
        .into_iter()
        .map(|(name, local, favorite)| Contact {
            name: name.into(),
            email: format!("{local}@example.org"),
            favorite,
        })
        .collect();
        Self { contacts }
    }
}

#[derive(Default)]
struct Editor {
    original: Option<Contact>,
    draft: Contact,
    problem: Option<Issue>,
    deleting: bool,
}

#[derive(Default)]
pub struct People {
    query: String,
    editor: Option<Editor>,
    epoch: u64,
}

impl People {
    pub fn editing(&self) -> bool {
        self.editor.is_some()
    }
    /// Keep textbox identities separate even when leaving during an edit.
    pub fn leave(&mut self) {
        self.query.clear();
        self.editor = None;
    }

    pub fn escape(&mut self) -> bool {
        if let Some(editor) = &mut self.editor {
            if editor.deleting {
                editor.deleting = false;
            } else {
                self.editor = None;
            }
        } else if !self.query.is_empty() {
            self.query.clear();
        } else {
            return false;
        }
        true
    }

    pub fn start(&mut self, book: &Book, name: &str, email: &str) {
        let email = email.trim_matches(' ');
        let valid = valid_email(email);
        let key = email.to_lowercase();
        let original = book
            .contacts
            .iter()
            .find(|c| c.email.to_lowercase() == key)
            .cloned();
        let draft = original.clone().unwrap_or_else(|| Contact {
            name: if valid_name(name) {
                name.trim().into()
            } else {
                String::new()
            },
            email: if valid { email.into() } else { String::new() },
            favorite: false,
        });
        self.epoch = self.epoch.wrapping_add(1);
        self.editor = Some(Editor {
            original,
            draft,
            problem: (!email.is_empty() && !valid).then_some(Issue::Email),
            deleting: false,
        });
    }

    /// Return a local profile change and the bare address requested for a
    /// new message. The host checks any existing draft before composing.
    pub fn show(&mut self, root: &mut Ui, book: &mut Book, sv: bool) -> (bool, Option<String>) {
        let mut result = (false, None);
        egui::CentralPanel::default().show_inside(root, |ui| {
            let width = ui.available_width().min(810.);
            ui.add_space(12.);
            ui.horizontal_top(|ui| {
                ui.add_space(((ui.available_width() - width) / 2.).max(0.));
                ui.vertical(|ui| {
                    ui.set_width(width);
                    if self.editor.is_some() {
                        result.0 = self.edit(ui, book, sv);
                    } else {
                        result = self.list(ui, book, sv);
                    }
                });
            });
        });
        result
    }

    fn list(&mut self, ui: &mut Ui, book: &mut Book, sv: bool) -> (bool, Option<String>) {
        let tr = |en, sw| t(sv, en, sw);
        ui.horizontal_wrapped(|ui| {
            ui.label(fonts::weight(ui.ctx(), tr("People", "Kontakter"), 680.).size(23.));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add(Button::primary(Icon::Plus, tr("New contact", "Ny kontakt")))
                    .clicked()
                {
                    self.start(book, "", "");
                }
            });
        });
        ui.add_space(10.);
        if book.contacts.is_empty() {
            Empty::new(
                Icon::List,
                tr("No contacts yet", "Inga kontakter än"),
                tr(
                    "Choose New contact or save a sender from a message.",
                    "Välj Ny kontakt eller spara en avsändare från ett brev.",
                ),
            )
            .show(ui);
            return (false, None);
        }
        let search = ui.add(
            SearchField::new(
                &mut self.query,
                tr(
                    "Search names and email addresses",
                    "Sök namn och e-postadresser",
                ),
            )
            .shortcut(),
        );
        if search.changed() {
            self.query.truncate(self.query.floor_char_boundary(512));
        }
        ui.add_space(9.);
        let rows = book.matches(&self.query);
        if rows.is_empty() {
            Empty::new(
                Icon::Search,
                tr("No matching contacts", "Inga matchande kontakter"),
                tr(
                    "Try another name or email address.",
                    "Prova ett annat namn eller en annan e-postadress.",
                ),
            )
            .show(ui);
            return (false, None);
        }
        let mut write = None;
        let mut toggle = None;
        let mut scroll = egui::ScrollArea::vertical()
            .id_salt("people-list")
            .auto_shrink([false, false]);
        if search.changed() {
            scroll = scroll.vertical_scroll_offset(0.);
        }
        ui.spacing_mut().item_spacing.y = 12.;
        let line = egui::Stroke::new(1_f32, palette(ui.ctx()).line);
        scroll.show_rows(ui, 48., rows.len(), |ui, range| {
            for &person in &rows[range] {
                ui.push_id(&person.email, |ui| {
                    // Set this before adding the row. egui measures the
                    // minimum from the cursor, which advances after painting.
                    ui.set_min_height(48.);
                    let name = if person.name.is_empty() {
                        &person.email
                    } else {
                        &person.name
                    };
                    let mut row = Row::new(name);
                    if !person.name.is_empty() {
                        row = row.line(&person.email);
                    }
                    let row = row.clickable().show_with(ui, |ui| {
                        if ui
                            .add(Button::secondary(Icon::Airplane, tr("Write", "Skriv")))
                            .clicked()
                        {
                            write = Some(person.email.clone());
                        }
                        if ui
                            .add(Button::icon(
                                Icon::Edit,
                                tr("Edit contact", "Redigera kontakt"),
                            ))
                            .clicked()
                        {
                            self.start(book, "", &person.email);
                        }
                        let label = if person.favorite {
                            tr("Remove favorite", "Ta bort favorit")
                        } else {
                            tr("Add to favorites", "Lägg till i favoriter")
                        };
                        if ui
                            .add(Button::tab(person.favorite, Icon::Pin, label).icon_only())
                            .clicked()
                        {
                            toggle = Some(person.email.clone());
                        }
                    });
                    if row.response.clicked() {
                        self.start(book, "", &person.email);
                    }
                    let rect = row.response.rect;
                    ui.painter().hline(rect.x_range(), rect.bottom() + 6., line);
                });
            }
        });
        if let Some(email) = toggle
            && let Some(c) = book.contacts.iter_mut().find(|c| c.email == email)
        {
            c.favorite = !c.favorite;
            return (true, None);
        }
        (false, write)
    }

    fn edit(&mut self, ui: &mut Ui, book: &mut Book, sv: bool) -> bool {
        let editor = self.editor.as_mut().unwrap();
        let tr = |en, sw| t(sv, en, sw);
        let title = if editor.original.is_some() {
            tr("Edit contact", "Redigera kontakt")
        } else {
            tr("New contact", "Ny kontakt")
        };
        let mut close = false;
        let mut changed = false;
        egui::ScrollArea::vertical()
            .id_salt(("contact-editor", self.epoch))
            .show(ui, |ui| {
                wiz_ui::card(ui, Some(title), |ui| {
                    ui.spacing_mut().item_spacing.y = 9.;
                    if editor.deleting
                        && let Some(original) = &editor.original
                    {
                        ui.label(tr(
                            "Remove this contact from People?",
                            "Ta bort kontakten från Kontakter?",
                        ));
                        ui.add(egui::Label::new(&original.email).wrap());
                        ui.small(tr(
                            "Messages and saved drafts stay in MailWiz.",
                            "Brev och sparade utkast finns kvar i MailWiz.",
                        ));
                        ui.horizontal_wrapped(|ui| {
                            if ui
                                .add(Button::secondary(
                                    Icon::Trash,
                                    tr("Remove contact", "Ta bort kontakt"),
                                ))
                                .clicked()
                            {
                                let before = book.contacts.len();
                                book.contacts.retain(|c| c != original);
                                changed = before != book.contacts.len();
                                close = true;
                            }
                            if ui
                                .add(Button::quiet(Icon::Back, tr("Keep", "Behåll")))
                                .clicked()
                            {
                                editor.deleting = false;
                            }
                        });
                        return;
                    }
                    let old = editor.original.is_some();
                    for (id, label, value, limit) in [
                        (
                            "name",
                            tr("Name (optional)", "Namn (valfritt)"),
                            &mut editor.draft.name,
                            NAME_LIMIT + 1,
                        ),
                        (
                            "address",
                            tr("Email address", "E-postadress"),
                            &mut editor.draft.email,
                            255,
                        ),
                    ] {
                        let label = ui.label(label);
                        if ui
                            .add(
                                wiz_ui::text_edit(ui, value)
                                    .id_salt((self.epoch, id))
                                    .desired_width(f32::INFINITY)
                                    .char_limit(limit),
                            )
                            .labelled_by(label.id)
                            .changed()
                        {
                            editor.problem = None;
                        }
                    }
                    let address = &editor.draft.email;
                    if !address.is_empty()
                        && ui
                            .painter()
                            .layout_no_wrap(
                                address.clone(),
                                egui::TextStyle::Body.resolve(ui.style()),
                                palette(ui.ctx()).text,
                            )
                            .size()
                            .x
                            > ui.available_width() - 24.
                    {
                        // Keep the entire destination visible for review even
                        // when the single-line editor has scrolled horizontally.
                        ui.add(egui::Label::new(address).wrap());
                    }
                    wiz_ui::checkbox(ui, &mut editor.draft.favorite, tr("Favorite", "Favorit"));
                    if let Some(issue) = editor.problem {
                        ui.colored_label(palette(ui.ctx()).danger, issue.message(sv));
                    }
                    ui.horizontal_wrapped(|ui| {
                        if ui
                            .add(Button::primary(Icon::Check, tr("Save", "Spara")))
                            .clicked()
                        {
                            match book.save(editor.original.as_ref(), editor.draft.clone()) {
                                Ok(()) => {
                                    changed = true;
                                    self.query.clear();
                                    close = true;
                                }
                                Err(issue) => editor.problem = Some(issue),
                            }
                        }
                        if ui
                            .add(Button::quiet(Icon::Close, tr("Cancel", "Avbryt")))
                            .clicked()
                        {
                            close = true;
                        }
                        if old
                            && ui
                                .add(Button::quiet(Icon::Trash, tr("Remove…", "Ta bort…")))
                                .clicked()
                        {
                            editor.deleting = true;
                        }
                    });
                });
            });
        if close {
            self.editor = None;
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn person(name: &str, email: &str, favorite: bool) -> Contact {
        Contact {
            name: name.into(),
            email: email.into(),
            favorite,
        }
    }

    #[test]
    fn search_is_local_case_insensitive_and_favorites_come_first() {
        let mut book = Book::default();
        for contact in [
            person("Anna", "alpha@example.invalid", false),
            person("Zoe", "zoe@example.invalid", true),
            person("Måns", "studio@example.invalid", true),
            person("", "beta@example.invalid", false),
        ] {
            book.save(None, contact).unwrap();
        }
        let found = |q| {
            book.matches(q)
                .into_iter()
                .map(|c| c.email.as_str())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            found("  "),
            [
                "studio@example.invalid",
                "zoe@example.invalid",
                "alpha@example.invalid",
                "beta@example.invalid"
            ]
        );
        assert_eq!(found(" MÅNS "), ["studio@example.invalid"]);
        assert_eq!(found("ADIo"), Vec::<&str>::new());
        assert_eq!(found("UDIo@EXA"), ["studio@example.invalid"]);
        assert!(found("missing").is_empty());
        let bytes = serde_json::to_vec(&book).unwrap();
        let restored: Book = serde_json::from_slice(&bytes).unwrap();
        restored.validate().unwrap();
        assert!(book.contacts == restored.contacts);
    }

    #[test]
    fn malformed_names_and_recipient_lists_stay_out_of_storage() {
        let mut book = Book::default();
        for email in [
            "",
            "a",
            "mira@example.invalid,team@example.invalid",
            "Mira <mira@example.invalid>",
            "mail\u{200b}@example.invalid",
            "mira@example.invalid\r\nCc: team@example.invalid",
            "mira@example.invalid\t",
            "mira@example.invalid;other@example.invalid",
        ] {
            assert_eq!(book.save(None, person("", email, false)), Err(Issue::Email));
        }
        let email = "mira@example.invalid";
        for name in [
            "mira\r\nCc:team",
            "hidden\u{200b}name",
            "test\u{202e}",
            "X\u{2029}",
            "Q\u{2069}",
            &"a".repeat(97),
        ] {
            assert_eq!(
                book.save(None, person(name, email, false)),
                Err(Issue::Name)
            );
        }
        assert!(book.contacts.is_empty());
        let long = "Å".repeat(96);
        book.save(None, person(&long, email, false)).unwrap();
        assert_eq!(book.contacts[0].name, long);
        book.contacts[0].email = "oversize".repeat(50);
        assert!(book.validate().is_err());
    }

    #[test]
    fn edits_are_atomic_when_the_new_address_collides_or_original_changes() {
        let mut book = Book::default();
        let first = person("A", "alpha@example.invalid", true);
        let second = person("B", "beta@example.invalid", false);
        book.save(None, first.clone()).unwrap();
        book.save(None, second.clone()).unwrap();
        let collision = person("Someone", " BETA@EXAMPLE.INVALID ", true);
        assert_eq!(book.save(None, collision.clone()), Err(Issue::Duplicate));
        assert_eq!(book.save(Some(&first), collision), Err(Issue::Duplicate));
        assert!(book.contacts == [first.clone(), second.clone()]);
        let amended = person("A", "other@example.invalid", false);
        book.save(Some(&first), amended.clone()).unwrap();
        assert_eq!(book.save(Some(&first), first.clone()), Err(Issue::Missing));
        assert!(book.contacts == [amended, second]);
        let mut copy = book.contacts[0].clone();
        copy.email.make_ascii_uppercase();
        book.contacts.push(copy);
        assert!(book.validate().is_err());
    }

    #[test]
    fn at_capacity_an_existing_entry_can_still_be_edited() {
        let contacts = (0..CAPACITY)
            .map(|i| person("", &format!("row{i}@example.invalid"), false))
            .collect();
        let mut book = Book { contacts };
        book.validate().unwrap();
        let extra = person("", "another@example.invalid", false);
        assert_eq!(book.save(None, extra.clone()), Err(Issue::Full));
        let old = book.contacts[0].clone();
        book.save(Some(&old), extra).unwrap();
        assert_eq!(book.contacts.len(), CAPACITY);
        book.contacts.push(old);
        assert!(book.validate().is_err());
    }

    #[test]
    fn saving_a_sender_requires_review_and_keeps_an_existing_name() {
        let book = Book::demo();
        let mut view = People {
            query: "old search".into(),
            ..Default::default()
        };
        view.start(&book, "Untrusted", "MIRA@EXAMPLE.ORG");
        let editor = view.editor.as_mut().unwrap();
        assert_eq!(editor.draft.name, "Mira Lind");
        assert!(editor.draft.favorite);
        editor.draft.name = "Discard me".into();
        editor.deleting = true;
        assert!(view.escape());
        assert!(!view.editor.as_ref().unwrap().deleting);
        assert!(view.escape() && view.editor.is_none());
        assert_eq!(view.query, "old search");
        assert!(view.escape() && view.query.is_empty());
        assert!(!view.escape());
        let epoch = view.epoch;
        view.start(&book, "\u{202e}cn", "new@example.invalid");
        assert!(view.editor.as_ref().unwrap().draft.name.is_empty());
        view.leave();
        view.start(
            &book,
            "Sample",
            "another@example.invalid,other@example.invalid",
        );
        assert_ne!(view.epoch, epoch);
        assert!(view.editor.as_ref().unwrap().draft.email.is_empty());
        view.leave();
        assert!(view.editor.is_none());
        assert_eq!(book.matches("mira")[0].name, "Mira Lind");
        assert!(book.matches("new@example.invalid").is_empty());
    }

    #[test]
    fn contact_editor_saves_only_on_click_and_removal_requires_confirmation() {
        let ctx = egui::Context::default();
        let mut view = People::default();
        let mut book = Book::default();
        view.start(&book, "Example", "demo@example.invalid");
        let click = |view: &mut People, book: &mut Book, name: &str| {
            let mut action = (false, None);
            let mut frame = |events| {
                ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(640., 500.),
                        )),
                        events,
                        ..Default::default()
                    },
                    |ui| action = view.show(ui, book, false),
                )
            };
            let out = frame(vec![]);
            let pos = out
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Text(txt) if txt.galley.text() == name => {
                        Some(txt.pos + txt.galley.size() / 2.)
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("Missing {name}"));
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
            action
        };
        assert!(book.contacts.is_empty());
        assert_eq!(click(&mut view, &mut book, "Save"), (true, None));
        assert_eq!(book.contacts.len(), 1);
        assert_eq!(
            click(&mut view, &mut book, "Write"),
            (false, Some("demo@example.invalid".into()))
        );
        view.start(&book, "", "demo@example.invalid");
        assert_eq!(click(&mut view, &mut book, "Remove…"), (false, None));
        assert_eq!(book.contacts.len(), 1);
        assert_eq!(click(&mut view, &mut book, "Keep"), (false, None));
        assert_eq!(click(&mut view, &mut book, "Remove…"), (false, None));
        assert_eq!(click(&mut view, &mut book, "Remove contact"), (true, None));
        assert!(book.contacts.is_empty());
    }

    #[test]
    fn compact_and_wide_contacts_work_in_both_languages() {
        for sv in [true, false] {
            for width in [340., 800., 1230.] {
                let context = egui::Context::default();
                let mut book = Book::demo();
                book.save(
                    None,
                    person(
                        &"Å".repeat(NAME_LIMIT),
                        &format!("{}@example.invalid", "t".repeat(62)),
                        true,
                    ),
                )
                .unwrap();
                let mut ui = People::default();
                for scene in 0..5 {
                    match scene {
                        1 => ui.query = "no match".into(),
                        2 => ui.start(&book, "", ""),
                        3 => ui.start(&book, "", "mira@example.org"),
                        4 => ui.editor.as_mut().unwrap().deleting = true,
                        _ => {}
                    }
                    let output = context.run_ui(
                        egui::RawInput {
                            screen_rect: Some(egui::Rect::from_min_size(
                                egui::Pos2::ZERO,
                                egui::vec2(width, 420.),
                            )),
                            ..Default::default()
                        },
                        |root| {
                            assert_eq!(ui.show(root, &mut book, sv), (false, None));
                            assert!(
                                root.min_rect().width() <= width + 1.,
                                "{sv} {scene} {:?}",
                                root.min_rect()
                            );
                        },
                    );
                    assert!(!output.shapes.is_empty());
                    if scene == 0 {
                        let tops: Vec<_> = output
                            .shapes
                            .iter()
                            .filter_map(|s| match &s.shape {
                                egui::Shape::Text(txt)
                                    if matches!(txt.galley.text(), "Mira Lind" | "Lina Zhou") =>
                                {
                                    Some(txt.pos.y)
                                }
                                _ => None,
                            })
                            .collect();
                        assert_eq!(tops.len(), 2);
                        assert!(((tops[1] - tops[0]).abs() - 60.).abs() <= 1., "{tops:?}");
                    }
                }
            }
        }
    }
}
