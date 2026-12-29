//! Explicit reconnect only. No credential lookup at startup or while painting.
//! The mailbox carries random references. Credential bytes stay in the OS vault.
use super::*;
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

const REVIEW: &str = "Saved sign-in unavailable. Remove the saved sign-in and reconnect.";
const CHANGE: &str = "Saved sign-in could not be updated. Remove it and reconnect.";
const BINDING: usize = 32;

pub(super) struct Saved {
    key: String,
    public_id: String,
}

fn provider(a: &Account) -> Result<Option<bool>, String> {
    a.validate()?;
    let preset = accounts::saved_provider(a);
    if preset == accounts::CUSTOM {
        return Err(REVIEW.into());
    }
    Ok(a.oauth.then_some(preset == accounts::MICROSOFT))
}

impl Saved {
    // Bind even two password presets with the same email to different records.
    // The fingerprint is a consistency check. Credential Manager supplies protection.
    fn binding(&self, a: &Account) -> Result<[u8; BINDING], String> {
        provider(a)?;
        let identity = serde_json::to_vec(&("mailwiz-v1", &self.key, a, &self.public_id))
            .map_err(|_| REVIEW)?;
        Ok(Sha256::digest(identity).into())
    }

    fn encode(&self, a: &Account, session: &Session) -> Result<Zeroizing<Vec<u8>>, String> {
        let binding = self.binding(a)?;
        let bytes = session.export_for_vault(provider(a)?, &a.email, &self.public_id)?;
        let mut data = Zeroizing::new(Vec::with_capacity(BINDING + bytes.len()));
        data.extend_from_slice(&binding);
        data.extend_from_slice(&bytes);
        Ok(data)
    }

    fn payload<'a>(&self, a: &Account, data: &'a [u8]) -> Result<&'a [u8], String> {
        let (prefix, payload) = data.split_at_checked(BINDING).ok_or(REVIEW)?;
        if prefix != self.binding(a)? || payload.is_empty() {
            return Err(REVIEW.into());
        }
        Ok(payload)
    }

    fn replace(&self, a: &Account, session: &Session) -> Result<(), String> {
        vault::put(&self.key, &self.encode(a, session)?).map_err(|_| CHANGE.into())
    }

    fn resume(&self, a: &Account) -> Result<Session, String> {
        let ms = provider(a)?;
        let data = vault::get(&self.key).map_err(|_| REVIEW)?;
        let payload = self.payload(a, &data)?;
        // A provider can rotate a refresh token even if the response is lost.
        // Consume it first. A failed operation requires a fresh interactive login.
        if a.oauth {
            vault::remove(&self.key)?;
        }
        let session = Session::resume_from_vault(ms, &a.email, &self.public_id, payload)
            .map_err(|_| REVIEW)?;
        if a.oauth {
            self.replace(a, &session)?;
        }
        Ok(session)
    }

    // Runs only on the worker. A vault failure must precede any SMTP attempt.
    pub(super) fn credential(&self, a: &Account, session: &Session) -> Result<Secret, String> {
        let ms = provider(a)?;
        let mut rotating = false;
        let auth = session.credential_before_renew(ms, &a.email, || {
            let data = vault::get(&self.key).map_err(|_| REVIEW)?;
            self.payload(a, &data)?;
            vault::remove(&self.key)?;
            rotating = true;
            Ok(())
        })?;
        if rotating {
            self.replace(a, session)?;
        }
        Ok(auth)
    }
}

impl Desk {
    fn vault_profile(&self) -> bool {
        vault::AVAILABLE
            && !self.demo
            && !self.original_profile_failed
            && self.path.is_some()
            && self._lock.is_some()
    }

    pub(super) fn has_saved_access(&self, a: &Account) -> bool {
        self.vault_profile() && self.p.vault_keys.contains_key(&a.email)
    }

    pub(super) fn can_remember(&self, a: &Account) -> bool {
        self.vault_profile()
            && self.job.is_none()
            && !self.save_error
            && !self.has_saved_access(a)
            && provider(a).is_ok()
            && self.sessions.get(&a.email).is_some_and(Session::resumable)
    }

    pub(super) fn saved_access(&self, a: &Account) -> Option<Saved> {
        if !self.has_saved_access(a) {
            return None;
        }
        Some(Saved {
            key: self.p.vault_keys.get(&a.email)?.clone(),
            public_id: self.p.client_ids.get(&a.email).cloned().unwrap_or_default(),
        })
    }

