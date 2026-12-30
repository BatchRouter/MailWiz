//! Thunderbird account setup. Read local settings on a worker and require a
//! separate selection before saving. Only the existing sign-in flow connects.
use super::*;
use thunderbird::{Candidate, ProfileSource};

#[derive(Default)]
pub(super) enum Review {
    #[default]
    Start,
    Profiles(Vec<ProfileSource>),
    Settings(Vec<(Candidate, bool)>),
}

impl Desk {
    fn writable_profile(&self) -> bool {
        !self.demo
            && !self.original_profile_failed
            && !self.save_error
            && self.path.is_some()
            && self._lock.is_some()
    }

    fn import_allowed(&self) -> bool {
        self.writable_profile()
            && self.job.is_none()
            && self.pending_send.is_none()
            && !self.login.in_progress()
            && self.view == View::Accounts
    }
    pub(super) fn thunderbird_button(&mut self, ui: &mut egui::Ui) -> bool {
        let sv = self.p.appearance.sv;
        if self.login.in_progress() {
            return false;
        }
        let response = ui.add_enabled(
            self.job.is_none() && self.pending_send.is_none(),
            Button::secondary(
                Icon::Open,
                t(sv, "Import from Thunderbird", "Importera från Thunderbird"),
            ),
        );
        if response.clicked() {
            self.go(View::Accounts);
            self.notice.clear();
            self.migration = Some(Review::Start);
            return true;
        }
        false
    }

    fn review_settings(&mut self, ctx: &egui::Context, source: Option<PathBuf>) {
        if !self.import_allowed() || self.migration.is_none() {
            return;
        }
        self.migration = Some(Review::Start);
        self.notice.clear();
        let title = t(
            self.p.appearance.sv,
            "Reading local settings…",
            "Läser lokala inställningar…",
        );
        self.job = Some(Job::start(ctx, title, move || {
            let result = if let Some(path) = source {
                thunderbird::scan(&path).map(|rows| {
                    Review::Settings(rows.into_iter().map(|row| (row, false)).collect())
                })
            } else {
                thunderbird::discover().map(Review::Profiles)
            };
            Ok(Change::Thunderbird(result))
        }));
    }

