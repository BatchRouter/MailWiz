#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]
mod account_import;
mod accounts;
mod appearance;
mod calendar_files;
mod calendar_sync;
#[cfg(debug_assertions)]
mod captures;
mod commands;
mod demo;
mod forms;
mod jobs;
mod organize;
mod people;
#[cfg(any(target_os = "linux", target_os = "macos"))]
mod portable_store;
mod read;
mod reading_tools;
mod refresh;
mod remember;
mod remote;
mod sandbox;
#[cfg(test)]
mod startup_tests;
mod store;
mod submission;
mod thunderbird;
mod vault;
use submission::Submission;
mod ui;
use eframe::egui::{self, Key};
use jobs::{Change, Job, Secret};
use mailwiz_delivery::Account;
use mailwiz_signin::Session;
use std::{
    collections::HashMap,
    path::PathBuf,
    time::{Duration, Instant},
};
use store::{Draft, Item, Profile};

use wiz_ui::{Button, Icon};

#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum View {
    #[default]
    Inbox,
    Calendar,
    People,
    Compose,
    Accounts,
    Appearance,
}
#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum Folder {
    #[default]
    Inbox,
    Starred,
    Snoozed,
    Sent,
    Archive,
    Trash,
    All,
}
impl Folder {
    fn accepts(self, m: &Item, now: i64) -> bool {
        if m.trash {
            return self == Self::Trash;
        }
        match self {
            Self::Inbox => !m.sent && !m.archived && m.snooze <= now,
            Self::Starred => m.starred,
            Self::Snoozed => m.snooze > now,
            Self::Sent => m.sent,
            Self::Archive => m.archived,
            Self::All => true,
            Self::Trash => false,
        }
    }
}
#[derive(Default)]
struct Login {
    provider: usize,
    account: Account,
    secret: Secret,
    client_id: String,
    client_secret: Secret,
    browser: bool,
    renew: bool,
}
#[derive(Default, Clone, PartialEq)]
enum Confirm {
    #[default]
    None,
    Send,
    Delete(String),
    Discard,
    Remove(usize),
    Remember(usize),
}
struct Desk {
    p: Profile,
    path: Option<PathBuf>,
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    unlock: Option<PathBuf>,
    first_file: Option<PathBuf>,
    file_notice: Option<&'static str>,
    demo: bool,
    mark: egui::TextureHandle,
    view: View,
    folder: Folder,
    account: Option<String>,
    login: Login,
    migration: Option<account_import::Review>,
    calendar_dialog: Option<calendar_sync::Dialog>,
    reading: reading_tools::Reading,
    people: people::People,
    sessions: HashMap<String, Session>,
    pending_send: Option<submission::PendingSend>,
    schedule_time: Option<chrono::DateTime<chrono::Utc>>,
    query: String,
    attached: bool,
    oldest: bool,
    focus_search: bool,
    selected: Option<usize>,
    full: bool,
    job: Option<Job>,
    refresh: Option<refresh::Refresh>,
    schedule: refresh::Schedule,
    sync_state: remote::SyncState,
    notice: String,
    dirty: Option<Instant>,
    save_error: bool,
    confirm: Confirm,
    cc: bool,
    draft_epoch: u64,
    body_query: String,
    search_body: bool,
    original_profile_failed: bool,
    quit_unsaved: bool,
    _lock: Option<std::fs::File>,
}
fn t(sv: bool, en: &'static str, sw: &'static str) -> &'static str {
    if sv { sw } else { en }
}
fn now() -> i64 {
    chrono::Utc::now().timestamp()
}
impl Desk {
    fn new(ctx: &egui::Context, demo: bool, view: View) -> Self {
        Self::with_profile(ctx, demo, view, if demo { None } else { Profile::path() })
    }

    #[cfg(test)]
    fn fixture(ctx: &egui::Context, view: View) -> Self {
        let mut desk = Self::new(ctx, true, view);
        desk.p = demo::load();
        desk.selected = Some(0);
        desk
    }