    pub(super) fn remember_access(&mut self, i: usize) {
        if self.confirm != Confirm::Remember(i) {
            return;
        }
        self.confirm = Confirm::None;
        let Some(a) = self.p.accounts.get(i).cloned() else {
            return;
        };
        if !self.can_remember(&a) {
            return;
        }
        let result = self.store_saved(&a);
        self.notice = result.err().unwrap_or_else(|| {
            t(
                self.p.appearance.sv,
                "Saved for this Windows user. Sign out to remove.",
                "Sparad för denna Windows-användare. Logga ut för att ta bort.",
            )
            .into()
        });
    }

    fn store_saved(&mut self, a: &Account) -> Result<(), String> {
        let saved = Saved {
            key: vault::new_key()?,
            public_id: self.p.client_ids.get(&a.email).cloned().unwrap_or_default(),
        };
        let session = self.sessions.get(&a.email).ok_or(REVIEW)?;
        let data = saved.encode(a, session)?;
        // Save the reference first. A failed profile write must never orphan a secret.
        self.p.vault_keys.insert(a.email.clone(), saved.key.clone());
        self.dirty();
        self.flush();
        if self.save_error || vault::put(&saved.key, &data).is_err() {
            self.p.vault_keys.remove(&a.email);
            self.dirty();
            self.flush();
            return Err(t(
                self.p.appearance.sv,
                "Could not save sign-in. This session still works.",
                "Det gick inte att spara inloggningen. Sessionen fungerar fortfarande.",
            )
            .into());
        }
        Ok(())
    }

    pub(super) fn remove_access(&mut self, i: usize) -> bool {
        let Some(a) = self.p.accounts.get(i) else {
            return false;
        };
        let Some(key) = self.p.vault_keys.get(&a.email) else {
            return true;
        };
        if !self.vault_profile() || self.job.is_some() || vault::remove(key).is_err() {
            self.notice = t(
                self.p.appearance.sv,
                "Could not remove saved sign-in. Check Windows Credential Manager.",
                "Kunde inte ta bort sparad inloggning. Kontrollera Autentiseringshanteraren.",
            )
            .into();
            return false;
        }
        self.p.vault_keys.remove(&a.email);
        self.dirty();
        self.flush();
        self.notice = t(
            self.p.appearance.sv,
            "Saved sign-in removed.",
            "Sparad inloggning borttagen.",
        )
        .into();
        true
    }

