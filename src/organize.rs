//! Local search, conversation layout, reminders and opt-in organization.
//! No message content can install rules or cause server actions.
mod query;
#[cfg(test)]
mod tests;
mod threads;
use super::{Button, Desk, Folder, Icon, Item, View, egui, now, t};
use egui::{Context, Ui};
pub(super) use query::Query;
use serde::{Deserialize, Serialize};
use wiz_ui::{checkbox, palette, text_edit};

const MAX_RULES: usize = 12;
const DAY: i64 = 86_400;

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Organization {
    conversations: bool,
    rules: Vec<Rule>,
    #[serde(skip)]
    editor: Option<Editor>,
}
#[derive(Clone, Default, Serialize, Deserialize)]
struct Rule {
    account: Option<String>,
    search: String,
    label: String,
    paused: bool,
}
impl Rule {
    fn valid(&self) -> bool {
        !self.label.trim().is_empty()
            && self.label.chars().count() <= 36
            && !self.label.contains(char::is_control)
            && !self.search.contains(char::is_control)
            && self
                .account
                .as_ref()
                .is_none_or(|a| a.len() <= 256 && !a.contains(char::is_control))
            && Query::rule(&self.search).is_some()
    }

    fn accepts(&self, item: &Item, query: &Query) -> bool {
        !item.sent
            && !item.trash
            && item.tag.trim().is_empty()
            && self.account.as_ref().is_none_or(|a| *a == item.account)
            && query.matches(item)
    }
}
#[derive(Default)]
struct Editor {
    draft: Rule,
    remove: Option<usize>,
}

impl Organization {
    pub(crate) fn validate(&self) -> anyhow::Result<()> {
        anyhow::ensure!(
            self.rules.len() <= MAX_RULES && self.rules.iter().all(Rule::valid),
            "Check the number and format of mail rules."
        );
        Ok(())
    }

    pub(crate) fn apply(&self, additions: &mut [Item]) {
        for rule in self.rules.iter().filter(|r| !r.paused) {
            let Some(query) = Query::rule(&rule.search) else {
                continue;
            };
            for item in additions.iter_mut() {
                if rule.accepts(item, &query) {
                    item.tag.clone_from(&rule.label);
                }
            }
        }
    }

    pub(crate) fn group(&self, mail: &[Item], rows: &mut [usize]) {
        if self.conversations && rows.len() > 1 {
            threads::adjacent(mail, rows);
        }
    }

    pub(crate) fn is_open(&self) -> bool {
        self.editor.is_some()
    }
}

impl Desk {
    pub(super) fn organize_filters(&mut self, ui: &mut Ui) -> bool {
        let sv = self.p.appearance.sv;
        let changed = checkbox(
            ui,
            &mut self.p.organize.conversations,
            t(sv, "Group conversations", "Gruppera konversationer"),
        )
        .changed();
        if changed {
            self.dirty();
        }
        if ui
            .add(Button::quiet(
                Icon::Filter,
                t(sv, "Rules and search…", "Regler och sökning…"),
            ))
            .clicked()
        {
            self.open_rules();
            ui.close();
        }
        changed
    }

    fn open_rules(&mut self) {
        self.p.organize.editor = Some(Editor {
            draft: Rule {
                account: self.account.clone(),
                search: self.query.clone(),
                ..Default::default()
            },
            ..Default::default()
        });
    }

    fn use_search(&mut self, text: &str) {
        self.folder(Folder::All);

        self.query = text.to_owned();
    }

