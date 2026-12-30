//! Manual or opt-in timed refresh, at most one network fetch and one pending batch at a time.
use super::*;
use std::collections::VecDeque;

#[derive(Default)]
pub(super) struct Refresh {
    timed: bool,
    before: Option<mailwiz_delivery::InboxId>,
    queue: VecDeque<String>,
    total: usize,
    new: usize,
    skipped: usize,
    failures: usize,
    first_error: Option<String>,
}

impl Refresh {
    fn plan(
        accounts: &[Account],
        sessions: &HashMap<String, Session>,
        selected: Option<&str>,
    ) -> Self {
        let queue: VecDeque<_> = accounts
            .iter()
            .filter(|a| selected.is_none_or(|id| id == a.email) && sessions.contains_key(&a.email))
            .map(|a| a.email.clone())
            .collect();
        Self {
            total: queue.len(),
            queue,
            ..Default::default()
        }
    }

    fn accept(
        &mut self,
        p: &mut Profile,
        selected: &mut Option<usize>,
        sync_state: &mut remote::SyncState,
        result: jobs::Output,
    ) -> bool {
        let address = self.queue.pop_front().unwrap_or_default();
        let outcome = match result {
            Ok(Change::Page(batch)) => {
                self.skipped += batch.skipped;
                sync_state.accept(p, &address, batch)
            }
            Ok(Change::Mail(batch, skipped)) => {
                self.skipped += skipped;
                p.insert_with_updates(batch).map_err(|e| e.to_string())
            }
            Err(e) => Err(e),
            _ => Err("Invalid mailbox response".into()),
        };
        match outcome {
            Ok((n, upgraded)) => {
                self.new += n;
                // insert prepends new items. Retain the reader, even if a different
                // message was selected while the network request was running.
                if let Some(i) = selected {
                    *i += n;
                }
                n > 0 || upgraded
            }
            Err(e) => {
                self.failures += 1;
                self.first_error
                    .get_or_insert_with(|| format!("{address} · {e}"));
                false
            }
        }
    }

    fn summary(&self, sv: bool) -> String {
        let mut msg = if sv {
            format!("{} nya · {} överhoppade", self.new, self.skipped)
        } else {
            format!("{} new messages · {} skipped", self.new, self.skipped)
        };
        if let Some(e) = &self.first_error {
            msg = format!(
                "{} {} · {e} · {msg}",
                self.failures,
                t(sv, "failed", "misslyckades")
            );
        }
        msg
    }
}

// Only active for this run. Never start a new session or make changes to a server.
#[derive(Default)]
pub(super) struct Schedule {
    next: Option<Instant>,
    minutes: u32,
    alert: bool,
}

impl Schedule {
    fn set(&mut self, minutes: u32, now: Instant) {
        self.minutes = minutes;
        self.next = (minutes != 0).then(|| now + Duration::from_secs(u64::from(minutes) * 60));
    }
    fn remaining(&self, now: Instant) -> Option<Duration> {
        self.next.map(|next| next.saturating_duration_since(now))
    }
}

impl Desk {
    pub(super) fn inbox_schedule(&mut self, ui: &mut egui::Ui, sv: bool) {
        if self.demo || self.sessions.is_empty() {
            self.schedule = Schedule::default();
            return;
        }
        let title = t(
            sv,
            "Check all connected inboxes",
            "Hämta från alla anslutna inkorgar",
        );
        wiz_ui::settings::settings_card(ui, title, None, |ui| {
            let mut minutes = self.schedule.minutes;
            ui.horizontal_wrapped(|ui| {
                for (n, name) in [
                    (0, t(sv, "Manual", "Manuellt")),
                    (5, "5 min"),
                    (15, "15 min"),
                    (30, "30 min"),
                ] {
                    wiz_ui::radio_value(ui, &mut minutes, n, name);
                }
            });
            if minutes != self.schedule.minutes {
                self.schedule.set(minutes, Instant::now());
            }
            if minutes != 0 {
                let _ = wiz_ui::checkbox(
                    ui,
                    &mut self.schedule.alert,
                    t(
                        sv,
                        "Signal new mail in the taskbar or Dock",
                        "Visa ny e-post i aktivitetsfältet eller Dock",
                    ),
                );
            }
            ui.small(t(
                sv,
                "While the app is running this session. Stops on a failed check or a new connection.",
                "Medan appen körs i den här sessionen. Stoppas vid fel eller ny anslutning.",
            ));
        });
    }

