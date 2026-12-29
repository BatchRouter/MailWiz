//! User-scoped local snapshot. Credentials and executable content never enter it.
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
    pub from: String,
    pub to: String,
    pub cc: String,
    pub bcc: String,
    pub subject: String,
    pub body: String,
}
impl Draft {
    pub fn empty(&self) -> bool {
        self.to.is_empty()
            && self.cc.is_empty()
            && self.bcc.is_empty()
            && self.subject.is_empty()
            && self.body.is_empty()
    }
}
#[derive(Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Item {
    pub data: Letter,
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
}
impl Item {
    pub fn new(data: Letter, account: &str) -> Self {
        let key = format!(
            "{:x}",
            Sha256::digest(serde_json::to_vec(&(account, &data)).unwrap_or_default())
        );
        let mut item = Self {
            data,
            account: account.to_string(),
            key,
            ..Default::default()
        };
        item.prepare();
        item
    }
    fn prepare(&mut self) {
        let d = &self.data;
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
    pub fn matches(&self, terms: &str) -> bool {
        let d = &self.data;
        terms.split_whitespace().all(|term| {
            let (inverse, x) = term.strip_prefix('-').map_or((false, term), |s| (true, s));
            let test = match x.split_once(':') {
                Some(("is", "unread")) => !self.read,
                Some(("is", "read")) => self.read,
                Some(("is", "starred")) => self.starred,
                Some(("has", "attachment")) => !d.attachments.is_empty(),
                Some(("has", "invite")) => !d.calendar.is_empty(),
                Some(("from", s)) => d.from.to_lowercase().contains(s),
                Some(("to", s)) => d.to.to_lowercase().contains(s),
                Some(("subject", s)) => d.subject.to_lowercase().contains(s),
                Some(("tag", s)) => self.tag.to_lowercase().contains(s),
                Some(("before", s)) => d.date.get(..10).is_some_and(|v| v < s),
                Some(("after", s)) => d.date.get(..10).is_some_and(|v| v > s),
                _ => self.index.contains(x),
            };
            test != inverse
        })
    }
}
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Profile {
    pub appearance: Appearance,
    pub agenda: Agenda,
    pub accounts: Vec<Account>,
    pub mail: Vec<Item>,
    pub draft: Draft,
    pub signature: String,
    pub saved: Vec<String>,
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
impl Profile {
    pub fn insert(&mut self, batch: Vec<Item>) -> Result<usize> {
        let mut seen: std::collections::HashSet<String> =
            self.mail.iter().map(|m| m.key.clone()).collect();
        let mut additions: Vec<_> = batch
            .into_iter()
            .filter(|r| seen.insert(r.key.clone()))
            .collect();
        let count = additions.len();
        ensure!(
            count + self.mail.len() <= 2500
                && additions
                    .iter()
                    .chain(&self.mail)
                    .map(|m| m.index.len() + m.data.calendar.len())
                    .sum::<usize>()
                    <= 32 * 1024 * 1024,
            "Local mailbox full. Remove unwanted messages to free space."
        );
        additions.append(&mut self.mail);
        self.mail = additions;
        Ok(count)
    }
    pub fn path() -> Option<PathBuf> {
        if !cfg!(windows) {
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
            return Ok(Self::default());
        }
        ensure!(
            path.metadata()?.len() <= MAX_FILE as u64,
            "Oversized profile"
        );
        let mut bytes = std::fs::read(path)?;
        let mut p: Self = serde_json::from_slice(&protect(&mut bytes, false)?)?;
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
#[cfg(not(windows))]
fn protect(_data: &mut [u8], _encrypt: bool) -> Result<Zeroizing<Vec<u8>>> {
    anyhow::bail!("Session only on this platform")
}

#[cfg(test)]
mod tests {
    use super::*;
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
