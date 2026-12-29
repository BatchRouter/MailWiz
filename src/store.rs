//! User-scoped local snapshot. Excludes login credentials. Outgoing file copies remain inert data.
use crate::{appearance::Appearance, sandbox::Letter};
use anyhow::{Context, Result, ensure};
use mailwiz_agenda::Agenda;
use mailwiz_delivery::Account;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use zeroize::Zeroizing;
const MAX_FILE: usize = 80 * 1024 * 1024;
#[derive(Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Draft {
    pub formatted: bool,
    pub from: String,
    pub to: String,
    pub cc: String,
    pub bcc: String,
    pub subject: String,
    pub body: String,
    pub files: Vec<mailwiz_delivery::OutgoingFile>,
}
impl Draft {
    pub fn empty(&self) -> bool {
        self.to.is_empty()
            && self.cc.is_empty()
            && self.bcc.is_empty()
            && self.subject.is_empty()
            && self.body.is_empty()
            && self.files.is_empty()
    }
}
#[derive(Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Item {
    pub data: Letter,
    pub follow_up: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remote: Option<crate::remote::Origin>,
    pub account: String,
    pub key: String,
    pub read: bool,
    pub starred: bool,
    pub archived: bool,
    pub trash: bool,
    pub sent: bool,
    pub cc: String,
    pub bcc: String,
    pub snooze: i64,
    pub tag: String,
    #[serde(skip)]
    pub index: String,
    #[serde(skip)]
    pub timestamp: Option<i64>,
    #[serde(skip)]
    storage_bytes: usize,
}
impl Item {
    /// Never reconstruct a mailbox from an untrusted display label. Legacy
    /// snapshots without a parsed sender require explicit recipient entry.
    pub fn reply_address(&self) -> &str {
        let address = if self.sent {
            Some(self.data.to.as_str())
        } else {
            self.data
                .reply_to
                .as_deref()
                .or(self.data.from_addr.as_deref())
        };
        address
            .filter(|s| !s.contains([',', ';']) && mailwiz_delivery::validate_mailbox(s).is_ok())
            .unwrap_or_default()
    }
    // Only the new, separately validated headers differ from the 0.1.2
    // projection. Compare the entire old projection before upgrading a copy.
    fn legacy_key(&mut self) -> String {
        let d = &mut self.data;
        let metadata = (
            d.from_addr.take(),
            d.reply_to.take(),
            std::mem::take(&mut d.cc),
        );
        let payload = Zeroizing::new(d.identity_bytes(&self.account));
        (d.from_addr, d.reply_to, d.cc) = metadata;
        format!("{:x}", Sha256::digest(&*payload))
    }
    pub fn new(data: Letter, account: &str) -> Self {
        let payload =
            Zeroizing::new(serde_json::to_vec(&(account, &data)).expect("serializable letter"));
        let key = format!("{:x}", Sha256::digest(&*payload));
        let mut item = Self {
            data,
            account: account.to_string(),
            key,
            storage_bytes: payload.len(),
            ..Default::default()
        };
        item.prepare();
        item
    }
    fn prepare(&mut self) {
        let d = &self.data;
        self.timestamp = chrono::DateTime::parse_from_rfc3339(&d.date)
            .ok()
            .map(|d| d.timestamp_millis());
        if self.storage_bytes == 0 {
            self.storage_bytes = Zeroizing::new(
                serde_json::to_vec(&(&self.account, d)).expect("serializable letter"),
            )
            .len();
        }
        self.index = format!(
            "{}\n{}\n{}\n{}\n{}\n{}",
            d.subject,
            d.from,
            d.to,
            d.body,
            self.account,
            d.attachments
                .iter()
                .map(|a| a.name.as_str())
                .collect::<Vec<_>>()
                .join("\n")
        )
        .to_lowercase();
    }
    // Account for escaped message bytes, MIME metadata, sent recipients and
    // bounded tags/flags. Reserve separate space for the draft and calendar.
    pub fn storage_cost(&self) -> usize {
        self.storage_bytes + 768 + 2 * (self.cc.len() + self.bcc.len())
    }
    #[cfg(test)]
    pub fn matches(&self, terms: &str) -> bool {
        crate::organize::Query::new(terms).matches(self)
    }
}
#[derive(Serialize, Deserialize)]
#[serde(default)]
pub struct Profile {
    pub organize: crate::organize::Organization,
    pub book: crate::people::Book,
    pub undo_seconds: u8,
    pub appearance: Appearance,
    pub agenda: Agenda,
    pub accounts: Vec<Account>,
    // Public, user-supplied desktop identifiers only. No bearer tokens or application secrets.
    pub client_ids: std::collections::BTreeMap<String, String>,
    // Random Credential Manager references only. Never serialize a credential.
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub vault_keys: std::collections::BTreeMap<String, String>,
    pub mail: Vec<Item>,
    pub draft: Draft,
    pub submission: crate::submission::Submission,
    pub signature: String,
    pub signature_by_sender: std::collections::BTreeMap<String, String>,
    pub saved: Vec<String>,
}
impl Default for Profile {
    fn default() -> Self {
        Self {
            organize: Default::default(),
            book: Default::default(),
            undo_seconds: 10,
            appearance: Appearance::default(),
            agenda: Agenda::default(),
            accounts: Vec::new(),
            client_ids: Default::default(),
            vault_keys: Default::default(),
            mail: Vec::new(),
            draft: Draft::default(),
            submission: Default::default(),
            signature: String::new(),
            signature_by_sender: Default::default(),
            saved: Vec::new(),
        }
    }
}
pub fn lock(path: &Path) -> Result<std::fs::File> {
    std::fs::create_dir_all(path.parent().context("Missing profile folder")?)?;
    let f = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path.with_extension("lock"))?;
    f.try_lock()?;
    Ok(f)
}
fn matches_client(account: &Account, id: &str) -> bool {
    account.oauth
        && [false, true].into_iter().any(|ms| {
            *account == Account::browser(ms, &account.email) && mailwiz_signin::valid_id(ms, id)
        })
}
impl Profile {
    // Only the worker result from a successful mailbox connection reaches here.
    pub fn connected(&mut self, account: Account, id: &str) {
        self.accounts.retain(|old| old.email != account.email);
        self.client_ids.remove(&account.email);
        if matches_client(&account, id.trim()) {
            self.client_ids
                .insert(account.email.clone(), id.trim().into());
        }
        self.accounts.insert(0, account);
    }
    pub fn insert(&mut self, batch: Vec<Item>) -> Result<usize> {
        self.insert_with_updates(batch).map(|(new, _)| new)
    }
    /// Return new rows and whether a previous preview's metadata was upgraded.
    pub fn insert_with_updates(&mut self, batch: Vec<Item>) -> Result<(usize, bool)> {
        let mut seen: std::collections::HashSet<String> =
            self.mail.iter().map(|m| m.key.clone()).collect();
        let mut legacy: std::collections::HashMap<_, _> = self
            .mail
            .iter()
            .enumerate()
            .filter(|(_, r)| !r.sent && r.remote.is_none() && r.data.from_addr.is_none())
            .map(|(i, r)| (r.key.as_str(), i))
            .collect();
        let mut local: std::collections::HashMap<_, _> = self
            .mail
            .iter()
            .enumerate()
            .filter(|(_, r)| !r.sent && r.remote.is_none())
            .map(|(i, r)| (r.key.as_str(), i))
            .collect();
        let server: std::collections::HashMap<_, _> = self
            .mail
            .iter()
            .enumerate()
            .filter(|(_, r)| r.remote.is_some())
            .map(|(i, r)| (r.key.as_str(), i))
            .collect();
        let mut upgrades = std::collections::HashMap::new();
        let mut additions = Vec::new();
        for mut r in batch {
            let old = r.key.clone();
            if let Some(origin) = &r.remote {
                r.key = origin.key();
                if let Some(&i) = server.get(r.key.as_str()) {
                    let existing = &self.mail[i];
                    let previous =
                        Zeroizing::new(serde_json::to_vec(&(&existing.account, &existing.data))?);
                    ensure!(
                        format!("{:x}", Sha256::digest(&*previous)) == old,
                        "Inbox content changed for a known message. Local copy preserved."
                    );
                    if existing.remote != r.remote {
                        upgrades.insert(i, r);
                    }
                    continue;
                }
            }
            if !seen.insert(r.key.clone()) {
                continue;
            }
            if r.remote.is_some()
                && let Some(i) = local.remove(old.as_str())
            {
                legacy.remove(old.as_str());
                upgrades.insert(i, r);
                continue;
            }
            // v0.1.5 did not retain previews or presentation metadata.
            // Upgrade that projection once. Subsequent imports with genuinely
            // different preview text are distinct, even with equal file sizes.
            if !local.is_empty()
                && !r.sent
                && (!r.data.previews.is_empty()
                    || !r.data.blocks.is_empty()
                    || !r.data.links.is_empty()
                    || !r.data.references.is_empty()
                    || !r.data.in_reply_to.is_empty())
            {
                let prior = Zeroizing::new(r.data.identity_bytes(&r.account));
                let prior_key = format!("{:x}", Sha256::digest(&*prior));
                if let Some(i) = local.remove(prior_key.as_str()) {
                    legacy.remove(prior_key.as_str());
                    upgrades.insert(i, r);
                    continue;
                }
            }
            if !legacy.is_empty()
                && !r.sent
                && r.data.from_addr.is_some()
                && let Some(i) = legacy.remove(r.legacy_key().as_str())
            {
                local.remove(self.mail[i].key.as_str());
                upgrades.insert(i, r);
            } else {
                additions.push(r);
            }
        }
        let count = additions.len();
        let final_rows = || {
            additions.iter().chain(
                self.mail
                    .iter()
                    .enumerate()
                    .map(|(i, r)| upgrades.get(&i).unwrap_or(r)),
            )
        };
        ensure!(
            count + self.mail.len() <= 2500
                && final_rows()
                    .map(|m| m.index.len() + m.data.calendar.len())
                    .sum::<usize>()
                    <= 32 * 1024 * 1024
                && final_rows().map(Item::storage_cost).sum::<usize>() <= 56 * 1024 * 1024,
            "Local mailbox full. Remove unwanted messages to free space."
        );
        let upgraded = !upgrades.is_empty();
        for (i, new) in upgrades {
            let item = &mut self.mail[i];
            if let (Some(prior), Some(current)) = (&item.remote, &new.remote) {
                if item.read == prior.seen {
                    item.read = current.seen;
                }
                if item.starred == prior.flagged {
                    item.starred = current.flagged;
                }
                item.remote = new.remote;
                continue;
            }
            item.remote = new.remote;
            item.data = new.data;
            item.key = new.key;
            item.storage_bytes = new.storage_bytes;
            item.index = new.index;
        }
        self.organize.apply(&mut additions);
        additions.append(&mut self.mail);
        self.mail = additions;
        Ok((count, upgraded))
    }
    pub fn path() -> Option<PathBuf> {
        if !cfg!(any(windows, target_os = "linux", target_os = "macos")) {
            return None;
        }
        std::env::var_os("MAILWIZ_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| {
                wiz_base::folders::base(wiz_base::folders::Base::Local).map(|p| p.join("MailWiz"))
            })
            .map(|p| p.join("mailbox.v1"))
    }
    pub fn load(path: &Path) -> Result<Self> {
        if !path.try_exists()? {
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            anyhow::bail!("Missing encrypted mailbox");
            #[cfg(not(any(target_os = "linux", target_os = "macos")))]
            return Ok(Self::default());
        }
        use std::io::Read;
        let f = std::fs::File::open(path)?;
        ensure!(f.metadata()?.is_file(), "Expected a mailbox file");
        let mut bytes = Vec::new();
        f.take((MAX_FILE + 1) as u64).read_to_end(&mut bytes)?;
        ensure!(bytes.len() <= MAX_FILE, "Oversized profile");
        let mut p: Self = serde_json::from_slice(&protect(&mut bytes, false)?)?;
        let mut addresses = std::collections::HashMap::new();
        ensure!(
            p.accounts
                .iter()
                .all(|a| addresses.insert(&a.email, a).is_none()),
            "Duplicate saved mailbox"
        );
        p.client_ids
            .retain(|email, id| addresses.get(email).is_some_and(|a| matches_client(a, id)));
        let mut keys = std::collections::HashSet::new();
        ensure!(
            p.vault_keys
                .iter()
                .all(|(email, key)| addresses.contains_key(email)
                    && key.len() == 32
                    && key
                        .bytes()
                        .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
                    && keys.insert(key)),
            "Invalid saved sign-in references"
        );
        ensure!(p.mail.len() <= 2500, "Mailbox count exceeds limit");
        mailwiz_delivery::validate_files(&p.draft.files).map_err(anyhow::Error::msg)?;
        if !matches!(p.undo_seconds, 0 | 5 | 10 | 20 | 30) {
            p.undo_seconds = 10;
        }
        p.book.validate()?;
        p.organize.validate()?;
        p.appearance.normalize();
        p.mail.iter_mut().for_each(Item::prepare);
        Ok(p)
    }
    pub fn save(&self, path: &Path) -> Result<()> {
        let mut data = Zeroizing::new(serde_json::to_vec(self)?);
        let encoded = protect(&mut data, true)?;
        ensure!(encoded.len() <= MAX_FILE, "Local data limit reached");
        std::fs::create_dir_all(path.parent().context("Profile directory missing")?)?;
        wiz_base::save::replace(path, &encoded)?;
        Ok(())
    }
}
#[cfg(windows)]
fn protect(data: &mut [u8], encrypt: bool) -> Result<Zeroizing<Vec<u8>>> {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::{
        Foundation::LocalFree,
        Security::Cryptography::{
            CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
        },
    };
    use zeroize::Zeroize;
    let input = CRYPT_INTEGER_BLOB {
        cbData: data.len().try_into()?,
        pbData: data.as_mut_ptr(),
    };
    let mut out = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: null_mut(),
    };
    // SAFETY: data lives through this synchronous call. The API allocates an
    // output buffer owned by us on success. It must be freed using LocalFree.
    unsafe {
        let ok = if encrypt {
            CryptProtectData(
                &input,
                null(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        } else {
            CryptUnprotectData(
                &input,
                null_mut(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        };
        ensure!(
            ok != 0 && !out.pbData.is_null(),
            "Windows couldn't unlock or protect this profile"
        );
        let slice = std::slice::from_raw_parts_mut(out.pbData, out.cbData as usize);
        let bytes = Zeroizing::new(slice.to_vec());
        slice.zeroize();
        LocalFree(out.pbData.cast());
        Ok(bytes)
    }
}
#[cfg(any(target_os = "linux", target_os = "macos"))]
use crate::portable_store::protect;
#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
fn protect(_data: &mut [u8], _encrypt: bool) -> Result<Zeroizing<Vec<u8>>> {
    anyhow::bail!("Session only on this platform")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sandbox::Attachment;

    #[test]
    fn reply_targets_use_parsed_bare_addresses_only() {
        let mut item = Item::new(
            Letter {
                from: "Fake <fake@example.invalid>".into(),
                ..Default::default()
            },
            "",
        );
        assert!(item.reply_address().is_empty());
        item.data.from_addr = Some("sender@example.invalid".into());
        assert_eq!(item.reply_address(), "sender@example.invalid");
        item.data.reply_to = Some("support@example.invalid".into());
        assert_eq!(item.reply_address(), "support@example.invalid");
        for bad in [
            "",
            "a@example.invalid,b@example.invalid",
            "wrong",
            "a@example.invalid\r\nCc: other@example.invalid",
        ] {
            item.data.reply_to = Some(bad.into());
            assert!(item.reply_address().is_empty());
        }
        item.sent = true;
        item.data.to = "customer@example.invalid".into();
        assert_eq!(item.reply_address(), "customer@example.invalid");
    }

    #[test]
    fn reimport_upgrades_missing_previews_but_keeps_distinct_equal_length_text() {
        let mut p = Profile::default();
        let mut letter = Letter::default();
        letter.attachments.push(Attachment {
            name: "notes.txt".into(),
            size: 3,
            mime: "text/plain".into(),
        });
        let mut old = Item::new(letter.clone(), "");
        old.starred = true;
        p.insert(vec![old]).unwrap();
        letter.previews.push(crate::sandbox::Preview {
            part: 0,
            text: "one".into(),
        });
        assert_eq!(
            p.insert_with_updates(vec![Item::new(letter.clone(), "")])
                .unwrap(),
            (0, true)
        );
        assert!(p.mail[0].starred);
        letter.previews[0].text = "two".into();
        assert_eq!(p.insert(vec![Item::new(letter.clone(), "")]).unwrap(), 1);
        assert_eq!(p.insert(vec![Item::new(letter, "")]).unwrap(), 0);
        assert_eq!(p.mail[1].data.previews[0].text, "one");
    }
    #[test]
    fn upgrading_decoded_headers_preserves_flags_and_does_not_duplicate_mail() {
        let mut p = Profile::default();
        let mut old = letter(5);
        old.archived = true;
        old.tag = "Keep".into();
        let mut data = old.data.clone();
        data.from_addr = Some("shipping@example.invalid".into());
        data.reply_to = Some("team@example.invalid".into());
        data.cc = "copy@example.invalid".into();
        let current = Item::new(data, &old.account);
        p.insert(vec![old]).unwrap();
        assert_eq!(
            p.insert_with_updates(vec![current.clone()]).unwrap(),
            (0, true)
        );
        assert_eq!(p.insert_with_updates(vec![current]).unwrap(), (0, false));
        assert_eq!(p.mail.len(), 1);
        assert!(p.mail[0].archived && p.mail[0].tag == "Keep");
        assert_eq!(p.mail[0].reply_address(), "team@example.invalid");
    }

    const CAPACITY: usize = 2_500;
    const WORK: &str = "work@example.invalid";

    // Message numbers determine the expected matches independently of the index and query parser.
    fn letter(n: usize) -> Item {
        let work = n.is_multiple_of(2);
        let account = if work { WORK } else { "home@example.invalid" };
        let mut data = Letter {
            id: format!("message-{n}@example.invalid"),
            date: format!("2026-03-{:02}T08:30:00+01:00", n % 28 + 1),
            from: if n.is_multiple_of(3) {
                "Åsa Berg <asa@example.invalid>"
            } else {
                "Logistics <shipping@example.invalid>"
            }
            .into(),
            to: if work {
                "Team <team@example.invalid>"
            } else {
                account
            }
            .into(),
            subject: format!(
                "{} · #{n:04}",
                if work {
                    "Quarterly report"
                } else {
                    "Weekend trip"
                }
            ),
            body: format!(
                "Hi,\n\nPlease check the schedule for project MW-{n:04}.\n\n{}\n\nThanks,\nThe team",
                if n.is_multiple_of(4) {
                    "Meet at Öresund."
                } else {
                    "Call from the office."
                }
            ),
            ..Default::default()
        };
        if n.is_multiple_of(5) {
            data.attachments.push(Attachment {
                name: format!("Budget-{n:04}.pdf"),
                mime: "application/pdf".into(),
                size: 12_345,
            });
        }
        if n.is_multiple_of(7) {
            data.calendar = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nEND:VCALENDAR\r\n".into();
        }
        let mut item = Item::new(data, account);
        item.read = n.is_multiple_of(3);
        item.starred = n.is_multiple_of(11);
        if n.is_multiple_of(13) {
            item.tag = "Påminnelse".into();
        }
        item
    }

    fn mailbox() -> Profile {
        let mut profile = Profile::default();
        let count = profile.insert((0..CAPACITY).map(letter).collect()).unwrap();
        assert_eq!(count, CAPACITY);
        profile
    }

    type SearchCase = (&'static str, fn(usize) -> bool);
    const QUERIES: &[SearchCase] = &[
        ("", |_| true),
        ("from:å", |n| n.is_multiple_of(3)),
        ("from:åsa", |n| n.is_multiple_of(3)),
        ("from:åsa is:read", |n| n.is_multiple_of(3)),
        ("from:åsa is:unread", |_| false),
        ("is:starred -is:read", |n| {
            n.is_multiple_of(11) && !n.is_multiple_of(3)
        }),
        ("to:team subject:quarter", |n| n.is_multiple_of(2)),
        ("after:2026-03-07 before:2026-03-16", |n| {
            (8..16).contains(&(n % 28 + 1))
        }),
        ("before:2026-03-01", |_| false),
        ("tag:påminnelse", |n| n.is_multiple_of(13)),
        ("öresund", |n| n.is_multiple_of(4)),
        ("öresund -has:attachment", |n| {
            n.is_multiple_of(4) && !n.is_multiple_of(5)
        }),
        ("has:invite has:attachment", |n| n.is_multiple_of(35)),
        ("budget-0020.pdf", |n| n == 20),
        ("work@example.invalid", |n| n.is_multiple_of(2)),
        ("mw-24", |n| n >= 2400),
        ("mw-249", |n| n >= 2490),
        ("mw-2499", |n| n == 2499),
        ("mw-249", |n| n >= 2490),
        ("no-hit@example.invalid", |_| false),
    ];

    fn search(profile: &Profile, query: &str) -> Vec<usize> {
        let query = crate::organize::Query::new(query);
        profile
            .mail
            .iter()
            .enumerate()
            .filter_map(|(i, m)| query.matches(m).then_some(i))
            .collect()
    }

    #[test]
    fn search_full_mailbox_against_reference() {
        let profile = mailbox();
        for &(query, expected) in QUERIES {
            let reference = (0..CAPACITY).filter(|&n| expected(n)).collect::<Vec<_>>();
            assert_eq!(search(&profile, query), reference, "search {query:?}");
        }
    }

    #[test]
    fn insertion_at_capacity_is_atomic_after_deduplication() {
        let mut profile = mailbox();
        let mut existing = profile.mail.pop().unwrap();
        let before = serde_json::to_vec(&profile.mail).unwrap();
        assert!(
            profile
                .insert(vec![existing.clone(), letter(CAPACITY)])
                .is_err()
        );
        assert_eq!(serde_json::to_vec(&profile.mail).unwrap(), before);
        assert!(profile.mail.iter().all(|m| m.matches("schedule")));
        assert_eq!(
            profile
                .insert(vec![existing.clone(), existing.clone()])
                .unwrap(),
            1
        );
        assert_eq!(profile.mail.len(), CAPACITY);
        existing.starred = !existing.starred;
        assert_eq!(profile.insert(vec![existing.clone()]).unwrap(), 0);
        assert_ne!(profile.mail[0].starred, existing.starred);
        assert!(profile.insert(vec![existing, letter(CAPACITY)]).is_err());
        assert_eq!(profile.mail.len(), CAPACITY);
        assert!(profile.mail[0].matches("mw-2499"));
    }

    #[test]
    fn oversized_escaped_payload_is_rejected_without_replacing_mail() {
        let mut p = Profile::default();
        p.insert(vec![letter(0)]).unwrap();
        let mut m = letter(1);
        m.storage_bytes = 56 * 1024 * 1024;
        assert!(p.insert(vec![m]).is_err());
        assert_eq!(p.mail.len(), 1);
    }
    #[test]
    fn decoded_byte_budget_rejects_the_whole_batch() {
        let mut profile = Profile::default();
        let keep = letter(1);
        let next = letter(2);
        let mut large = letter(7);
        // Model a nearly full search cache without decoding a 32 MiB fixture.
        let remaining = 32 * 1024 * 1024 - keep.index.len() - large.data.calendar.len();
        large.index = "x".repeat(remaining);
        profile.insert(vec![keep.clone()]).unwrap();
        assert!(profile.insert(vec![next.clone(), large.clone()]).is_err());
        assert_eq!(profile.mail.len(), 1);
        assert_eq!(profile.mail[0].key, keep.key);
        assert_eq!(profile.mail[0].index, keep.index);
        assert_eq!(profile.insert(vec![large]).unwrap(), 1);
        assert!(profile.insert(vec![next]).is_err());
        assert_eq!(profile.mail.len(), 2);
    }

    #[test]
    #[ignore = "Optional timing sample. Run with --release --ignored --nocapture"]
    fn search_benchmark() {
        use std::{hint::black_box, time::Instant};
        let profile = mailbox();
        let references = QUERIES
            .iter()
            .map(|&(_, expected)| (0..CAPACITY).filter(|&n| expected(n)).collect::<Vec<_>>())
            .collect::<Vec<_>>();
        let mut timings = Vec::with_capacity(100);
        for i in 0..100 {
            let case = i % QUERIES.len();
            let query = QUERIES[case].0;
            let start = Instant::now();
            let hits = search(black_box(&profile), black_box(query));
            timings.push(start.elapsed());
            assert_eq!(hits, references[case], "search {query:?}");
        }
        timings.sort_unstable();
        eprintln!(
            "{} messages, {} search scans, median {:?}, p95 {:?}, worst {:?}",
            CAPACITY,
            timings.len(),
            (timings[49] + timings[50]) / 2,
            timings[94],
            timings[99]
        );
    }

    #[test]
    #[ignore = "One million generated records in bounded windows. Run separately."]
    fn million_message_search() {
        // Stream distinct synthetic rows so the benchmark uses the actual query
        // engine without pretending to keep a million messages in one snapshot.
        let query = crate::organize::Query::new("is:unread schedule -has:attachment");
        let (mut hits, mut elapsed) = (0, std::time::Duration::ZERO);
        let start = std::time::Instant::now();
        for start_at in (0..1_000_000).step_by(CAPACITY) {
            let rows = (start_at..start_at + CAPACITY)
                .map(letter)
                .collect::<Vec<_>>();
            let scan = std::time::Instant::now();
            hits += rows.iter().filter(|m| query.matches(m)).count();
            elapsed += scan.elapsed();
        }
        assert_eq!(
            hits,
            (0..1_000_000).filter(|n| n % 3 != 0 && n % 5 != 0).count()
        );
        eprintln!(
            "one million generated rows, {hits} matches, search {elapsed:?}, including generation and indexing {:?}",
            start.elapsed()
        );
    }

    #[cfg(windows)]
    #[test]
    fn profile_roundtrip_lock_reindex_and_recovery() -> Result<()> {
        use crate::appearance::{Accent, Theme};
        use std::fs;

        struct TestDir(PathBuf);
        impl Drop for TestDir {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }

        // create_dir fails on a collision. Only a newly created test folder gets a guard.
        let dir = std::env::temp_dir().join(format!("mailwiz-store-{}", std::process::id()));
        fs::create_dir(&dir)?;
        let dir = TestDir(dir);
        let path = dir.0.join("mailbox.v1");
        let writer = lock(&path)?;
        assert!(lock(&path).is_err());
        let mut p = Profile::load(&path)?;
        assert!(p.mail.is_empty());
        p.appearance.theme = Theme::Dark;
        p.appearance.accent = Accent::Iris;
        p.appearance.sv = true;
        p.appearance.body_size = 900.;
        p.accounts.push(Account {
            email: WORK.into(),
            imap_host: "imap.example.invalid".into(),
            smtp_host: "smtp.example.invalid".into(),
            ..Default::default()
        });
        p.connected(
            Account::browser(false, "google@example.invalid"),
            "desktop.apps.googleusercontent.com",
        );
        p.accounts.reverse();
        p.client_ids
            .insert(WORK.into(), "stale.apps.googleusercontent.com".into());
        p.client_ids
            .insert("orphan".into(), "stale.apps.googleusercontent.com".into());
        p.book = crate::people::Book::demo();
        p.signature = "Synthetic signature".into();
        p.saved = vec!["from:åsa is:starred".into()];
        p.draft = Draft {
            formatted: false,
            from: WORK.into(),
            to: "team@example.invalid".into(),
            cc: "copy@example.invalid".into(),
            bcc: "private@example.invalid".into(),
            subject: "Till mötet".into(),
            body: "Synthetic draft line\n議事録".into(),
            files: vec![
                mailwiz_delivery::OutgoingFile::from_bytes(
                    "fixture.txt",
                    b"private file contents".to_vec(),
                )
                .unwrap(),
            ],
        };
        p.insert(vec![letter(0), letter(1)])?;
        let key = p.mail[0].key.clone();
        let index = std::mem::replace(&mut p.mail[0].index, "stale-index".into());
        p.save(&path)?;
        let original = fs::read(&path)?;
        assert!(
            !original
                .windows(p.signature.len())
                .any(|w| w == p.signature.as_bytes())
        );
        drop(writer);

        let _reopened = lock(&path)?;
        let mut restored = Profile::load(&path)?;
        p.appearance.normalize();
        assert_eq!(restored.appearance, p.appearance);
        assert!(restored.draft == p.draft);
        assert_eq!(restored.book.matches("mira")[0].email, "mira@example.org");
        assert_eq!(restored.accounts[0].email, WORK);
        assert_eq!(restored.accounts[0].imap_host, "imap.example.invalid");
        assert_eq!(restored.client_ids.len(), 1);
        assert_eq!(
            restored.client_ids["google@example.invalid"],
            "desktop.apps.googleusercontent.com"
        );
        assert_eq!(restored.signature, p.signature);
        assert_eq!(restored.saved, p.saved);
        assert_eq!(restored.mail.len(), 2);
        assert_eq!(restored.mail[0].key, key);
        assert_eq!(restored.mail[0].index, index);
        assert_eq!(search(&restored, "öresund budget-0000.pdf"), [0]);
        assert_eq!(search(&restored, &p.saved[0]), [0]);

        let mut damaged = original.clone();
        let middle = damaged.len() / 2;
        damaged[middle] ^= 1;
        fs::write(&path, &damaged)?;
        assert!(Profile::load(&path).is_err());
        assert_eq!(fs::read(&path)?, damaged);
        fs::write(&path, original)?;
        assert!(Profile::load(&path)?.draft == p.draft);

        restored.draft.subject = "Updated after recovery".into();
        restored.save(&path)?;
        assert!(Profile::load(&path)?.draft == restored.draft);
        Ok(())
    }

    #[test]
    fn registration_ids_follow_only_the_matching_verified_account() {
        let mut p: Profile = serde_json::from_str(r#"{"accounts":[]}"#).unwrap();
        assert!(p.client_ids.is_empty());
        let g = Account::browser(false, WORK);
        let id = "desktop.apps.googleusercontent.com";
        let ms = "5a5723db-f8ef-46f8-bb96-116873420144";
        let other = "personal@example.invalid";
        p.connected(g.clone(), id);
        p.connected(Account::browser(true, other), ms);
        assert_eq!(p.client_ids[WORK], id);
        assert_eq!(p.client_ids[other], ms);
        p.connected(g.clone(), ms);
        assert!(!p.client_ids.contains_key(WORK));
        assert_eq!(p.accounts.len(), 2);
        p.connected(g.clone(), id);
        p.connected(Account { oauth: false, ..g }, id);
        assert!(!p.client_ids.contains_key(WORK));
        assert_eq!(p.client_ids[other], ms);
        p.connected(Account::browser(true, other), "");
        assert!(p.client_ids.is_empty());
    }
    #[test]
    fn filters_and_accounts() {
        let d = Letter {
            from: "Åsa <a@example.org>".into(),
            subject: "Quarterly".into(),
            date: "2026-03-01".into(),
            ..Default::default()
        };
        let a = Item::new(d.clone(), "work");
        assert!(a.matches("from:åsa is:unread -has:attachment subject:quarter before:2027"));
        assert!(!a.matches("from:other"));
        let mut p = Profile::default();
        assert_eq!(
            p.insert(vec![a.clone(), a, Item::new(d, "home")]).unwrap(),
            2
        );
    }
    #[cfg(windows)]
    #[test]
    fn profile_protected_and_tamper_rejected() {
        let mut plain = b"private message body".to_vec();
        let mut c = protect(&mut plain, true).unwrap();
        assert!(!c.windows(plain.len()).any(|x| x == plain));
        assert_eq!(*protect(&mut c, false).unwrap(), plain);
        let i = c.len() / 2;
        c[i] ^= 1;
        assert!(protect(&mut c, false).is_err());
    }
}