    pub(super) fn smart_folders(&mut self, ui: &mut Ui) {
        let sv = self.p.appearance.sv;
        let instant = now();
        let mut due = 0;
        let mut next = None;
        for m in &self.p.mail {
            if m.trash
                || (self.p.appearance.unread_only && m.read)
                || m.follow_up <= 0
                || self.account.as_ref().is_some_and(|a| a != &m.account)
            {
                continue;
            }
            if m.follow_up <= instant {
                due += 1;
            } else {
                next = Some(next.map_or(m.follow_up, |n: i64| n.min(m.follow_up)));
            }
        }
        if let Some(next) = next {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_secs(
                    (next - instant).min(DAY) as u64
                ));
        }
        if crate::ui::nav(
            ui,
            self.folder == Folder::All && self.query == "has:followup",
            Icon::Alarm,
            t(sv, "Follow-up", "Uppföljning"),
            due,
        ) {
            self.use_search("has:followup");
        }
        if due > 0
            && crate::ui::nav(
                ui,
                self.folder == Folder::All && self.query == "is:due",
                Icon::Bell,
                t(sv, "Due now", "Förfaller nu"),
                due,
            )
        {
            self.use_search("is:due");
        }
        if crate::ui::nav(
            ui,
            false,
            Icon::Filter,
            t(sv, "Mail rules", "E-postregler"),
            0,
        ) {
            self.open_rules();
        }
    }

    pub(super) fn follow_up_controls(&mut self, ui: &mut Ui, i: usize) {
        let sv = self.p.appearance.sv;
        let due = self.p.mail[i].follow_up;
        let instant = now();
        let title = t(sv, "Follow up", "Följ upp");
        let mut change = None;
        let mut jump = None;
        let compact = ui.max_rect().width() < 550.;
        let alarm = Button::tab(due > 0, Icon::Alarm, title);
        wiz_ui::button::menu(ui, if compact { alarm.icon_only() } else { alarm }, |ui| {
            ui.label(t(sv, "Remind me here", "Påminn mig här"));
            for (offset, label) in [
                (3600, t(sv, "In one hour", "Om en timme")),
                (DAY, t(sv, "In one day", "Om ett dygn")),
                (7 * DAY, t(sv, "In one week", "Om en vecka")),
            ] {
                if ui.button(label).clicked() {
                    change = Some(instant + offset);
                    ui.close();
                }
            }
            if due > 0 && ui.button(t(sv, "Mark done", "Markera som klar")).clicked() {
                change = Some(0);
                ui.close();
            }
        });
        if (1..=253_402_300_799).contains(&due)
            && let Some(date) = chrono::DateTime::from_timestamp(due, 0)
        {
            let local = date.with_timezone(&chrono::Local);
            let formatted = local.format("%Y-%m-%d %H:%M");
            if due <= instant {
                ui.colored_label(
                    palette(ui.ctx()).warning,
                    format!("{} · {formatted}", t(sv, "Due", "Förfallen")),
                );
            } else {
                ui.label(formatted.to_string());
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_secs(
                        (due - instant).min(DAY) as u64,
                    ));
            }
        }
        if self.p.organize.conversations {
            let thread = Button::quiet(Icon::List, t(sv, "Conversation", "Konversation"));
            wiz_ui::button::menu(
                ui,
                if compact { thread.icon_only() } else { thread },
                |ui| {
                    let visible = self.visible();
                    let members = threads::members(&self.p.mail, &visible, i);
                    ui.set_width((ui.ctx().content_rect().width() - 56.).clamp(170., 340.));
                    ui.label(t(
                        sv,
                        "Matching mail in this folder",
                        "Matchande brev i den här mappen",
                    ));
                    ui.small(t(
                        sv,
                        "Anyone can supply reply headers. Verify the sender.",
                        "Vem som helst kan ange svarshuvuden. Kontrollera avsändaren.",
                    ));
                    if members.len() <= 1 {
                        ui.label(t(sv, "No other replies in view", "Inga andra svar i vyn"));
                    } else {
                        egui::ScrollArea::vertical().max_height(225.).show_rows(
                            ui,
                            32.,
                            members.len(),
                            |ui, range| {
                                for &index in &members[range] {
                                    let d = &self.p.mail[index].data;
                                    let line = format!(
                                        "{} · {} · {}",
                                        crate::ui::date(&d.date, true),
                                        crate::ui::sender(d),
                                        crate::ui::title(d)
                                    );
                                    if ui
                                        .add_sized(
                                            [ui.available_width(), 32.],
                                            egui::Button::selectable(index == i, line).truncate(),
                                        )
                                        .clicked()
                                    {
                                        jump = Some(index);
                                        ui.close();
                                    }
                                }
                            },
                        );
                    }
                },
            );
        }
        if let Some(when) = change {
            self.p.mail[i].follow_up = when;
            self.full = true;
            self.dirty();
        }
        if let Some(index) = jump {
            self.select(index);
        }
    }

    pub(super) fn organize_window(&mut self, ctx: &Context) {
        let Some(mut editor) = self.p.organize.editor.take() else {
            return;
        };
        if self.view != View::Inbox {
            return;
        }
        let sv = self.p.appearance.sv;
        let mut close = false;
        let mut run = None;
        let response = egui::Modal::new("organize".into()).show(ctx,|ui| {
            ui.set_width((ctx.content_rect().width()-60.).clamp(210.,485.));
            ui.horizontal(|ui| {
                ui.add(egui::Label::new(egui::RichText::new(t(sv,"Rules and search","Regler och sökning")).heading()).truncate());
                if ui.add(Button::icon(Icon::Close,t(sv,"Close","Stäng"))).clicked() {
                    close = true;
                }
            });
            egui::ScrollArea::vertical().max_height((ctx.content_rect().height()-110.).max(125.)).show(ui,|ui| {
                ui.spacing_mut().item_spacing.y = 7.;
                let draft = &mut editor.draft;
                ui.label(t(sv,"Search all mail","Sök i all e-post"));
                ui.add(text_edit(ui, &mut draft.search)
                    .desired_width(f32::INFINITY).char_limit(512)
                    .hint_text("subject:\"studio lighting\" OR tag:studio"));
                ui.small(t(sv,"Quote a phrase, use OR between alternatives or exclude a word with -.",
                    "Skriv fraser inom citattecken, OR mellan alternativ eller - före ord som ska uteslutas."));
                ui.small("sender:  from:  to:  cc:  subject:  file:  tag:  body:  account:  on:2026-03  is:unread  has:invite");
                let query = Query::rule(&draft.search);
                let scope = match &draft.account {
                    Some(a) if a.is_empty() => t(sv,"On this device","På den här enheten"),
                    Some(a) => a,
                    None => t(sv,"All accounts","Alla konton"),
                };
                ui.add(egui::Label::new(scope).wrap());
                if self.p.appearance.unread_only {ui.small(t(sv,"Unread only is on.","Endast olästa är aktivt."));}
                if ui.add_enabled(query.is_some(), Button::secondary(Icon::Search,t(sv,"Search","Sök"))).clicked() {
                    run=Some(draft.search.trim().to_owned());
                }
                ui.separator();
                ui.label(t(sv,"Label new matches","Etikett för nya träffar"));
                ui.add(text_edit(ui,&mut draft.label).desired_width(f32::INFINITY).char_limit(36)
                    .hint_text(t(sv,"Label name","Etikettnamn")));
                ui.small(t(sv,"First matching rule wins. Mail headers can be forged. Labels are local.",
                    "Första matchande regeln gäller. Brevhuvuden kan förfalskas. Etiketter sparas lokalt."));
                if !draft.search.trim().is_empty() && query.is_none() {
                    ui.colored_label(palette(ui.ctx()).warning,t(sv,"Check quotes, dates and operators. Use at most 32 terms and 512 bytes.",
                        "Kontrollera citattecken, datum och operatorer. Högst 32 termer och 512 byte."));
                }
                if let Some(test) = &query {
                    let count=self.p.mail.iter().filter(|m| draft.accepts(m,test)).count();
                    ui.small(format!("{} · {count}",t(sv,"Current unlabelled matches (preview only)","Befintliga träffar utan etikett (förhandsvisning)")));
                }
                let org = &mut self.p.organize;
                let mut changed = false;
                if org.rules.len() >= MAX_RULES {
                    ui.small(t(sv,"Remove a rule to add another.","Ta bort en regel för att lägga till en ny."));
                }
                if ui.add_enabled(org.rules.len() < MAX_RULES && draft.valid(),
                    Button::primary(Icon::Plus,t(sv,"Add rule","Lägg till regel"))).clicked() {
                    draft.label = draft.label.trim().into();
                    draft.search = draft.search.trim().into();
                    org.rules.push(draft.clone());
                    draft.search.clear();
                    draft.label.clear();
                    changed = true;
                }
                let mut remove = None;
                for (index,rule) in org.rules.iter_mut().enumerate() {
                    ui.push_id(index, |ui| {
                        ui.separator();
                        let mut enabled = !rule.paused;
                        if checkbox(ui,&mut enabled,&rule.label).changed() {
                            rule.paused = !enabled;
                            changed = true;
                        }
                        ui.add(egui::Label::new(&rule.search).wrap());
                        ui.small(match &rule.account {
                            Some(a) if a.is_empty() => t(sv,"On this device","På den här enheten"),
                            Some(a) => a.as_str(),
                            None => t(sv,"All accounts","Alla konton"),
                        });
                        if editor.remove == Some(index) {
                            ui.horizontal_wrapped(|ui| {
                                if ui.add(Button::secondary(Icon::Trash,t(sv,"Remove rule","Ta bort regel"))).clicked() {
                                    remove = Some(index);
                                }
                                if ui.add(Button::quiet(Icon::Back,t(sv,"Keep","Behåll"))).clicked() {
                                    editor.remove=None;
                                }
                            });
                        } else if ui.add(Button::quiet(Icon::Trash,t(sv,"Remove…","Ta bort…"))).clicked() {
                            editor.remove = Some(index);
                        }
                    });
                }
                if let Some(index) = remove {
                    org.rules.remove(index);
                    editor.remove = None;
                    changed = true;
                }
                if changed {
                    self.dirty();
                }
            });
        });
        if let Some(query) = run {
            self.account = editor.draft.account;
            self.use_search(&query);
        } else if !close && !response.should_close() {
            self.p.organize.editor = Some(editor);
        }
    }
}
