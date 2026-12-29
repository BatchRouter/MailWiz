//! One explicit refresh, at most one network fetch and one pending batch at a time.
use super::*;
use std::collections::VecDeque;

#[derive(Default)]
pub(super) struct Refresh {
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
        sessions: &HashMap<String, Secret>,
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
        result: jobs::Output,
    ) -> bool {
        let address = self.queue.pop_front().unwrap_or_default();
        let outcome = match result {
            Ok(Change::Mail(batch, skipped)) => {
                self.skipped += skipped;
                p.insert(batch).map_err(|e| e.to_string())
            }
            Err(e) => Err(e),
            _ => Err("Invalid mailbox response".into()),
        };
        match outcome {
            Ok(n) => {
                self.new += n;
                // insert prepends new items. Retain the reader, even if a different
                // message was selected while the network request was running.
                if let Some(i) = selected {
                    *i += n;
                }
                n > 0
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

impl Desk {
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
                self.job = Some(Job::start(ctx, &name, move || jobs::sync(account, secret)));
                self.refresh = Some(plan);
                return;
            }
            plan.accept(&mut self.p, &mut self.selected, Err("Signed out".into()));
        }
        self.notice = plan.summary(sv);
    }
    pub(super) fn refreshed(
        &mut self,
        ctx: &egui::Context,
        mut plan: Refresh,
        result: jobs::Output,
    ) {
        if plan.accept(&mut self.p, &mut self.selected, result) {
            self.dirty();
        }
        self.advance(ctx, plan);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
            ("one".into(), Secret::default()),
            ("two".into(), Secret::default()),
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
        assert!(!plan.accept(&mut p, &mut selected, Err("Offline".into())));
        let batch = vec![
            Item::new(Default::default(), "two"),
            Item::new(Default::default(), "two"),
        ];
        assert!(plan.accept(&mut p, &mut selected, Ok(Change::Mail(batch, 3))));
        assert_eq!(p.mail[selected.unwrap()].account, "old");
        assert_eq!((plan.new, plan.skipped, plan.failures), (1, 3, 1));
        assert!(plan.queue.is_empty() && plan.summary(false).contains("one · Offline"));
    }
}