    fn store_selected(
        &mut self,
        rows: &[(Candidate, bool)],
        sv: bool,
    ) -> Result<usize, &'static str> {
        if !self.import_allowed() {
            return Err(t(
                sv,
                "Finish setup in a writable profile first.",
                "Slutför inställningen i en skrivbar profil först.",
            ));
        }
        let mut additions = Vec::new();
        for (row, selected) in rows {
            if !selected {
                continue;
            }
            let account = row
                .account
                .as_ref()
                .map_err(|_| t(sv, "Unsupported settings.", "Inställningarna stöds inte."))?;
            if !eligible(account, &self.p)
                || additions
                    .iter()
                    .any(|a: &Account| a.email.eq_ignore_ascii_case(&account.email))
            {
                return Err(t(
                    sv,
                    "Check the selected addresses and servers again.",
                    "Kontrollera valda adresser och servrar igen.",
                ));
            }
            additions.push(account.clone());
        }
        if additions.is_empty() {
            return Err(t(sv, "Select an account first.", "Välj ett konto först."));
        }
        // Save once. A failed atomic write must leave existing unsaved edits
        // intact and remove only the newly added settings from memory.
        let start = self.p.accounts.len();
        self.p.accounts.extend(additions);
        self.dirty();
        self.flush();
        if self.save_error {
            self.p.accounts.truncate(start);
            return Err(t(
                sv,
                "Settings were not added. Check your profile and try again.",
                "Inga inställningar lades till. Kontrollera profilen och försök igen.",
            ));
        }
        Ok(self.p.accounts.len() - start)
    }

    pub(super) fn import_review(&mut self, ui: &mut egui::Ui, sv: bool) {
        let tr = |en, sw| t(sv, en, sw);
        let Some(mut review) = self.migration.take() else {
            return;
        };
        let mut close = false;
        let mut scan = None;
        let mut save = false;
        let ready = self.writable_profile();
        wiz_ui::settings::settings_card(
            ui,
            tr("Import from Thunderbird", "Importera från Thunderbird"),
            Some(tr(
                "Copy server settings only. Passwords, tokens and messages stay in Thunderbird. No sign-in or sync starts here.",
                "Kopiera bara serverinställningar. Lösenord, token och meddelanden stannar i Thunderbird. Ingen inloggning eller synkronisering startar här.",
            )),
            |ui| {
                if !ready {
                    ui.label(tr(
                        "Open a writable saved profile to import settings.",
                        "Öppna en skrivbar sparad profil för att importera inställningar.",
                    ));
                } else if let Some(task) = &self.job {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(&task.name);
                    });
                } else {
                    ui.horizontal_wrapped(|ui| {
                        if ui
                            .add(Button::secondary(
                                Icon::Search,
                                tr("Find profiles", "Hitta profiler"),
                            ))
                            .clicked()
                        {
                            scan = Some(None);
                        }
                        if ui
                            .add(Button::secondary(
                                Icon::Open,
                                tr("Choose folder…", "Välj mapp…"),
                            ))
                            .clicked()
                            && let Some(folder) = rfd::FileDialog::new().pick_folder()
                        {
                            scan = Some(Some(folder));
                        }
                    });
                    match &mut review {
                        Review::Start => {
                            ui.label(tr(
                                "Look for local profiles or choose the folder containing prefs.js.",
                                "Sök efter lokala profiler eller välj mappen med prefs.js.",
                            ));
                        }
                        Review::Profiles(profiles) => {
                            if profiles.is_empty() {
                                ui.label(tr(
                                    "No profiles found. Choose the folder containing prefs.js.",
                                    "Inga profiler hittades. Välj mappen med prefs.js.",
                                ));
                            }
                            for profile in profiles {
                                if ui
                                    .add(Button::secondary(Icon::Network, &profile.label))
                                    .on_hover_text(profile.path.display().to_string())
                                    .clicked()
                                {
                                    scan = Some(Some(profile.path.clone()));
                                }
                            }
                        }
                        Review::Settings(rows) => {
                            if rows.is_empty() {
                                ui.label(tr(
                                    "No accounts found in this profile.",
                                    "Inga konton hittades i den här profilen.",
                                ));
                            }
                            for (i, (row, selected)) in rows.iter_mut().enumerate() {
                                ui.push_id(i, |ui| {
                                    ui.separator();
                                    match &row.account {
                                        Err(reason) => {
                                            ui.label(&row.label);
                                            ui.small(reason);
                                        }
                                        Ok(account) if !eligible(account, &self.p) => {
                                            ui.label(&row.label);
                                            ui.small(tr(
                                                "Already saved or unavailable.",
                                                "Redan sparat eller otillgängligt.",
                                            ));
                                        }
                                        Ok(account) => {
                                            wiz_ui::checkbox(ui, selected, &account.email);
                                            if !account.username.is_empty() {
                                                ui.small(format!(
                                                    "{} · {}",
                                                    tr("Login", "Användarnamn"),
                                                    account.username
                                                ));
                                            }
                                            ui.small(if account.oauth {
                                                tr("Browser sign-in", "Webbläsarinloggning")
                                            } else {
                                                tr(
                                                    "Password or app password",
                                                    "Lösenord eller applösenord",
                                                )
                                            });
                                            ui.small(format!(
                                                "IMAP · {}:{} TLS",
                                                account.imap_host, account.imap_port
                                            ));
                                            let transport = if account.smtp_port == 465 {
                                                "TLS"
                                            } else {
                                                "STARTTLS"
                                            };
                                            ui.small(format!(
                                                "SMTP · {}:{} {transport}",
                                                account.smtp_host, account.smtp_port
                                            ));
                                        }
                                    }
                                });
                            }
                            let n = rows.iter().filter(|(_, selected)| *selected).count();
                            if n > 0 {
                                ui.label(tr(
                                    "Verify the servers before signing in. Each account starts disconnected.",
                                    "Kontrollera servrarna före inloggning. Alla konton börjar frånkopplade.",
                                ));
                            }
                            save = ui
                                .add_enabled(
                                    n > 0,
                                    Button::primary(
                                        Icon::Plus,
                                        &format!(
                                            "{} ({n})",
                                            tr("Import selected", "Importera valda")
                                        ),
                                    ),
                                )
                                .clicked();
                        }
                    }
                }
                if !self.notice.is_empty() {
                    ui.label(&self.notice);
                }
                close = ui
                    .add(Button::quiet(Icon::Close, tr("Cancel", "Avbryt")))
                    .clicked();
            },
        );
        if close {
            self.notice.clear();
        } else if let Some(path) = scan {
            self.migration = Some(review);
            self.review_settings(ui.ctx(), path);
        } else if save && let Review::Settings(rows) = &review {
            match self.store_selected(rows, sv) {
                Ok(n) => {
                    self.notice = format!(
                        "{} {n}. {}",
                        tr("Accounts added:", "Konton tillagda:"),
                        tr(
                            "Choose Connect to review sign-in for each address.",
                            "Välj Anslut för att granska inloggningen för varje adress."
                        )
                    );
                    ui.ctx().request_repaint();
                }
                Err(reason) => {
                    self.notice = reason.into();
                    self.migration = Some(review);
                }
            }
        } else {
            self.migration = Some(review);
        }
    }
}