    fn with_profile(ctx: &egui::Context, demo: bool, view: View, path: Option<PathBuf>) -> Self {
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        let (unlock, path) = (path, None::<PathBuf>);
        let lock = path.as_deref().map(store::lock).transpose();
        let loaded = if lock.is_ok() {
            path.as_deref().map(Profile::load).transpose()
        } else {
            Err(anyhow::anyhow!("Profile in use"))
        };
        let failed = loaded.is_err() || (cfg!(windows) && !demo && path.is_none());
        let p = loaded.ok().flatten().unwrap_or_default();
        // Only the opt-in debug screenshot run needs populated UI fixtures.
        #[cfg(debug_assertions)]
        let p = if demo && std::env::var_os("MAILWIZ_SHOTS").is_some() {
            demo::load()
        } else {
            p
        };
        let selected = (!p.mail.is_empty()).then_some(0);
        p.appearance.apply(ctx);
        let image =
            eframe::icon_data::from_png_bytes(include_bytes!("../assets/mailwiz.png")).unwrap();
        let mark = ctx.load_texture(
            "mailwiz",
            egui::ColorImage::from_rgba_unmultiplied(
                [image.width as usize, image.height as usize],
                &image.rgba,
            ),
            Default::default(),
        );
        Self {
            p,
            path,
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            unlock,
            first_file: None,
            file_notice: None,
            demo,
            mark,
            view,
            folder: Folder::Inbox,
            account: None,
            login: Login::default(),
            migration: None,
            calendar_dialog: None,
            reading: Default::default(),
            people: Default::default(),
            sessions: Default::default(),
            pending_send: None,
            schedule_time: None,
            query: String::new(),
            attached: false,
            oldest: false,
            focus_search: false,
            selected,
            full: false,
            job: None,
            refresh: None,
            schedule: Default::default(),
            sync_state: Default::default(),
            notice: String::new(),
            dirty: None,
            save_error: false,
            confirm: Confirm::None,
            cc: false,
            draft_epoch: 0,
            body_query: String::new(),
            search_body: false,
            original_profile_failed: failed,
            quit_unsaved: false,
            _lock: lock.ok().flatten(),
        }
    }
    fn dirty(&mut self) {
        self.dirty = Some(Instant::now());
    }
    fn flush(&mut self) {
        if self.dirty.take().is_none() || self.original_profile_failed {
            return;
        }
        if let Some(path) = &self.path {
            self.save_error = self.p.save(path).is_err();
            if self.save_error {
                self.dirty = Some(Instant::now())
            }
        }
    }
    fn go(&mut self, v: View) {
        self.schedule_time = None;
        self.cancel_send();
        if v != View::People {
            self.people.leave();
        }
        if v != View::Calendar {
            self.p.agenda.cancel_review();
            self.calendar_dialog = None;
        }
        self.view = v;
        self.confirm = Confirm::None;
        self.full = false;
        if v != View::Accounts {
            self.migration = None;
            self.login = Login::default()
        }
        if v == View::Compose && self.p.draft.empty() && self.p.draft.from.is_empty() {
            self.p.draft.from = self.account.clone().unwrap_or_default()
        }
    }
    fn write_to_contact(&mut self, email: String) {
        let sv = self.p.appearance.sv;
        // Never redirect an existing draft, even one whose To field is empty.
        if self.p.submission != Submission::Editing || !self.p.draft.empty() || self.job.is_some() {
            self.go(View::Compose);
            self.notice = t(
                sv,
                "Finish the current draft or add this person in To.",
                "Slutför utkastet eller lägg till kontakten i Till.",
            )
            .into();
            return;
        }
        if mailwiz_delivery::validate_mailbox(&email).is_err()
            || !self.p.book.matches(&email).iter().any(|c| c.email == email)
        {
            self.notice = t(
                sv,
                "Select a saved email address.",
                "Välj en sparad e-postadress.",
            )
            .into();
            return;
        }
        self.go(View::Compose);
        self.p.draft.to = email;
        self.notice.clear();
        self.dirty();
    }