    pub(super) fn resume_access(&mut self, ctx: &egui::Context, i: usize) {
        if self.job.is_some() || self.save_error || self.pending_send.is_some() {
            return;
        }
        let Some(a) = self.p.accounts.get(i).cloned() else {
            return;
        };
        let Some(saved) = self.saved_access(&a) else {
            return;
        };
        if self.sessions.contains_key(&a.email) {
            return;
        }
        self.confirm = Confirm::None;
        self.notice.clear();
        let name = t(
            self.p.appearance.sv,
            "Connecting saved account…",
            "Ansluter sparat konto…",
        );
        let mut job = Job::sign_in(ctx, name, move || {
            let session = saved.resume(&a)?;
            jobs::connect(a, session, saved.public_id)
        });
        job.restoring = true;
        self.job = Some(job);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const ADDRESS: &str = "person@example.invalid";
    const FIXTURE: &str = "synthetic-only-placeholder";

    fn account() -> Account {
        Account {
            oauth: false,
            ..Account::browser(false, ADDRESS)
        }
    }
    fn session() -> Session {
        Session::password(Secret::new(FIXTURE.to_owned()))
    }

    #[test]
    fn exact_preset_and_target_binding_survives_no_substitution() {
        let a = account();
        let mut saved = Saved {
            key: "a".repeat(32),
            public_id: String::new(),
        };
        let data = saved.encode(&a, &session()).unwrap();
        assert!(saved.payload(&a, &data).is_ok());
        for len in 0..=BINDING {
            assert!(saved.payload(&a, &data[..len]).is_err());
        }
        let mut impostor = a.clone();
        impostor.imap_host = "imap.example.invalid".into();
        assert!(saved.payload(&impostor, &data).is_err());
        let mut other = a.clone();
        other.email = "other@example.invalid".into();
        assert!(saved.payload(&other, &data).is_err());
        let yahoo = Account {
            imap_host: "imap.mail.yahoo.com".into(),
            smtp_host: "smtp.mail.yahoo.com".into(),
            smtp_port: 465,
            ..a.clone()
        };
        assert!(provider(&yahoo).is_ok() && saved.payload(&yahoo, &data).is_err());
        assert!(
            saved
                .payload(&Account::browser(false, ADDRESS), &data)
                .is_err()
        );
        saved.public_id = "other".into();
        assert!(saved.payload(&a, &data).is_err());
        saved.public_id.clear();
        saved.key = "b".repeat(32);
        assert!(saved.payload(&a, &data).is_err());
    }

    #[test]
    fn demo_or_failed_profile_never_offers_to_store_or_load() {
        let ctx = egui::Context::default();
        let mut desk = Desk::new(&ctx, true, View::Accounts);
        let a = account();
        desk.p.accounts = vec![a.clone()];
        desk.sessions.insert(a.email.clone(), session());
        assert!(!desk.can_remember(&a));
        desk.confirm = Confirm::Remember(0);
        desk.remember_access(0);
        assert!(desk.p.vault_keys.is_empty());
        desk.p.vault_keys.insert(a.email.clone(), "invalid".into());
        desk.sessions.clear();
        assert!(!desk.has_saved_access(&a));
        desk.resume_access(&ctx, 0);
        assert!(desk.job.is_none());
        desk.demo = false;
        desk.original_profile_failed = true;
        desk.resume_access(&ctx, 0);
        assert!(desk.job.is_none() && !desk.remove_access(0));
    }

    #[cfg(windows)]
    #[test]
    fn windows_consent_restart_reconnect_and_delete_use_only_disposable_entries() {
        struct Cleanup {
            dir: PathBuf,
            keys: Vec<String>,
        }
        impl Drop for Cleanup {
            fn drop(&mut self) {
                for key in &self.keys {
                    let _ = vault::remove(key);
                }
                let _ = std::fs::remove_dir_all(&self.dir);
            }
        }
        let dir =
            std::env::temp_dir().join(format!("mailwiz-remember-{}", vault::new_key().unwrap()));
        std::fs::create_dir(&dir).unwrap();
        let mut guard = Cleanup { dir, keys: vec![] };
        let path = guard.dir.join("mailbox.v1");
        let ctx = egui::Context::default();
        let mut desk = Desk::new(&ctx, true, View::Accounts);
        desk.demo = false;
        desk.path = Some(path.clone());
        desk._lock = Some(store::lock(&path).unwrap());
        desk.p = Profile::default();
        let a = account();
        desk.p.connected(a.clone(), "");
        for action in 0..3 {
            desk.sessions.insert(a.email.clone(), session());
            assert!(desk.can_remember(&a));
            desk.confirm = Confirm::None;
            desk.remember_access(0);
            assert!(desk.p.vault_keys.is_empty());
            desk.confirm = Confirm::Remember(0);
            desk.remember_access(0);
            let key = desk.p.vault_keys[ADDRESS].clone();
            guard.keys.push(key.clone());
            assert!(!desk.can_remember(&a));
            assert!(!serde_json::to_string(&desk.p).unwrap().contains(FIXTURE));
            desk.sessions.clear();
            desk.p = Profile::load(&path).unwrap();
            assert!(desk.sessions.is_empty() && desk.job.is_none() && desk.has_saved_access(&a));
            let saved = desk.saved_access(&a).unwrap();
            let restored = saved.resume(&a).unwrap();
            assert!(restored.credential(None, ADDRESS).unwrap().as_str() == FIXTURE);
            assert!(restored.credential(None, "other@example.invalid").is_err());
            desk.sessions.insert(a.email.clone(), restored);
            match action {
                0 => {
                    assert!(desk.remove_access(0));
                    assert!(desk.sessions.contains_key(ADDRESS));
                }
                1 => {
                    desk.sign_out(0);
                    assert!(desk.sessions.is_empty() && desk.p.accounts.len() == 1);
                }
                _ => {
                    desk.forget(0);
                    assert!(desk.sessions.is_empty() && desk.p.accounts.is_empty());
                }
            }
            desk.flush();
            assert!(vault::get(&key).is_err());
            assert!(Profile::load(&path).unwrap().vault_keys.is_empty());
        }
    }
}
