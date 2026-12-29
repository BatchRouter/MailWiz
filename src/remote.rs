//! Server identity is independent of sender headers. A write permission lives
//! only for messages actually fetched in the current authenticated session.
use super::*;
use mailwiz_delivery::{InboxFlag, InboxId, InboxMessage};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashSet;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Origin {
    binding: String,
    id: InboxId,
    pub seen: bool,
    pub flagged: bool,
    revision: Option<u64>,
}
fn binding(a: &Account) -> String {
    format!(
        "{:x}",
        Sha256::digest(serde_json::to_vec(a).expect("account"))
    )
}
impl Origin {
    pub fn from_message(a: &Account, m: &InboxMessage) -> Self {
        Self {
            binding: binding(a),
            id: m.id,
            seen: m.seen,
            flagged: m.flagged,
            revision: m.modseq,
        }
    }
    pub fn key(&self) -> String {
        format!(
            "inbox/{}/{}/{}",
            self.binding, self.id.uid_validity, self.id.uid
        )
    }
    fn matches(&self, a: &Account, item: &Item) -> bool {
        !item.sent
            && item.account == a.email
            && self.id.uid != 0
            && self.id.uid_validity != 0
            && self.binding == binding(a)
            && self.key() == item.key
    }
}
pub struct Batch {
    pub items: Vec<Item>,
    pub skipped: usize,
    pub validity: u32,
    pub next: Option<InboxId>,
    pub older: bool,
}
#[derive(Default)]
struct Access {
    validity: u32,
    next: Option<InboxId>,
    head: HashSet<String>,
    fetched: HashSet<String>,
}
#[derive(Default)]
pub(super) struct SyncState {
    access: HashMap<String, Access>,
    pending: Option<(String, InboxFlag, bool)>,
}
impl SyncState {
    pub fn forget(&mut self, address: &str) {
        self.access.remove(address);
    }
    pub fn accept(
        &mut self,
        p: &mut Profile,
        address: &str,
        page: Batch,
    ) -> Result<(usize, bool), String> {
        let a = p
            .accounts
            .iter()
            .find(|a| a.email == address)
            .ok_or("Account removed")?;
        if page.validity == 0
            || page
                .next
                .is_some_and(|id| id.uid_validity != page.validity || id.uid == 0)
            || page.items.iter().any(|m| {
                m.account != address
                    || m.remote.as_ref().is_none_or(|o| {
                        o.binding != binding(a)
                            || o.id.uid_validity != page.validity
                            || o.id.uid == 0
                    })
            })
        {
            return Err("Inbox identity changed. Reconnect.".into());
        }
        let keys: Vec<_> = page
            .items
            .iter()
            .filter_map(|m| m.remote.as_ref().map(Origin::key))
            .collect();
        let access = self.access.entry(address.to_string()).or_default();
        if access.validity != page.validity {
            *access = Access {
                validity: page.validity,
                ..Default::default()
            };
        }
        // A failed refresh must not leave the previous version write-enabled.
        for key in &keys {
            access.fetched.remove(key);
        }
        let change = p
            .insert_with_updates(page.items)
            .map_err(|e| e.to_string())?;
        // If a whole page arrived between checks, the prior history cursor
        // would jump over the gap. Resume at the new page instead.
        if page.older || !keys.iter().any(|k| access.head.contains(k)) {
            access.next = page.next;
        }
        if !page.older {
            access.head = keys.iter().cloned().collect();
        }
        let present: HashSet<_> = p.mail.iter().map(|m| m.key.as_str()).collect();
        access.fetched.retain(|key| present.contains(key.as_str()));
        access.fetched.extend(keys);
        Ok(change)
    }
    fn allowed(&self, a: &Account, m: &Item) -> bool {
        m.remote.as_ref().is_some_and(|o| {
            o.matches(a, m)
                && self
                    .access
                    .get(&a.email)
                    .is_some_and(|s| s.validity == o.id.uid_validity && s.fetched.contains(&m.key))
        })
    }
    pub fn complete(
        &mut self,
        p: &mut Profile,
        (seen, flagged, revision): (bool, bool, Option<u64>),
    ) -> bool {
        let Some((key, flag, enabled)) = self.pending.take() else {
            return false;
        };
        let Some(item) = p.mail.iter_mut().find(|m| m.key == key) else {
            return false;
        };
        let Some(o) = item.remote.as_mut() else {
            return false;
        };
        if (match flag {
            InboxFlag::Seen => seen,
            InboxFlag::Flagged => flagged,
        }) != enabled
        {
            return false;
        }
        if flag != InboxFlag::Seen && item.read == o.seen {
            item.read = seen;
        }
        if flag != InboxFlag::Flagged && item.starred == o.flagged {
            item.starred = flagged;
        }
        o.seen = seen;
        o.flagged = flagged;
        o.revision = revision;
        if let Some(access) = self.access.get_mut(&item.account)
            && access.validity == o.id.uid_validity
        {
            access.fetched.insert(key);
        }
        true
    }
    pub fn failed(&mut self) {
        self.pending = None;
    }
}
impl Desk {
    pub(super) fn older_control(&mut self, ui: &mut egui::Ui) {
        if self.demo {
            return;
        }
        let Some(id) = self.account.as_ref() else {
            return;
        };
        let Some(before) = self.sync_state.access.get(id).and_then(|s| s.next) else {
            return;
        };
        if !self.sessions.contains_key(id) {
            return;
        }
        if ui
            .add_enabled(
                self.job.is_none(),
                Button::quiet(
                    Icon::Refresh,
                    t(
                        self.p.appearance.sv,
                        "Load older inbox mail",
                        "Hämta äldre inkorgsbrev",
                    ),
                ),
            )
            .clicked()
        {
            self.load_older(ui.ctx(), before);
            ui.close();
        }
    }