    pub(super) fn check_scheduled(&mut self, ctx: &egui::Context) {
        if self.demo || self.sessions.is_empty() {
            self.schedule = Schedule::default();
            return;
        }
        if self.pending_send.is_some()
            || self.migration.is_some()
            || self.job.is_some()
            || self.confirm != Confirm::None
            || self.save_error
        {
            return;
        }
        let now = Instant::now();
        let Some(wait) = self.schedule.remaining(now) else {
            return;
        };
        if !wait.is_zero() {
            ctx.request_repaint_after(wait);
            return;
        }
        let mut plan = Refresh::plan(&self.p.accounts, &self.sessions, None);
        if plan.total == 0 {
            self.schedule = Schedule::default();
            return;
        }
        plan.timed = true;
        self.advance(ctx, plan);
    }

    pub(super) fn sync(&mut self, ctx: &egui::Context) {
        if self.job.is_some() {
            return;
        }
        if self.account.as_deref() == Some("") {
            self.choose(ctx);
            return;
        }
        let plan = Refresh::plan(&self.p.accounts, &self.sessions, self.account.as_deref());
        if plan.total == 0 || self.demo {
            self.go(View::Accounts);
            self.notice = t(
                self.p.appearance.sv,
                "Sign in to check an inbox.",
                "Logga in för att hämta e-post.",
            )
            .into();
            return;
        }
        self.advance(ctx, plan);
    }
    pub(super) fn load_older(&mut self, ctx: &egui::Context, before: mailwiz_delivery::InboxId) {
        if self.demo || self.job.is_some() || self.account.is_none() {
            return;
        }
        let mut plan = Refresh::plan(&self.p.accounts, &self.sessions, self.account.as_deref());
        plan.before = Some(before);
        self.advance(ctx, plan);
    }
    fn advance(&mut self, ctx: &egui::Context, mut plan: Refresh) {
        let sv = self.p.appearance.sv;
        while let Some(id) = plan.queue.front() {
            if let Some(account) = self.p.accounts.iter().find(|a| &a.email == id).cloned()
                && let Some(secret) = self.sessions.get(id).cloned()
            {
                let name = format!(
                    "{} {}/{} · {id}",
                    t(sv, "Checking inbox", "Hämtar e-post"),
                    plan.total - plan.queue.len() + 1,
                    plan.total
                );
                let saved = self.saved_access(&account);
                let before = plan.before;
                self.job = Some(Job::start(ctx, &name, move || {
                    jobs::sync(account, secret, saved, before)
                }));
                self.refresh = Some(plan);
                return;
            }
            plan.accept(
                &mut self.p,
                &mut self.selected,
                &mut self.sync_state,
                Err("Signed out".into()),
            );
        }
        if plan.timed && plan.new > 0 && self.schedule.alert && !ctx.input(|i| i.focused) {
            ctx.send_viewport_cmd(egui::ViewportCommand::RequestUserAttention(
                egui::UserAttentionType::Informational,
            ));
        }
        if plan.failures > 0 && self.schedule.minutes != 0 {
            self.schedule = Schedule::default();
            self.notice = format!(
                "{} · {}",
                t(
                    sv,
                    "Automatic checks stopped",
                    "Automatisk hämtning avbröts"
                ),
                plan.summary(sv)
            );
        } else {
            if plan.timed || self.account.is_none() {
                self.schedule.set(self.schedule.minutes, Instant::now());
            }
            if !plan.timed || plan.new != 0 || plan.skipped != 0 || plan.failures != 0 {
                self.notice = plan.summary(sv);
            }
        }
    }
    pub(super) fn refreshed(
        &mut self,
        ctx: &egui::Context,
        mut plan: Refresh,
        result: jobs::Output,
    ) {
        if plan.accept(
            &mut self.p,
            &mut self.selected,
            &mut self.sync_state,
            result,
        ) {
            self.dirty();
        }
        self.advance(ctx, plan);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn checks_wait_for_opt_in_and_coalesce_missed_intervals() {
        let start = Instant::now();
        let mut schedule = Schedule::default();
        assert_eq!(schedule.remaining(start), None);
        schedule.set(5, start);
        assert_eq!(schedule.remaining(start), Some(Duration::from_secs(300)));
        let later = start + Duration::from_secs(1800);
        assert_eq!(schedule.remaining(later), Some(Duration::ZERO));
        schedule.set(schedule.minutes, later);
        assert_eq!(schedule.remaining(later), Some(Duration::from_secs(300)));
        schedule.set(0, later);
        assert_eq!(schedule.remaining(later), None);
    }
    #[test]
    fn a_failed_check_disables_the_timer_without_reconnecting() {
        let ctx = egui::Context::default();
        let mut desk = Desk::new(&ctx, true, View::Inbox);
        desk.schedule.set(5, Instant::now());
        let plan = Refresh {
            failures: 1,
            timed: true,
            first_error: Some("Offline".into()),
            ..Default::default()
        };
        desk.advance(&ctx, plan);
        assert_eq!(desk.schedule.remaining(Instant::now()), None);
        assert!(desk.job.is_none() && desk.notice.contains("Offline"));
        desk.schedule.set(5, Instant::now());
        desk.check_scheduled(&ctx);
        assert!(desk.schedule.next.is_none() && desk.job.is_none());
    }
    #[test]
    fn timer_runs_across_views_but_respects_confirmations_and_serializes_sessions() {
        let ctx = egui::Context::default();
        let mut desk = Desk::new(&ctx, true, View::Calendar);
        // Keep the disposable in-memory profile. Empty servers and secrets guarantee
        // both jobs fail validation locally, before a transport can be opened.
        desk.demo = false;
        for email in ["one@example.invalid", "two@example.invalid"] {
            desk.p.accounts.push(Account {
                email: email.into(),
                ..Default::default()
            });
            desk.sessions
                .insert(email.into(), Session::password(Secret::default()));
        }
        desk.account = Some("two@example.invalid".into());
        desk.schedule.set(5, Instant::now());
        desk.schedule.next = Some(Instant::now());
        desk.confirm = Confirm::Send;
        desk.check_scheduled(&ctx);
        assert!(desk.job.is_none());
        desk.confirm = Confirm::None;
        desk.check_scheduled(&ctx);
        assert_eq!(desk.refresh.as_ref().unwrap().total, 2);
        assert!(desk.refresh.as_ref().unwrap().timed);
        for pending in [2, 1] {
            desk.check_scheduled(&ctx);
            assert_eq!(desk.refresh.as_ref().unwrap().queue.len(), pending);
            let result = desk
                .job
                .take()
                .unwrap()
                .rx
                .recv_timeout(Duration::from_secs(5))
                .unwrap();
            assert!(result.is_err());
            let plan = desk.refresh.take().unwrap();
            desk.refreshed(&ctx, plan, result);
        }
        assert!(desk.job.is_none() && desk.refresh.is_none());
        assert_eq!(desk.schedule.minutes, 0);
        assert_eq!(desk.account.as_deref(), Some("two@example.invalid"));
    }
    #[test]
    fn unified_refresh_uses_only_connected_mailboxes_and_preserves_selection_after_partial_failure()
    {
        let accounts: Vec<_> = ["one", "two", "signed-out"]
            .map(|email| Account {
                email: email.into(),
                ..Default::default()
            })
            .into();
        let sessions = HashMap::from([
            ("one".into(), Session::password(Secret::default())),
            ("two".into(), Session::password(Secret::default())),
        ]);
        assert_eq!(
            Refresh::plan(&accounts, &sessions, Some("two")).queue,
            ["two"]
        );
        assert_eq!(
            Refresh::plan(&accounts, &sessions, Some("signed-out")).total,
            0
        );
        let mut plan = Refresh::plan(&accounts, &sessions, None);
        assert_eq!(plan.queue, ["one", "two"]);
        let mut p = Profile::default();
        p.insert(vec![Item::new(Default::default(), "old")])
            .unwrap();
        let mut selected = Some(0);
        assert!(!plan.accept(
            &mut p,
            &mut selected,
            &mut remote::SyncState::default(),
            Err("Offline".into())
        ));
        let batch = vec![
            Item::new(Default::default(), "two"),
            Item::new(Default::default(), "two"),
        ];
        assert!(plan.accept(
            &mut p,
            &mut selected,
            &mut remote::SyncState::default(),
            Ok(Change::Mail(batch, 3))
        ));
        assert_eq!(p.mail[selected.unwrap()].account, "old");
        assert_eq!((plan.new, plan.skipped, plan.failures), (1, 3, 1));
        assert!(plan.queue.is_empty() && plan.summary(false).contains("one · Offline"));
    }
}