    fn folder(&mut self, f: Folder) {
        self.go(View::Inbox);
        self.folder = f;
        self.query.clear();
        self.attached = false;
        self.selected = None;
        self.search_body = false;
    }
    fn select(&mut self, i: usize) {
        self.confirm = Confirm::None;
        self.selected = Some(i);
        self.full = true;
        self.search_body = false;
        self.body_query.clear();
        if !self.p.mail[i].read {
            self.p.mail[i].read = true;
            self.dirty();
        }
    }
    // Separate input identities prevent Undo from crossing into a discarded
    // or previously submitted draft, even when the fields have the same layout.
    fn reset_draft(&mut self) {
        self.schedule_time = None;
        self.p.draft = Draft::default();
        self.p.submission = Submission::Editing;
        self.draft_epoch = self.draft_epoch.wrapping_add(1);
        self.cc = false;
    }
    fn reply(&mut self, i: usize, forward: bool) {
        if !self.p.draft.empty() || self.p.submission != Submission::Editing {
            self.go(View::Compose);
            self.notice = "Finish or discard your draft first.".into();
            return;
        }
        let item = &self.p.mail[i];
        let d = &item.data;
        let addr = if forward {
            String::new()
        } else {
            item.reply_address().to_owned()
        };
        self.notice.clear();
        let prefix = if forward {
            "Fwd: "
        } else if d.subject.to_lowercase().starts_with("re:") {
            ""
        } else {
            "Re: "
        };
        let quoted = if d.body.len() > 48_000 || d.body.lines().count() > 500 {
            self.notice = "Long original omitted. Review your reply before sending.".into();
            String::new()
        } else {
            d.body
                .lines()
                .map(|s| format!("> {s}\n"))
                .collect::<String>()
        };
        if !forward {
            let sv = self.p.appearance.sv;
            if addr.is_empty() {
                self.notice = t(
                    sv,
                    "Check the original and enter a single reply address.",
                    "Kontrollera originalet och ange en svarsadress.",
                )
                .into();
            } else if d.reply_to.is_some() && d.reply_to != d.from_addr {
                self.notice = t(
                    sv,
                    "Reply-To differs from the sender. Check the recipient.",
                    "Svarsadressen skiljer sig från avsändaren. Kontrollera mottagaren.",
                )
                .into();
            }
        }
        let draft = Draft {
            from: item.account.clone(),
            to: addr,
            subject: format!("{prefix}{}", d.subject),
            body: format!("\n\n{} · {}\n{}", d.from, d.date, quoted),
            ..Default::default()
        };
        self.reset_draft();
        self.p.draft = draft;
        self.go(View::Compose);
        self.dirty();
    }
    fn startup_file(&mut self, file: Option<PathBuf>) {
        if !self.demo {
            self.first_file = file;
        }
    }

