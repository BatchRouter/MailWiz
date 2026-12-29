//! Save a conservative marker *before* SMTP. A crash, rejected request or lost
//! acknowledgement must never silently turn a submission into a sendable draft.
use super::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Submission {
    #[default]
    Editing,
    CheckDelivery,
    Accepted(String),
}

impl Draft {
    pub fn validate(&self) -> Result<(), String> {
        mailwiz_delivery::validate_message(
            &self.from,
            &self.to,
            &self.cc,
            &self.bcc,
            &self.subject,
            &self.body,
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
    pub(super) fn submit_reviewed(&mut self, ctx: &egui::Context, sender: Account, auth: Secret) {
        if self.demo || self.job.is_some() || self.confirm != Confirm::Send {
            return;
        }
        self.confirm = Confirm::None;
        if self.original_profile_failed || (cfg!(windows) && self.path.is_none()) {
            self.notice = "Reopen your saved profile before sending.".into();
            return;
        }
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
        self.job = Some(Job::start(ctx, name, move || {
            jobs::send(sender, auth, draft)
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
        let mut p = ready();
        assert!(p.begin_submission("other@example.invalid").is_err());
        p.draft.to = "bad".into();
        assert!(p.begin_submission("m@example.invalid").is_err());
        assert_eq!(p.submission, Submission::Editing);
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