    pub(super) fn server_controls(&mut self, ui: &mut egui::Ui, i: usize) {
        let Some(m) = self.p.mail.get(i) else {
            return;
        };
        let Some(o) = &m.remote else {
            return;
        };
        if self.demo || (m.read == o.seen && m.starred == o.flagged) {
            return;
        }
        let Some(a) = self.p.accounts.iter().find(|a| a.email == m.account) else {
            return;
        };
        let Some(session) = self.sessions.get(&m.account) else {
            return;
        };
        let sv = self.p.appearance.sv;
        let mut action = None;
        ui.push_id(&m.key, |ui| {
            ui.collapsing(t(sv, "Local changes", "Lokala ändringar"), |ui| {
                if !self.sync_state.allowed(a, m) {
                    ui.small(t(
                        sv,
                        "Fetch this message again before changing its server flags.",
                        "Hämta brevet igen innan du ändrar serverflaggor.",
                    ));
                    return;
                }
                ui.label(format!("{} · {}", a.email, a.imap_host));
                ui.small(t(
                    sv,
                    "Apply one change to the server. Other devices can see it.",
                    "Spara en ändring på servern. Andra enheter kan se den.",
                ));
                ui.add_enabled_ui(
                    self.job.is_none() && self.confirm == Confirm::None && !self.save_error,
                    |ui| {
                        ui.horizontal_wrapped(|ui| {
                            if m.read != o.seen
                                && ui
                                    .button(if m.read {
                                        t(sv, "Mark read on server", "Markera som läst på servern")
                                    } else {
                                        t(
                                            sv,
                                            "Mark unread on server",
                                            "Markera som oläst på servern",
                                        )
                                    })
                                    .clicked()
                            {
                                action = Some((InboxFlag::Seen, m.read));
                            }
                            if m.starred != o.flagged
                                && ui
                                    .button(if m.starred {
                                        t(sv, "Star on server", "Stjärnmärk på servern")
                                    } else {
                                        t(sv, "Unstar on server", "Ta bort stjärnan på servern")
                                    })
                                    .clicked()
                            {
                                action = Some((InboxFlag::Flagged, m.starred));
                            }
                        });
                    },
                );
            });
        });
        if let Some((flag, value)) = action {
            let session = session.clone();
            let a = a.clone();
            let saved = self.saved_access(&a);
            let origin = o.clone();
            let Some(access) = self.sync_state.access.get_mut(&a.email) else {
                return;
            };
            // An uncertain or successful STORE invalidates our revision.
            if !access.fetched.remove(&m.key) {
                return;
            }
            self.sync_state.pending = Some((m.key.clone(), flag, value));
            self.job = Some(Job::start(
                ui.ctx(),
                t(sv, "Updating inbox", "Uppdaterar inkorg"),
                move || {
                    let auth = jobs::credential(&a, &session, saved)?;
                    mailwiz_delivery::set_inbox_flag(
                        &a,
                        &auth,
                        origin.id,
                        flag,
                        value,
                        origin.revision,
                    )
                    .map(Change::Flag)
                },
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> (Profile, Account, SyncState) {
        let mut p = Profile::default();
        let a = Account::browser(false, "test@example.invalid");
        p.connected(a.clone(), "");
        (p, a, SyncState::default())
    }
    fn page(a: &Account, validity: u32, uid: u32, seen: bool, flagged: bool) -> Batch {
        let mut item = Item::new(Default::default(), &a.email);
        item.remote = Some(Origin {
            binding: binding(a),
            id: InboxId {
                uid_validity: validity,
                uid,
            },
            seen,
            flagged,
            revision: Some(10),
        });
        item.read = seen;
        item.starred = flagged;
        Batch {
            items: vec![item],
            skipped: 0,
            next: Some(InboxId {
                uid_validity: validity,
                uid,
            }),
            older: false,
            validity,
        }
    }
    #[test]
    fn fetched_authority_is_bound_to_login_host_and_epoch() {
        let (mut p, a, mut state) = fixture();
        state
            .accept(&mut p, &a.email, page(&a, 7, 32, false, false))
            .unwrap();
        assert!(state.allowed(&a, &p.mail[0]));
        let mut other = a.clone();
        other.imap_host = "other.invalid".into();
        assert!(!state.allowed(&other, &p.mail[0]));
        assert!(
            state
                .accept(&mut p, &a.email, page(&other, 7, 33, false, false))
                .is_err()
        );
        state
            .accept(&mut p, &a.email, page(&a, 8, 32, false, false))
            .unwrap();
        assert_eq!(p.mail.len(), 2);
        assert!(!state.allowed(&a, &p.mail[1]));
        state.forget(&a.email);
        assert!(!state.allowed(&a, &p.mail[0]));
    }
    #[test]
    fn changed_content_revokes_authority_without_overwriting_local_copy() {
        let (mut p, a, mut state) = fixture();
        state
            .accept(&mut p, &a.email, page(&a, 7, 32, false, false))
            .unwrap();
        let mut next = page(&a, 7, 32, true, false);
        let remote = next.items[0].remote.take();
        next.items[0] = Item::new(
            sandbox::Letter {
                body: "Unexpected replacement".into(),
                ..Default::default()
            },
            &a.email,
        );
        next.items[0].remote = remote;
        assert!(state.accept(&mut p, &a.email, next).is_err());
        assert!(p.mail[0].data.body.is_empty());
        assert!(!state.allowed(&a, &p.mail[0]));
    }

    #[test]
    fn first_binding_preserves_local_flags_and_new_rows_use_server_state() {
        let (mut p, a, mut state) = fixture();
        let mut old = Item::new(Default::default(), &a.email);
        old.read = true;
        old.tag = "Keep".into();
        p.insert(vec![old]).unwrap();
        state
            .accept(&mut p, &a.email, page(&a, 7, 32, false, true))
            .unwrap();
        assert_eq!(p.mail.len(), 1);
        assert!(p.mail[0].read && !p.mail[0].starred);
        assert_eq!(p.mail[0].tag, "Keep");
        state
            .accept(&mut p, &a.email, page(&a, 7, 33, false, true))
            .unwrap();
        assert!(!p.mail[0].read && p.mail[0].starred);
    }

    #[test]
    fn disjoint_head_after_burst_restarts_history_and_does_not_skip_the_gap() {
        let (mut p, a, mut state) = fixture();
        state
            .accept(&mut p, &a.email, page(&a, 7, 101, false, false))
            .unwrap();
        let mut history = page(&a, 7, 76, false, false);
        history.older = true;
        state.accept(&mut p, &a.email, history).unwrap();
        state
            .accept(&mut p, &a.email, page(&a, 7, 141, false, false))
            .unwrap();
        assert_eq!(state.access[&a.email].next.unwrap().uid, 141);
    }

    #[test]
    fn repeated_fetch_keeps_local_edits_and_reconciles_unedited_flags() {
        let (mut p, a, mut state) = fixture();
        p.insert(vec![Item::new(Default::default(), &a.email)])
            .unwrap();
        assert_eq!(
            state
                .accept(&mut p, &a.email, page(&a, 7, 32, false, false))
                .unwrap(),
            (0, true)
        );
        p.mail[0].read = true;
        state
            .accept(&mut p, &a.email, page(&a, 7, 32, false, true))
            .unwrap();
        assert!(p.mail[0].read && p.mail[0].starred);
        let mut older = page(&a, 7, 21, true, true);
        older.older = true;
        state.accept(&mut p, &a.email, older).unwrap();
        state
            .accept(&mut p, &a.email, page(&a, 7, 32, true, false))
            .unwrap();
        assert_eq!(state.access[&a.email].next.unwrap().uid, 21);
        assert_eq!(p.mail.len(), 2);
        assert!(!p.mail[1].starred);
        state.pending = Some((p.mail[1].key.clone(), InboxFlag::Flagged, true));
        state.failed();
        assert!(!state.complete(&mut p, (true, true, None)));
        assert!(!p.mail[1].remote.as_ref().unwrap().flagged);
    }
}