    fn can_open(&mut self) -> bool {
        let sv = self.p.appearance.sv;
        // A native picker blocks UI events, including the Undo button and Esc.
        // Never start it or a conflicting reader job during a send countdown.
        self.file_notice = if self.pending_send.is_some() {
            Some(t(
                sv,
                "File not opened. Wait for sending to finish or cancel it first.",
                "Filen öppnades inte. Vänta tills meddelandet skickats eller avbryt först.",
            ))
        } else if self.job.is_some() {
            Some(t(
                sv,
                "File not opened. Try again when the current task finishes.",
                "Filen öppnades inte. Försök igen när pågående uppgift är klar.",
            ))
        } else if self.migration.is_some() {
            Some(t(
                sv,
                "Finish or cancel the account import first.",
                "Slutför eller avbryt kontoimporten först.",
            ))
        } else if self.p.agenda.reviewing() || self.calendar_dialog.is_some() {
            Some(t(
                sv,
                "Finish or cancel the calendar review first.",
                "Slutför eller avbryt kalendergranskningen först.",
            ))
        } else {
            None
        };
        self.file_notice.is_none()
    }
    fn open(&mut self, ctx: &egui::Context, path: PathBuf) {
        if self.can_open() {
            self.job = Some(Job::start(ctx, "Reading local file…", move || {
                jobs::open(&path)
            }));
        }
    }
    fn dropped(&mut self, ctx: &egui::Context) {
        let files = ctx.input_mut(|i| std::mem::take(&mut i.raw.dropped_files));
        if files.is_empty() {
            return;
        }
        let sv = self.p.appearance.sv;
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        if self.unlock.is_some() {
            self.file_notice = Some(t(
                sv,
                "Drop the file again after choosing a session.",
                "Släpp filen igen när du har valt en session.",
            ));
            return;
        }
        if let [file] = files.as_slice()
            && let Some(path) = &file.path
        {
            self.open(ctx, path.clone());
        } else {
            self.file_notice = Some(t(
                sv,
                "Drop one local file at a time.",
                "Släpp en lokal fil i taget.",
            ));
        }
    }
    fn choose(&mut self, ctx: &egui::Context) {
        if self.can_open()
            && let Some(path) = rfd::FileDialog::new()
                .add_filter(
                    "Mail & calendar",
                    &[&["eml", "emlx", "mbox"][..], calendar_sync::FORMATS].concat(),
                )
                .pick_file()
        {
            self.open(ctx, path)
        }
    }
    fn import(&mut self, ics: &str) {
        let sv = self.p.appearance.sv;
        match self.p.agenda.review(ics, sv) {
            Ok(0) => self.notice = t(sv, "No new events.", "Inga nya händelser.").into(),
            Ok(_) => {
                self.notice.clear();
                self.go(View::Calendar);
            }
            Err(e) => self.notice = e,
        }
    }
    fn poll(&mut self, ctx: &egui::Context) {
        let Some(job) = &self.job else { return };
        let result = match job.rx.try_recv() {
            Ok(r) => r,
            Err(std::sync::mpsc::TryRecvError::Empty) => {
                ctx.request_repaint_after(Duration::from_millis(250));
                return;
            }
            Err(_) => Err("Task stopped unexpectedly".into()),
        };
        let restoring = job.restoring;
        self.job = None;
        if let Some(plan) = self.refresh.take() {
            self.refreshed(ctx, plan, result);
            return;
        }
        match result {
            Ok(Change::Thunderbird(result)) => {
                // Leaving Accounts discards a late result without applying it.
                if self.view == View::Accounts && self.migration.is_some() {
                    match result {
                        Ok(review) => self.migration = Some(review),
                        Err(reason) => self.notice = reason,
                    }
                }
            }
            Err(e) => {
                self.sync_state.failed();
                self.notice = e;
            }
            Ok(Change::Flag(result)) => {
                if self.sync_state.complete(&mut self.p, result) {
                    self.dirty();
                    self.notice = t(
                        self.p.appearance.sv,
                        "Server updated.",
                        "Servern uppdaterad.",
                    )
                    .into();
                }
            }
            Ok(Change::Page(_)) => self.notice = "Inbox check expired".into(),
            Ok(Change::Attached(epoch, file)) => self.accept_file(epoch, file),
            Ok(Change::Mail(batch, skipped)) => {
                let account = batch.first().map(|m| m.account.clone());
                match self.p.insert_with_updates(batch) {
                    Ok((n, upgraded)) => {
                        if upgraded {
                            self.dirty();
                        }
                        self.notice = format!("{n} new messages · {skipped} skipped");
                        if n > 0 {
                            self.folder(Folder::Inbox);
                            self.account = account;
                            self.dirty();
                        }
                    }
                    Err(e) => self.notice = e.to_string(),
                }
            }
            Ok(Change::SignedIn(a, s, public_id, batch)) => {
                // An interactive login must not silently replace remembered
                // credentials, even when it uses the same mailbox address.
                if !restoring
                    && let Some(i) = self.p.accounts.iter().position(|old| old.email == a.email)
                    && !self.remove_access(i)
                {
                    return;
                }
                if self
                    .p
                    .accounts
                    .iter()
                    .any(|old| old.email == a.email && old != &a)
                {
                    self.p.signature_by_sender.remove(&a.email);
                    if self.p.draft.from == a.email && self.p.submission == Submission::Editing {
                        self.p.draft.from.clear();
                        self.draft_epoch = self.draft_epoch.wrapping_add(1);
                    }
                }
                self.login = Login::default();
                self.sessions.insert(a.email.clone(), s);
                self.account = Some(a.email.clone());
                self.schedule = Default::default();
                self.sync_state.forget(&a.email);
                let address = a.email.clone();
                self.p.connected(a, &public_id);
                self.folder(Folder::Inbox);
                self.selected = None;
                let skipped = batch.skipped;
                self.notice = match self.sync_state.accept(&mut self.p, &address, batch) {
                    Ok((n, _)) => format!("{n} new messages · {skipped} skipped"),
                    Err(e) => e.to_string(),
                };
                self.dirty();
            }
            Ok(Change::BeforeSmtp(d, reason)) => {
                if self.p.draft == d && self.p.submission == Submission::CheckDelivery {
                    self.p.submission = Submission::Editing;
                    self.dirty();
                    self.flush();
                }
                self.notice = format!(
                    "{} {reason}",
                    t(self.p.appearance.sv, "Not sent.", "Inte skickat.")
                );
            }
            Ok(Change::Sent(d)) => {
                if self.p.draft == d && self.p.submission == Submission::CheckDelivery {
                    self.p.submission = Submission::Accepted(chrono::Local::now().to_rfc3339());
                    self.file_sent();
                } else {
                    self.notice =
                        "SMTP accepted the earlier message. The current draft was preserved."
                            .into();
                }
            }
            Ok(Change::Invite(data)) => self.import(&data),
            Ok(Change::Calendar(snapshot)) => self.review_calendar(*snapshot),
            Ok(Change::Exported) => self.notice = "Calendar exported.".into(),
        }
    }
    fn shortcut(&mut self, ui: &mut egui::Ui) {
        if self.migration.is_some() {
            if ui.input(|i| i.key_pressed(Key::Escape)) {
                self.migration = None;
                self.notice.clear();
            }
            return;
        }
        if self.calendar_dialog.is_some() || self.command_input(ui.ctx()) {
            return;
        }
        if !egui::Popup::is_any_open(ui.ctx())
            && ui.input(|i| i.key_pressed(Key::Escape))
            && !(self.view == View::Appearance && ui.ctx().egui_wants_keyboard_input())
        {
            if self.view == View::Calendar && self.p.agenda.escape() {
                return;
            }
            if self.view == View::People && self.people.escape() {
                return;
            }
            if self.confirm != Confirm::None {
                self.confirm = Confirm::None
            } else if self.search_body {
                self.search_body = false
            } else if self.view != View::Inbox || self.full {
                self.go(View::Inbox)
            } else {
                self.query.clear()
            }
        }
    }
}
impl eframe::App for Desk {
    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        self.p.appearance.apply(ui.ctx());
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        if self.unlock.is_some() {
            self.dropped(ui.ctx());
            wiz_ui::window::edges(ui);
            self.file_feedback(ui);
            wiz_ui::Header::for_app("MailWiz", Some(&self.mark))
                .window()
                .show_inside(ui, |_| {});
            if let Some(path) = self.unlock.as_deref()
                && let Some((profile, lock)) = portable_store::setup(ui, path, self.p.appearance.sv)
            {
                self.p = profile;
                self.selected = (!self.p.mail.is_empty()).then_some(0);
                if lock.is_some() {
                    self.path = self.unlock.take();
                }
                self.unlock = None;
                self._lock = lock;
                ui.ctx().request_repaint();
            }
            return;
        }
        let before = self.view;
        let ctx = ui.ctx().clone();
        self.poll(&ctx);
        if self.job.is_none()
            && let Some(path) = self.first_file.take()
        {
            self.open(&ctx, path);
        }
        if self.pending_send.is_some() {
            if ctx.input(|i| i.viewport().close_requested() || i.key_pressed(Key::Escape)) {
                self.cancel_send();
            }
        } else if !self.p.organize.is_open() {
            self.shortcut(ui);
        }
        self.dropped(&ctx);
        if !ctx.input(|i| i.viewport().close_requested()) {
            self.check_scheduled(&ctx);
        }
        wiz_ui::window::edges(ui);
        self.header(ui);
        self.status(ui);
        match self.view {
            View::Inbox => self.inbox(ui),
            View::Calendar => self.calendar(ui),
            View::People => {
                let (changed, write) = self.people.show(ui, &mut self.p.book, self.p.appearance.sv);
                if changed {
                    self.dirty();
                }
                if let Some(email) = write {
                    self.write_to_contact(email);
                }
            }
            View::Compose if self.pending_send.is_some() => self.undo_panel(ui),
            View::Compose => self.compose(ui),
            View::Accounts => self.accounts(ui),
            View::Appearance => {
                egui::CentralPanel::default().show_inside(ui, |ui| {
                    let was = self.p.appearance.clone();
                    self.p.appearance.show(ui);
                    if self.p.appearance != was {
                        self.dirty();
                        ctx.request_repaint();
                    }
                });
            }
        }
        self.calendar_overlay(&ctx);
        self.command_overlay(&ctx);
        self.organize_window(&ctx);
        self.reading_windows(&ctx);
        if before == View::Compose && (self.view != before || self.pending_send.is_some()) {
            egui::Popup::close_all(&ctx);
        }
        #[cfg(debug_assertions)]
        if self.demo {
            captures::step(self, &ctx);
        }
        if !self.save_error
            && self
                .dirty
                .is_some_and(|t| t.elapsed() > Duration::from_secs(2))
        {
            self.flush()
        }
        if self.dirty.is_some() {
            ctx.request_repaint_after(Duration::from_secs(1))
        }
        if ctx.input(|i| i.viewport().close_requested()) {
            self.flush();
            if self.save_error && !self.quit_unsaved {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            }
            if self.job.as_ref().is_some_and(|job| !job.can_close) {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                self.notice = "Wait for the current operation before closing.".into();
            }
        }
    }
    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        self.flush()
    }
}
fn self_check() -> anyhow::Result<()> {
    let p = demo::load();
    p.book.validate()?;
    anyhow::ensure!(
        p.book
            .matches("mira")
            .iter()
            .any(|c| c.email == "mira@example.org"),
        "Contacts fixture failed"
    );
    anyhow::ensure!(p.mail.len() == 8, "Reader fixtures failed");
    anyhow::ensure!(
        p.mail[0].reply_address() == "mira@example.org",
        "Reply address check failed"
    );
    let draft = Draft {
        from: "sender@example.invalid".into(),
        to: "recipient@example.invalid".into(),
        subject: "Test".into(),
        body: "Demo".into(),
        files: vec![
            mailwiz_delivery::OutgoingFile::from_bytes("demo.txt", b"fixture".to_vec())
                .map_err(anyhow::Error::msg)?,
        ],
        ..Default::default()
    };
    draft.validate().map_err(anyhow::Error::msg)?;
    let mut cal = mailwiz_agenda::Agenda::default();
    let event = &p.mail[2].data.calendar;
    anyhow::ensure!(cal.import(event).ok() == Some(1), "Calendar fixture failed");
    anyhow::ensure!(
        p.mail[3].data.attachments.len() == 1 && !p.mail[4].data.body.contains("example.invalid"),
        "Passive reader check failed"
    );
    Ok(())
}
fn main() {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let flag = |name: &str| args.iter().any(|a| a == name);
    if flag("--version") || flag("-V") {
        println!("mailwiz {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    if flag("--self-check") {
        if let Err(e) = self_check() {
            eprintln!("{e}");
            std::process::exit(1)
        }
        println!("MailWiz checks passed");
        return;
    }
    let demo = flag("--demo") || std::env::var("MAILWIZ_DEMO").as_deref() == Ok("1");
    let view = if flag("--people") {
        View::People
    } else if flag("--calendar") {
        View::Calendar
    } else if flag("--settings") {
        View::Appearance
    } else {
        View::Inbox
    };
    let file = args
        .first()
        .filter(|s| !s.to_string_lossy().starts_with('-'))
        .map(PathBuf::from);
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../assets/mailwiz.png")).unwrap();
    let opts = eframe::NativeOptions {
        viewport: wiz_ui::frameless(egui::ViewportBuilder::default())
            .with_inner_size([1230., 770.])
            .with_min_inner_size([610., 440.])
            .with_title("MailWiz")
            .with_app_id("com.batchrouter.MailWiz")
            .with_icon(icon),
        centered: true,
        ..Default::default()
    };
    if wiz_ui::start::run(
        "MailWiz",
        opts,
        Box::new(move |cc| {
            let mut app = Desk::new(&cc.egui_ctx, demo, view);
            app.startup_file(file);
            Ok(Box::new(app))
        }),
    )
    .is_err()
    {
        std::process::exit(1)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn opening_while_busy_preserves_the_job_and_tells_the_user_to_retry() {
        let ctx = egui::Context::default();
        let mut desk = Desk::new(&ctx, true, View::Inbox);
        let (tx, rx) = std::sync::mpsc::channel();
        desk.job = Some(Job {
            name: "fixture".into(),
            rx,
            can_close: false,
            restoring: false,
        });
        desk.open(&ctx, "fixture.eml".into());
        assert_eq!(desk.job.as_ref().unwrap().name, "fixture");
        tx.send(Err("Fixture finished".into())).unwrap();
        desk.poll(&ctx);
        assert!(desk.file_notice.unwrap().contains("Try again"));
        assert!(desk.job.is_none() && desk.notice == "Fixture finished");
    }

    #[test]
    fn opening_an_invitation_requires_review_and_leaving_cancels() {
        let mut d = Desk::fixture(&egui::Context::default(), View::Inbox);
        let invite = d.p.mail[2].data.calendar.clone();
        let initial = d.p.agenda.len();
        d.import(&invite);
        assert!(d.view == View::Calendar && d.p.agenda.reviewing());
        assert_eq!(d.p.agenda.len(), initial);
        assert!(d.dirty.is_none());
        d.open(&egui::Context::default(), "other.ics".into());
        assert!(d.job.is_none() && d.p.agenda.reviewing());
        d.go(View::Inbox);
        assert!(!d.p.agenda.reviewing());
        assert_eq!(d.p.agenda.len(), initial);
        assert!(d.dirty.is_none());
    }
    #[test]
    fn discard_isolates_the_next_editor_and_clears_the_send_marker() {
        let mut d = Desk::new(&egui::Context::default(), true, View::Compose);
        d.p.draft.bcc = "hidden@example.invalid".into();
        d.p.submission = Submission::CheckDelivery;
        d.cc = true;
        let old = d.draft_epoch;
        d.reset_draft();
        assert_ne!(d.draft_epoch, old);
        assert!(d.p.draft.empty() && !d.cc);
        assert_eq!(d.p.submission, Submission::Editing);
    }
    #[test]
    fn explicit_reply_target_never_copies_cc_or_silently_falls_back() {
        let ctx = egui::Context::default();
        let mut desk = Desk::new(&ctx, true, View::Inbox);
        for (header, expected) in [
            ("", "sender@example.invalid"),
            (
                "Reply-To: Support <help@example.invalid>\r\n",
                "help@example.invalid",
            ),
            ("Reply-To: a@example.invalid, b@example.invalid\r\n", ""),
            ("Reply-To: invalid\r\n", ""),
            (
                "Reply-To: support@example.invalid\r\nReply-To: other@example.invalid\r\n",
                "",
            ),
        ] {
            let raw = format!(
                "From: Person <sender@example.invalid>\r\nCc: team@example.invalid\r\n{header}Subject: Test\r\n\r\nHello"
            );
            let msg = sandbox::parse(raw.as_bytes()).unwrap().remove(0);
            assert_eq!(msg.cc, "team@example.invalid");
            desk.p.mail = vec![Item::new(msg, "owner@example.invalid")];
            desk.reply(0, false);
            assert_eq!(desk.p.draft.to, expected);
            assert!(desk.p.draft.cc.is_empty() && desk.p.draft.bcc.is_empty());
            assert!(desk.job.is_none() && desk.confirm == Confirm::None);
            desk.reset_draft();
            desk.reply(0, true);
            assert!(desk.p.draft.to.is_empty());
            desk.reset_draft();
        }
    }
    #[test]
    fn contact_write_only_targets_empty_drafts_and_saved_addresses() {
        let mut d = Desk::fixture(&egui::Context::default(), View::People);
        d.write_to_contact("unknown@example.invalid".into());
        assert!(d.p.draft.empty());
        d.write_to_contact("mira@example.org".into());
        assert!(d.view == View::Compose && d.confirm == Confirm::None && d.job.is_none());
        assert_eq!(d.p.draft.to, "mira@example.org");
        d.p.draft.to.clear();
        d.p.draft.bcc = "hidden@example.invalid".into();
        d.go(View::People);
        d.write_to_contact("mira@example.org".into());
        assert!(d.p.draft.to.is_empty());
        assert_eq!(d.p.draft.bcc, "hidden@example.invalid");
        d.reset_draft();
        d.p.submission = Submission::CheckDelivery;
        d.write_to_contact("mira@example.org".into());
        assert!(d.p.draft.empty());
        assert_eq!(d.p.submission, Submission::CheckDelivery);
    }
    #[test]
    fn selfcheck() {
        self_check().unwrap()
    }
    #[test]
    fn folders_are_local() {
        let mut m = Item::default();
        assert!(Folder::Inbox.accepts(&m, 5));
        m.snooze = 10;
        assert!(!Folder::Inbox.accepts(&m, 5));
        assert!(Folder::Snoozed.accepts(&m, 5));
        m.trash = true;
        assert!(!Folder::All.accepts(&m, 11));
        assert!(Folder::Trash.accepts(&m, 11));
    }
}
