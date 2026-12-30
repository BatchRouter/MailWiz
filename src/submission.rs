//! Save a conservative marker *before* SMTP. A crash, rejected request or lost
//! acknowledgement must never silently turn a submission into a sendable draft.
use super::*;
use chrono::{DateTime, Local, Utc};
use mailwiz_delivery::OutgoingFile;
use serde::{Deserialize, Serialize};

/// A reviewed local time becomes one unambiguous UTC instant. A missed window
/// reverts to editing. An overdue timestamp must never fall back to Send now.
pub(super) fn schedule_delay(
    target: DateTime<Utc>,
    now: DateTime<Utc>,
    undo: u8,
) -> Option<Duration> {
    let delay = (target - now).to_std().ok()?;
    (delay >= Duration::from_secs(u64::from(undo.max(5)))
        && delay <= Duration::from_secs(7 * 86400))
    .then_some(delay)
}

pub(super) fn local_time(target: DateTime<Utc>) -> String {
    target
        .with_timezone(&Local)
        .format("%Y-%m-%d %H:%M:%S %:z")
        .to_string()
}

// This intent exists only while the user is watching the countdown. A saved
// profile contains an ordinary editable draft and never a scheduled send.
pub(super) struct PendingSend {
    deadline: Instant,
    scheduled: Option<DateTime<Utc>>,
    sender: Account,
    draft: Draft,
}

impl PendingSend {
    /// Sample both clocks after saving the profile and taking the draft snapshot.
    /// Undo is a relative interval. A scheduled message keeps its absolute target.
    fn after_save(
        sender: Account,
        draft: Draft,
        scheduled: Option<DateTime<Utc>>,
        undo: u8,
        saved_at: Instant,
        wall_time: DateTime<Utc>,
    ) -> Option<Self> {
        let delay = match scheduled {
            Some(target) => schedule_delay(target, wall_time, undo)?,
            None => Duration::from_secs(u64::from(undo)),
        };
        Some(Self {
            deadline: saved_at + delay,
            scheduled,
            sender,
            draft,
        })
    }

    #[cfg(debug_assertions)]
    pub(super) fn sample(desk: &Desk) -> Self {
        assert!(desk.demo);
        Self {
            sender: Account::default(),
            draft: desk.p.draft.clone(),
            scheduled: None,
            deadline: Instant::now() + Duration::from_secs(8),
        }
    }