fn eligible(account: &Account, p: &Profile) -> bool {
    account.validate().is_ok()
        && !p
            .accounts
            .iter()
            .any(|a| a.email.eq_ignore_ascii_case(&account.email))
        && !p.vault_keys.contains_key(&account.email)
        && !p.client_ids.contains_key(&account.email)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::startup_tests::{Fixture, frame};

    fn row(email: &str, selected: bool) -> (Candidate, bool) {
        (
            Candidate {
                label: email.into(),
                account: Ok(Account {
                    email: email.into(),
                    imap_host: "in.example.invalid".into(),
                    smtp_host: "out.example.invalid".into(),
                    ..Default::default()
                }),
            },
            selected,
        )
    }

    #[test]
    fn temporary_or_failed_profiles_cannot_discover_or_add_addresses() {
        let ctx = egui::Context::default();
        let mut desk = Desk::new(&ctx, true, View::Accounts);
        desk.migration = Some(Review::Start);
        for demo in [true, false] {
            desk.demo = demo;
            desk.review_settings(&ctx, None);
            assert!(desk.job.is_none());
            assert!(
                desk.store_selected(&[row("temporary@example.invalid", true)], false)
                    .is_err()
            );
            assert!(desk.p.accounts.is_empty() && desk.sessions.is_empty() && desk.dirty.is_none());
        }
    }

    #[test]
    fn compact_review_shows_endpoints_and_disables_unavailable_rows() {
        let ctx = egui::Context::default();
        let dir = Fixture::new("review");
        let mut desk = Desk::new(&ctx, true, View::Accounts);
        desk.demo = false;
        desk.path = Some(dir.0.join("mailbox.v1"));
        desk._lock = Some(store::lock(desk.path.as_deref().unwrap()).unwrap());
        desk.p
            .accounts
            .push(row("OLD@example.invalid", false).0.account.unwrap());
        let mut unsupported = row("pop@example.invalid", false);
        unsupported.0.account = Err("POP is unavailable".into());
        for sv in [false, true] {
            desk.p.appearance.sv = sv;
            desk.migration = Some(Review::Settings(vec![
                row("old@example.invalid", false),
                unsupported.clone(),
                row("one@example.invalid", false),
            ]));
            let out = frame(&ctx, &mut desk, &[]);
            let labels = out
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::Shape::Text(txt) => Some(txt.galley.text()),
                    _ => None,
                })
                .collect::<Vec<_>>()
                .join("\n");
            for phrase in [
                "one@example.invalid",
                "in.example.invalid:993",
                "out.example.invalid:465",
                "POP is unavailable",
                t(sv, "Already saved", "Redan sparat"),
                t(sv, "Import selected", "Importera valda"),
            ] {
                assert!(labels.contains(phrase), "{phrase}: {labels}");
            }
            assert!(desk.job.is_none() && desk.p.accounts.len() == 1 && desk.sessions.is_empty());
        }
    }

    #[cfg(windows)]
    #[test]
    fn only_selected_settings_persist_disconnected_and_failed_writes_roll_back() {
        let dir = Fixture::new("mixed");
        let ctx = egui::Context::default();
        let path = dir.0.join("mailbox.v1");
        let mut desk = Desk::with_profile(&ctx, false, View::Accounts, Some(path.clone()));
        let mut old = row("Old@example.invalid", false).0.account.unwrap();
        old.smtp_host = "saved.example.invalid".into();
        desk.p.accounts.push(old.clone());
        desk.p.signature = "Keep this signature".into();
        desk.p.draft.to = "unchanged@example.invalid".into();
        let mut unsupported = row("pop@example.invalid", false);
        unsupported.0.account = Err("POP is unavailable".into());
        let mut rows = vec![
            row("old@example.invalid", false),
            unsupported,
            row("one@example.invalid", false),
            row("two@example.invalid", false),
            row("skipped@example.invalid", false),
        ];
        assert!(desk.store_selected(&rows, false).is_err());
        rows[2].1 = true;
        rows[3].1 = true;
        for i in [0, 1] {
            rows[i].1 = true;
            assert!(desk.store_selected(&rows, false).is_err());
            assert!(desk.p.accounts == [old.clone()] && !path.exists());
            rows[i].1 = false;
        }
        let mut twice = vec![
            row("x@example.invalid", true),
            row("X@example.invalid", true),
        ];
        assert!(desk.store_selected(&twice, false).is_err());
        twice[1].1 = false;
        desk.original_profile_failed = true;
        assert!(desk.store_selected(&twice, false).is_err());
        desk.original_profile_failed = false;
        assert_eq!(desk.store_selected(&rows, false), Ok(2));
        assert!(desk.job.is_none() && desk.sessions.is_empty() && desk.login.secret.is_empty());
        let expected = desk.p.accounts.clone();
        let bytes = std::fs::read(&path).unwrap();
        assert!(desk.store_selected(&rows, false).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
        drop(desk);
        let mut restored = Desk::with_profile(&ctx, false, View::Accounts, Some(path.clone()));
        assert_eq!(restored.p.accounts, expected);
        assert!(restored.p.accounts[0] == old && restored.p.accounts.len() == 3);
        assert!(
            restored.p.mail.is_empty()
                && restored.p.vault_keys.is_empty()
                && restored.p.client_ids.is_empty()
        );
        assert!(restored.sessions.is_empty() && restored.job.is_none());
        assert!(!eligible(&restored.p.accounts[1], &restored.p));
        assert!(restored.store_selected(&rows, false).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
        assert_eq!(restored.p.draft.to, "unchanged@example.invalid");
        assert_eq!(restored.p.signature, "Keep this signature");
        restored.path = Some(dir.0.clone()); // Synthetic directory cannot be replaced with a file.
        assert!(restored.store_selected(&twice, false).is_err());
        assert!(restored.save_error && restored.p.accounts == expected);
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
    }

    #[cfg(windows)]
    fn click(ctx: &egui::Context, desk: &mut Desk, name: &str) {
        use eframe::App;
        frame(ctx, desk, &[]);
        let output = frame(ctx, desk, &[]);
        let pos = output
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Text(txt) if txt.galley.text() == name => {
                    Some(txt.pos + txt.galley.size() / 2.)
                }
                _ => None,
            })
            .unwrap_or_else(|| panic!("Missing action {name}"));
        for pressed in [true, false] {
            let _ = ctx.run_ui(
                egui::RawInput {
                    events: vec![
                        egui::Event::PointerMoved(pos),
                        egui::Event::PointerButton {
                            pos,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: egui::Modifiers::NONE,
                        },
                    ],
                    ..Default::default()
                },
                |ui| desk.ui(ui, &mut eframe::Frame::_new_kittest()),
            );
        }
    }

    #[test]
    fn cancellation_during_review_ignores_late_results() {
        let ctx = egui::Context::default();
        let mut desk = Desk::new(&ctx, true, View::Accounts);
        let (tx, rx) = std::sync::mpsc::channel();
        desk.migration = Some(Review::Start);
        desk.job = Some(Job {
            name: "Fixture scan".into(),
            rx,
            can_close: false,
            restoring: false,
        });
        desk.go(View::Inbox);
        desk.go(View::Accounts);
        tx.send(Ok(Change::Thunderbird(Ok(Review::Settings(vec![row(
            "late@example.invalid",
            false,
        )])))))
        .unwrap();
        desk.poll(&ctx);
        assert!(desk.job.is_none() && desk.migration.is_none() && desk.p.accounts.is_empty());
    }
    #[cfg(windows)]
    #[test]
    fn synthetic_scan_requires_review_and_leaving_accounts_discards_its_result() {
        let dir = Fixture::new("source");
        std::fs::write(
            dir.0.join("prefs.js"),
            r#"
user_pref("mail.accountmanager.accounts","account1,account2");
user_pref("mail.account.account1.server","server1");
user_pref("mail.account.account2.server","server2");
user_pref("mail.server.server2.type","none");
user_pref("mail.account.account1.identities","id1");
user_pref("mail.identity.id1.useremail","tester@example.invalid");
user_pref("mail.server.server1.type","imap");
user_pref("mail.server.server1.hostname","imap.example.invalid");
user_pref("mail.server.server1.userName","tester@example.invalid");
user_pref("mail.server.server1.socketType",3);
user_pref("mail.server.server1.port",993);
user_pref("mail.smtp.defaultserver","smtp1");
user_pref("mail.smtpserver.smtp1.hostname","smtp.example.invalid");
user_pref("mail.smtpserver.smtp1.username","tester@example.invalid");
user_pref("mail.smtpserver.smtp1.port",465);
user_pref("mail.smtpserver.smtp1.try_ssl",3);
"#,
        )
        .unwrap();
        let ctx = egui::Context::default();
        let path = dir.0.join("mailbox.v1");
        let mut desk = Desk::with_profile(&ctx, false, View::Accounts, Some(path.clone()));
        for cancel in [true, false] {
            desk.go(View::Accounts);
            click(&ctx, &mut desk, "Import from Thunderbird");
            assert!(matches!(desk.migration, Some(Review::Start)));
            // Replace discovery with one synthetic source. Its button uses the
            // same dispatch as Find profiles and a completed native picker.
            desk.migration = Some(Review::Profiles(vec![ProfileSource {
                label: "Synthetic profile".into(),
                path: dir.0.clone(),
            }]));
            click(&ctx, &mut desk, "Synthetic profile");
            assert!(desk.job.is_some() || matches!(&desk.migration, Some(Review::Settings(_))));
            if cancel {
                desk.go(View::Inbox);
            }
            let limit = Instant::now() + Duration::from_secs(5);
            while desk.job.is_some() && Instant::now() < limit {
                desk.poll(&ctx);
                std::thread::sleep(Duration::from_millis(5));
            }
            assert!(desk.job.is_none() && desk.sessions.is_empty() && desk.p.accounts.is_empty());
            assert!(!path.exists());
            if cancel {
                assert!(desk.migration.is_none());
            }
        }
        let Some(Review::Settings(rows)) = &desk.migration else {
            panic!("{}", desk.notice)
        };
        assert_eq!(rows.len(), 1);
        assert!(!rows[0].1);
        let a = rows[0].0.account.as_ref().unwrap();
        assert_eq!((a.imap_port, a.smtp_port), (993, 465));
        assert!(!a.oauth);
        click(&ctx, &mut desk, "tester@example.invalid");
        assert!(!path.exists());
        click(&ctx, &mut desk, "Import selected (1)");
        assert!(desk.migration.is_none() && desk.p.accounts.len() == 1 && path.exists());
        assert!(desk.sessions.is_empty() && desk.job.is_none() && desk.login.secret.is_empty());
        assert!(desk.notice.starts_with("Accounts added: 1."));
        click(&ctx, &mut desk, "Connect");
        assert_eq!(desk.login.account, desk.p.accounts[0]);
        assert!(desk.sessions.is_empty() && desk.job.is_none() && desk.login.secret.is_empty());
    }
}