    fn remaining(&self, now: Instant) -> Duration {
        self.deadline.saturating_duration_since(now)
    }
    fn matches(&self, desk: &Desk, now: Instant) -> bool {
        !desk.demo
            && desk.view == View::Compose
            && desk.job.is_none()
            && !desk.save_error
            && !desk.original_profile_failed
            && desk.p.submission == Submission::Editing
            && desk.p.draft == self.draft
            && desk.p.accounts.contains(&self.sender)
            && desk.sessions.contains_key(&self.sender.email)
            && (self.remaining(now) > Duration::ZERO
                || self.scheduled.is_none_or(|target| {
                    let late = Utc::now() - target;
                    late >= chrono::Duration::zero() && late < chrono::Duration::seconds(3)
                }))
            && now.saturating_duration_since(self.deadline) < Duration::from_secs(3)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Submission {
    #[default]
    Editing,
    CheckDelivery,
    Accepted(String),
}

impl Draft {
    pub const RECIPIENT_LIMIT: usize = 2048;

    pub fn validate(&self) -> Result<(), String> {
        if [&self.to, &self.cc, &self.bcc]
            .iter()
            .any(|s| s.chars().count() > Self::RECIPIENT_LIMIT)
        {
            return Err(
                "Use up to 2,048 characters in each recipient field. Check the last address."
                    .into(),
            );
        }
        mailwiz_delivery::outgoing::validate_with_format(
            &self.from,
            &self.to,
            &self.cc,
            &self.bcc,
            &self.subject,
            &self.body,
            &self.files,
            self.formatted,
        )
    }

    pub fn append_signature(&mut self, signature: &str) -> bool {
        if self.body.chars().count() + signature.chars().count() + 2 > 500_000 {
            return false;
        }
        self.body.push_str("\n\n");
        self.body.push_str(signature);
        true
    }
}

impl Profile {
    fn begin_submission(&mut self, sender: &str) -> Result<Draft, String> {
        if self.submission != Submission::Editing || self.draft.from != sender {
            return Err("Check the draft and the selected sender.".into());
        }
        self.draft.validate()?;
        self.submission = Submission::CheckDelivery;
        Ok(self.draft.clone())
    }

    fn file_sent(&mut self) -> anyhow::Result<()> {
        let Submission::Accepted(date) = &self.submission else {
            anyhow::bail!("No accepted message to file")
        };
        let d = &self.draft;
        let msg = sandbox::Letter {
            from: d.from.clone(),
            to: d.to.clone(),
            subject: d.subject.clone(),
            body: d.body.clone(),
            date: date.clone(),
            attachments: d
                .files
                .iter()
                .map(|file| sandbox::Attachment {
                    name: file.name().to_owned(),
                    mime: "application/octet-stream".to_owned(),
                    size: file.size() as u64,
                })
                .collect(),
            ..Default::default()
        };
        let mut item = Item::new(msg, &d.from);
        item.sent = true;
        item.cc.clone_from(&d.cc);
        item.bcc.clone_from(&d.bcc);
        item.read = true;
        anyhow::ensure!(self.insert(vec![item])? == 1, "Local copy already exists");
        self.draft = Draft::default();
        self.submission = Submission::Editing;
        Ok(())
    }
}

impl Desk {
    pub(super) fn attach_file(&mut self, ctx: &egui::Context, path: PathBuf) {
        if self.demo
            || self.job.is_some()
            || self.view != View::Compose
            || self.pending_send.is_some()
            || self.p.submission != Submission::Editing
        {
            return;
        }
        self.confirm = Confirm::None;
        let epoch = self.draft_epoch;
        let name = t(self.p.appearance.sv, "Reading attachment…", "Läser bilaga…");
        self.job = Some(Job::start(ctx, name, move || {
            OutgoingFile::read(&path).map(|file| Change::Attached(epoch, file))
        }));
    }

    pub(super) fn accept_file(&mut self, epoch: u64, file: OutgoingFile) {
        if self.view != View::Compose
            || self.draft_epoch != epoch
            || self.pending_send.is_some()
            || self.p.submission != Submission::Editing
        {
            self.notice = t(
                self.p.appearance.sv,
                "Draft changed. Choose the file again.",
                "Utkastet ändrades. Välj filen igen.",
            )
            .into();
            return;
        }
        self.confirm = Confirm::None;
        self.p.draft.files.push(file);
        if let Err(message) = mailwiz_delivery::validate_files(&self.p.draft.files) {
            self.p.draft.files.pop();
            self.notice = message;
            return;
        }
        self.notice.clear();
        self.dirty();
    }

    pub(super) fn cancel_send(&mut self) {
        if self.pending_send.take().is_some() {
            self.confirm = Confirm::None;
            self.notice = t(
                self.p.appearance.sv,
                "Send cancelled. Draft kept.",
                "Skickandet avbröts. Utkastet finns kvar.",
            )
            .into();
        }
    }

    pub(super) fn undo_panel(&mut self, root: &mut egui::Ui) {
        let now = Instant::now();
        let Some(pending) = &self.pending_send else {
            return;
        };
        let wait = pending.remaining(now);
        let seconds = wait
            .as_secs()
            .saturating_add(u64::from(wait.subsec_nanos() != 0));
        let sv = self.p.appearance.sv;
        let mut undo = false;
        egui::CentralPanel::default().show_inside(root, |ui| {
            ui.add_space(24.);
            let width = ui.available_width().min(610.);
            ui.horizontal(|ui| {
                ui.add_space(((ui.available_width() - width) / 2.).max(0.));
                ui.vertical(|ui| {
                    ui.set_width(width);
                    wiz_ui::card(ui, None, |ui| {
                        let heading = if pending.scheduled.is_some() && seconds >= 60 {
                            t(sv, "Scheduled", "Schemalagt").to_owned()
                        } else if sv {
                            format!("Skickas om {seconds} s")
                        } else {
                            format!("Sending in {seconds} s")
                        };
                        ui.label(wiz_ui::fonts::weight(ui.ctx(), heading, 680.).size(22.));
                        ui.add_space(8.);
                        if let Some(target) = pending.scheduled {
                            ui.label(local_time(target));
                            ui.small(t(sv,
                                "Stay in Compose and keep this device awake. Leaving or closing cancels delivery.",
                                "Stanna kvar här och håll datorn vaken. Om du byter vy eller avslutar avbryts sändningen."
                            ));
                            ui.add_space(8.);
                        }
                        let response = ui.add(Button::primary(
                            Icon::Back,
                            if pending.scheduled.is_some() {
                                t(sv, "Cancel schedule", "Avbryt schemaläggning")
                            } else {
                                t(sv, "Undo send", "Ångra sändning")
                            },
                        ));
                        undo = response.clicked() || response.is_pointer_button_down_on();
                        ui.small(t(
                            sv,
                            "Press Esc to keep editing. Nothing has been sent yet.",
                            "Tryck på Esc för att redigera. Inget har skickats ännu.",
                        ));
                        ui.add_space(10.);
                        if pending.scheduled.is_none() || seconds <= 30 {
                            ui.add(
                                egui::ProgressBar::new(
                                    (wait.as_secs_f32() / f32::from(self.p.undo_seconds.max(1)))
                                        .clamp(0., 1.),
                                )
                                .desired_height(5.),
                            );
                            ui.add_space(10.);
                        }
                        let d = &pending.draft;
                        ui.add(egui::Label::new(&d.subject).truncate());
                        ui.add(egui::Label::new(format!("{} → {}", d.from, d.to)).truncate());
                        if !d.files.is_empty() {
                            ui.small(format!(
                                "{} {}",
                                d.files.len(),
                                t(sv, "attached", "bifogade")
                            ));
                        }
                    });
                });
            });
        });
        if undo || root.input(|i| i.viewport().close_requested() || i.key_pressed(Key::Escape)) {
            self.cancel_send();
        } else if wait.is_zero() {
            self.finish_countdown(root.ctx(), now);
        } else {
            root.ctx().request_repaint_after(wait.min(if seconds > 60 {
                Duration::from_secs(5)
            } else {
                Duration::from_millis(100)
            }));
        }
    }

    fn finish_countdown(&mut self, ctx: &egui::Context, now: Instant) {
        let Some(pending) = &self.pending_send else {
            return;
        };
        if !pending.matches(self, now) {
            self.cancel_send();
            return;
        }
        if pending.remaining(now).is_zero() {
            let pending = self.pending_send.take().unwrap();
            let auth = self.sessions[&pending.sender.email].clone();
            self.start_submission(ctx, pending.sender, auth);
        }
    }

    pub(super) fn submit_reviewed(
        &mut self,
        ctx: &egui::Context,
        sender: Account,
        auth: Session,
        allow_session: bool,
    ) {
        if self.demo
            || self.job.is_some()
            || self.confirm != Confirm::Send
            || self.pending_send.is_some()
            || self.view != View::Compose
            || self.p.submission != Submission::Editing
            || self.p.draft.from != sender.email
            || !self.p.accounts.contains(&sender)
            || !self.sessions.contains_key(&sender.email)
            || ctx.input(|i| i.viewport().close_requested())
        {
            return;
        }
        self.confirm = Confirm::None;
        if self.original_profile_failed || (cfg!(windows) && self.path.is_none()) {
            self.notice = "Reopen your saved profile before sending.".into();
            return;
        }
        if self.path.is_none() && !allow_session {
            self.notice = t(
                self.p.appearance.sv,
                "Review session-only delivery before sending.",
                "Granska sändning utan återställning innan du skickar.",
            )
            .into();
            return;
        }
        let scheduled = self.schedule_time;
        let undo = self.p.undo_seconds;
        if scheduled.is_some_and(|target| schedule_delay(target, Utc::now(), undo).is_none()) {
            self.notice = t(
                self.p.appearance.sv,
                "Choose a future time within seven days. Allow time for Undo send.",
                "Välj en tid inom sju dagar. Ge utrymme för att ångra sändningen.",
            )
            .into();
            return;
        }
        if scheduled.is_some() || undo > 0 {
            self.dirty();
            self.flush();
            if self.save_error {
                return;
            }
            let Some(pending) = PendingSend::after_save(
                sender,
                self.p.draft.clone(),
                scheduled,
                undo,
                Instant::now(),
                Utc::now(),
            ) else {
                self.notice = t(
                    self.p.appearance.sv,
                    "Saving left too little time to cancel. Choose a new delivery time.",
                    "Efter sparandet finns för lite tid att ångra. Välj en ny tid.",
                )
                .into();
                return;
            };
            self.schedule_time = None;
            self.pending_send = Some(pending);
            self.notice.clear();
            ctx.request_repaint();
            return;
        }
        self.start_submission(ctx, sender, auth);
    }

    fn start_submission(&mut self, ctx: &egui::Context, sender: Account, auth: Session) {
        let draft = match self.p.begin_submission(&sender.email) {
            Ok(d) => d,
            Err(e) => {
                self.notice = e;
                return;
            }
        };
        self.dirty();
        self.flush();
        if self.save_error {
            self.p.submission = Submission::Editing;
            self.notice = "Message not sent. Save the draft first.".into();
            return;
        }
        let name = t(self.p.appearance.sv, "Sending…", "Skickar…");
        let saved = self.saved_access(&sender);
        self.job = Some(Job::start(ctx, name, move || {
            jobs::send(sender, auth, draft, saved)
        }));
    }

    pub(super) fn file_sent(&mut self) {
        let sv = self.p.appearance.sv;
        let sender = self.p.draft.from.clone();
        if self.p.file_sent().is_ok() {
            self.reset_draft();
            self.folder(Folder::Sent);
            self.account = Some(sender);
            self.notice = t(
                sv,
                "Submitted to SMTP. Copy in Sent.",
                "Skickat till SMTP. Kopia i Skickat.",
            )
            .into();
        } else {
            self.go(View::Compose);
            self.notice = t(
                sv,
                "Already submitted. Make room for the local copy.",
                "Redan skickat. Frigör plats för kopian.",
            )
            .into();
        }
        self.dirty();
        self.flush();
    }

    /// Show the retained text read-only until this submission is resolved.
    pub(super) fn recovery(&mut self, ui: &mut egui::Ui) {
        let sv = self.p.appearance.sv;
        let accepted = matches!(self.p.submission, Submission::Accepted(_));
        let tr = |a, b| t(sv, a, b);
        let message = if self.job.is_some() {
            tr(
                "Please wait for the current operation.",
                "Vänta tills åtgärden är klar.",
            )
        } else if accepted {
            tr(
                "The server accepted this message. Free some space, then save the local copy. This will not send it again.",
                "Servern tog emot meddelandet. Frigör plats och spara kopian. Meddelandet skickas inte igen.",
            )
        } else {
            tr(
                "Delivery is uncertain. Check your provider before trying again to avoid sending twice.",
                "Leveransen är osäker. Kontrollera hos din leverantör innan du försöker igen.",
            )
        };
        ui.label(egui::RichText::new(message).strong());
        ui.label(format!("{} → {}", self.p.draft.from, self.p.draft.to));
        ui.label(&self.p.draft.subject);
        for file in &self.p.draft.files {
            ui.label(format!("{} · {} byte", file.name(), file.size()));
        }
        ui.horizontal_wrapped(|ui| {
            if self.confirm == Confirm::Discard {
                if ui
                    .button(tr("Delete local draft", "Radera lokalt utkast"))
                    .clicked()
                {
                    self.reset_draft();
                    self.dirty();
                    self.go(View::Inbox);
                }
                if ui.button(tr("Cancel", "Avbryt")).clicked() {
                    self.confirm = Confirm::None;
                }
            } else {
                if accepted {
                    if ui
                        .add(Button::primary(
                            Icon::Check,
                            tr("Save to Sent", "Spara i Skickat"),
                        ))
                        .clicked()
                    {
                        self.file_sent();
                    }
                } else if ui
                    .add(Button::secondary(
                        Icon::Edit,
                        tr(
                            "I checked · return to draft",
                            "Jag har kontrollerat · redigera",
                        ),
                    ))
                    .clicked()
                {
                    self.p.submission = Submission::Editing;
                    self.confirm = Confirm::None;
                    self.dirty();
                }
                if ui.button(tr("Discard…", "Släng…")).clicked() {
                    self.confirm = Confirm::Discard;
                }
            }
        });
        ui.separator();
        ui.add(egui::Label::new(&self.p.draft.body).selectable(true).wrap());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn ready() -> Profile {
        Profile {
            draft: Draft {
                from: "m@example.invalid".into(),
                to: "n@example.invalid".into(),
                bcc: "hidden@example.invalid".into(),
                subject: "Test".into(),
                body: "One".into(),
                ..Default::default()
            },
            ..Default::default()
        }
    }
    #[test]
    fn old_profile_and_failed_review_do_not_mark_a_send() {
        let old: Profile = serde_json::from_str(r#"{"draft":{"body":"old"}}"#).unwrap();
        assert_eq!(old.submission, Submission::Editing);
        assert!(old.draft.files.is_empty());
        assert_eq!(old.undo_seconds, 10);
        let mut p = ready();
        assert!(p.begin_submission("other@example.invalid").is_err());
        p.draft.to = "bad".into();
        assert!(p.begin_submission("m@example.invalid").is_err());
        assert_eq!(p.submission, Submission::Editing);
    }
    #[test]
    fn oversized_recipient_pastes_cannot_send_even_with_a_valid_suffix() {
        let list = (0..90)
            .map(|i| format!("person{i}@example.invalid"))
            .collect::<Vec<_>>()
            .join(", ");
        assert!(list.len() > Draft::RECIPIENT_LIMIT);
        for field in 0..3 {
            let mut p = ready();
            let d = &mut p.draft;
            *[&mut d.to, &mut d.cc, &mut d.bcc][field] = list.clone();
            assert!(d.validate().unwrap_err().contains("2,048"));
            assert!(p.begin_submission("m@example.invalid").is_err());
            assert_eq!(p.submission, Submission::Editing);
        }
    }

    #[test]
    fn uncertain_after_restart_and_accepted_when_full_cannot_resend() {
        let mut p = ready();
        let original = p.begin_submission("m@example.invalid").unwrap();
        let mut p: Profile = serde_json::from_slice(&serde_json::to_vec(&p).unwrap()).unwrap();
        assert!(p.begin_submission("m@example.invalid").is_err());
        assert!(p.file_sent().is_err());
        p.mail = vec![Item::default(); 2500];
        p.submission = Submission::Accepted("2026-03-01T10:01:00Z".into());
        assert!(p.file_sent().is_err());
        assert!(p.draft == original);
        assert!(p.begin_submission("m@example.invalid").is_err());
        p.mail.clear();
        p.file_sent().unwrap();
        assert!(p.draft.empty() && p.mail[0].sent);
        assert_eq!(p.mail[0].bcc, original.bcc);
        assert!(p.file_sent().is_err());
        assert_eq!(p.mail.len(), 1);
    }
    fn attachment() -> OutgoingFile {
        OutgoingFile::from_bytes("timetable.txt", b"Saturday".to_vec()).unwrap()
    }

    fn queued(ctx: &egui::Context) -> Desk {
        let mut desk = Desk::new(ctx, true, View::Compose);
        desk.p = ready();
        desk.demo = false;
        // Invalid endpoints and no credentials. These fixtures cannot contact a server.
        let sender = Account {
            email: desk.p.draft.from.clone(),
            ..Default::default()
        };
        let auth = Session::password(Secret::default());
        desk.sessions.insert(sender.email.clone(), auth);
        desk.p.accounts.push(sender.clone());
        desk.p.draft.files.push(attachment());
        desk.pending_send = Some(PendingSend {
            scheduled: None,
            deadline: Instant::now() + Duration::from_secs(10),
            sender,
            draft: desk.p.draft.clone(),
        });
        desk
    }

    #[test]
    fn only_a_reviewed_draft_can_start_the_delay() {
        let ctx = egui::Context::default();
        let mut desk = queued(&ctx);
        desk.cancel_send();
        let sender = desk.p.accounts[0].clone();
        let auth = desk.sessions[&sender.email].clone();
        #[cfg(windows)]
        let folder = std::env::temp_dir().join(format!("mailwiz-undo-{}", std::process::id()));
        #[cfg(windows)]
        {
            std::fs::create_dir(&folder).unwrap();
            desk.path = Some(folder.join("mailbox.v1"));
        }
        desk.submit_reviewed(&ctx, sender.clone(), auth.clone(), true);
        assert!(desk.pending_send.is_none() && desk.job.is_none());
        desk.confirm = Confirm::Send;
        desk.submit_reviewed(&ctx, sender, auth, true);
        assert!(desk.pending_send.is_some() && desk.job.is_none());
        assert_eq!(desk.p.submission, Submission::Editing);
        desk.cancel_send();
        assert_eq!(desk.p.draft.files.len(), 1);
        #[cfg(windows)]
        {
            let path = desk.path.unwrap();
            let saved = Profile::load(&path).unwrap();
            assert!(saved.draft == desk.p.draft);
            assert_eq!(saved.submission, Submission::Editing);
            std::fs::remove_file(path).unwrap();
            std::fs::remove_dir(folder).unwrap();
        }
    }

    #[test]
    fn file_requests_leave_the_reviewed_countdown_and_recipients_intact() {
        let ctx = egui::Context::default();
        let mut desk = queued(&ctx);
        let draft = desk.p.draft.clone();
        let deadline = desk.pending_send.as_ref().unwrap().deadline;
        desk.open(&ctx, "fixture.eml".into());
        assert!(desk.pending_send.is_some() && desk.job.is_none());
        desk.choose(&ctx); // The countdown must block the native file picker too.
        assert_eq!(desk.pending_send.as_ref().unwrap().deadline, deadline);
        desk.finish_countdown(&ctx, deadline - Duration::from_secs(1));
        assert!(desk.job.is_none() && desk.pending_send.is_some());
        desk.cancel_send();
        assert!(desk.pending_send.is_none() && desk.job.is_none());
        assert!(desk.p.draft == draft);
    }

    #[test]
    fn countdown_is_never_restored_and_navigation_cancels() {
        let ctx = egui::Context::default();
        let mut desk = queued(&ctx);
        let deadline = desk.pending_send.as_ref().unwrap().deadline;
        desk.finish_countdown(&ctx, deadline - Duration::from_secs(1));
        assert!(desk.pending_send.is_some() && desk.job.is_none());
        let restored: Profile =
            serde_json::from_slice(&serde_json::to_vec(&desk.p).unwrap()).unwrap();
        assert!(restored.draft == desk.p.draft);
        assert_eq!(restored.submission, Submission::Editing);
        desk.go(View::Inbox);
        desk.finish_countdown(&ctx, deadline);
        assert!(desk.pending_send.is_none() && desk.job.is_none());
        assert!(desk.p.draft == restored.draft);
    }

    #[test]
    fn stalled_timer_or_changed_session_or_draft_cannot_send() {
        let ctx = egui::Context::default();
        for case in 0..6 {
            let mut desk = queued(&ctx);
            let mut at = desk.pending_send.as_ref().unwrap().deadline;
            match case {
                0 => at += Duration::from_secs(4),
                1 => desk.p.draft.bcc.clear(),
                2 => desk.sessions.clear(),
                3 => desk.p.accounts.clear(),
                4 => desk.p.draft.files.clear(),
                _ => desk.save_error = true,
            }
            desk.finish_countdown(&ctx, at);
            assert!(desk.pending_send.is_none() && desk.job.is_none());
            assert_eq!(desk.p.submission, Submission::Editing);
        }
    }

    #[test]
    fn failed_authorization_returns_only_the_matching_marked_draft_to_editing() {
        let ctx = egui::Context::default();
        for changed in [false, true] {
            let mut desk = queued(&ctx);
            let deadline = desk.pending_send.as_ref().unwrap().deadline;
            desk.finish_countdown(&ctx, deadline);
            assert_eq!(desk.p.submission, Submission::CheckDelivery);
            if changed {
                desk.p.draft.subject.push('!');
            }
            let start = Instant::now();
            while desk.job.is_some() && start.elapsed() < Duration::from_secs(5) {
                desk.poll(&ctx);
                std::thread::sleep(Duration::from_millis(5));
            }
            assert!(desk.job.is_none() && desk.pending_send.is_none());
            assert!(desk.notice.starts_with("Not sent."));
            assert_eq!(
                desk.p.submission,
                if changed {
                    Submission::CheckDelivery
                } else {
                    Submission::Editing
                }
            );
            assert_eq!(desk.p.draft.files.len(), 1);
        }
    }

    #[test]
    fn late_files_cannot_follow_a_replaced_or_queued_draft() {
        let ctx = egui::Context::default();
        let mut desk = queued(&ctx);
        desk.accept_file(desk.draft_epoch, attachment());
        assert_eq!(desk.p.draft.files.len(), 1);
        desk.cancel_send();
        let epoch = desk.draft_epoch;
        desk.reset_draft();
        desk.accept_file(epoch, attachment());
        assert!(desk.p.draft.empty());
        desk.confirm = Confirm::Send;
        desk.accept_file(desk.draft_epoch, attachment());
        assert!(!desk.p.draft.empty() && desk.confirm == Confirm::None);
    }

    #[test]
    fn sent_copy_has_metadata_only() {
        let mut p = ready();
        p.draft.files.push(attachment());
        p.submission = Submission::Accepted("2026-03-01T10:01:00Z".into());
        p.file_sent().unwrap();
        let file = &p.mail[0].data.attachments[0];
        assert_eq!(file.name, "timetable.txt");
        assert_eq!(file.size, 8);
        assert!(p.draft.empty() && p.mail[0].matches("has:attachment timetable"));
    }
    #[test]
    fn temporary_delivery_requires_explicit_consent_for_each_review() {
        let ctx = egui::Context::default();
        let mut desk = queued(&ctx);
        desk.cancel_send();
        assert!(desk.path.is_none());
        let sender = desk.p.accounts[0].clone();
        let auth = desk.sessions[&sender.email].clone();
        for _ in 0..2 {
            desk.confirm = Confirm::Send;
            desk.submit_reviewed(&ctx, sender.clone(), auth.clone(), false);
            assert!(desk.pending_send.is_none() && desk.job.is_none());
            assert!(desk.p.submission == Submission::Editing);
            assert!(desk.confirm == Confirm::None);
            desk.confirm = Confirm::Send;
            desk.submit_reviewed(&ctx, sender.clone(), auth.clone(), true);
            assert_eq!(desk.pending_send.is_some(), !cfg!(windows));
            desk.cancel_send();
        }
    }

    #[test]
    fn expired_review_never_becomes_send_now() {
        let ctx = egui::Context::default();
        let mut desk = queued(&ctx);
        desk.cancel_send();
        desk.p.undo_seconds = 0;
        desk.confirm = Confirm::Send;
        let when = Utc::now() - chrono::Duration::minutes(1);
        desk.schedule_time = Some(when);
        let sender = desk.p.accounts[0].clone();
        let auth = desk.sessions[&sender.email].clone();
        #[cfg(windows)]
        {
            // The expired schedule must fail before attempting to open a file.
            desk.path = Some(
                std::env::temp_dir()
                    .join("mailwiz-invalid-review")
                    .join("mailbox.v1"),
            );
        }
        desk.submit_reviewed(&ctx, sender, auth, true);
        assert!(desk.pending_send.is_none() && desk.job.is_none());
        assert_eq!(desk.schedule_time, Some(when));
        assert_eq!(desk.p.submission, Submission::Editing);
    }

    #[test]
    fn scheduled_send_is_explicit_local_and_never_resumes() {
        let ctx = egui::Context::default();
        let mut desk = queued(&ctx);
        desk.cancel_send();
        desk.p.undo_seconds = 0;
        let target = Utc::now() + chrono::Duration::hours(2);
        desk.schedule_time = Some(target);
        let sender = desk.p.accounts[0].clone();
        let auth = desk.sessions[&sender.email].clone();
        #[cfg(windows)]
        let folder = std::env::temp_dir().join(format!("mailwiz-later-{}", std::process::id()));
        #[cfg(windows)]
        {
            std::fs::create_dir(&folder).unwrap();
            desk.path = Some(folder.join("mailbox.v1"));
        }
        desk.confirm = Confirm::Send;
        desk.submit_reviewed(&ctx, sender, auth, true);
        let pending = desk.pending_send.as_ref().unwrap();
        assert_eq!(pending.scheduled, Some(target));
        let deadline = pending.deadline;
        assert!(pending.remaining(Instant::now()) > Duration::from_secs(7100));
        desk.finish_countdown(&ctx, deadline - Duration::from_secs(60));
        assert!(desk.pending_send.is_some() && desk.job.is_none());
        let profile = serde_json::to_string(&desk.p).unwrap();
        assert!(!profile.contains(&target.to_rfc3339()));
        let restored: Profile = serde_json::from_str(&profile).unwrap();
        assert!(restored.draft == desk.p.draft);
        assert!(restored.submission == Submission::Editing);
        // Advancing just the monotonic clock cannot send before wall time.
        desk.finish_countdown(&ctx, deadline);
        assert!(desk.job.is_none() && desk.pending_send.is_none());
        assert_eq!(desk.p.submission, Submission::Editing);
        #[cfg(windows)]
        {
            let path = desk.path.unwrap();
            std::fs::remove_file(path).unwrap();
            std::fs::remove_dir(folder).unwrap();
        }
    }

    #[test]
    fn slow_save_preserves_the_full_undo_interval() {
        let reviewed = Instant::now();
        for undo in [5, 10, 20, 30] {
            for latency in [0, 4, 6, 40] {
                let saved = reviewed + Duration::from_secs(latency);
                let pending = PendingSend::after_save(
                    Account::default(),
                    Draft::default(),
                    None,
                    undo,
                    saved,
                    Utc::now(),
                )
                .unwrap();
                assert_eq!(
                    pending.remaining(saved),
                    Duration::from_secs(u64::from(undo))
                );
                assert_eq!(
                    pending.remaining(pending.deadline - Duration::from_millis(1)),
                    Duration::from_millis(1)
                );
            }
        }
    }

    #[test]
    fn slow_save_preserves_the_target_or_rejects_the_schedule() {
        let reviewed = Utc::now();
        let target = reviewed + chrono::Duration::seconds(30);
        let saved = Instant::now();
        for (undo, latency, left) in [
            (20, 7, Some(23)),
            (20, 10, Some(20)),
            (20, 11, None),
            (0, 25, Some(5)),
            (0, 26, None),
            (0, 30, None),
            (0, 45, None),
        ] {
            let pending = PendingSend::after_save(
                Account::default(),
                Draft::default(),
                Some(target),
                undo,
                saved,
                reviewed + chrono::Duration::seconds(latency),
            );
            assert_eq!(
                pending.map(|p| p.remaining(saved)),
                left.map(Duration::from_secs)
            );
        }
    }

    #[test]
    fn deadline_guards_reject_past_times_and_preserve_undo_window() {
        let now = Utc::now();
        for seconds in [-1, 0, 4, 19, 604801] {
            assert!(schedule_delay(now + chrono::Duration::seconds(seconds), now, 20).is_none());
        }
        for seconds in [20, 3600, 604800] {
            assert_eq!(
                schedule_delay(now + chrono::Duration::seconds(seconds), now, 20),
                Some(Duration::from_secs(seconds as u64))
            );
        }
        assert!(schedule_delay(now + chrono::Duration::seconds(1), now, 0).is_none());
    }

    #[test]
    fn older_drafts_use_plain_text_and_formatting_is_reviewed() {
        let ctx = egui::Context::default();
        let mut desk = queued(&ctx);
        assert!(!desk.p.draft.formatted);
        desk.p.draft.formatted = true;
        let at = desk.pending_send.as_ref().unwrap().deadline;
        desk.finish_countdown(&ctx, at);
        assert!(desk.job.is_none() && desk.pending_send.is_none());
        assert!(desk.p.draft.formatted);
        assert!(desk.p.draft.validate().is_ok());
    }
    #[test]
    fn signature_limit_is_atomic() {
        let mut draft = Draft {
            body: "å".repeat(499_997),
            ..Default::default()
        };
        assert!(draft.append_signature("a"));
        assert!(!draft.append_signature("b"));
        assert_eq!(draft.body.chars().count(), 500_000);
    }
}
