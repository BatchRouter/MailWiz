use crate::{
    sandbox,
    store::{Draft, Item},
};
use eframe::egui;
use mailwiz_delivery::{Account, OutgoingFile};
use mailwiz_signin::Session;
use std::{
    io::Read,
    path::Path,
    sync::mpsc::{self, Receiver},
};
use zeroize::Zeroizing;
pub type Secret = Zeroizing<String>;
pub type Output = Result<Change, String>;
pub enum Change {
    Mail(Vec<Item>, usize),
    SignedIn(Account, Session, String, Vec<Item>, usize),
    Attached(u64, OutgoingFile),
    Sent(Draft),
    BeforeSmtp(Draft, String),
    Invite(String),
    Exported,
}
pub struct Job {
    pub name: String,
    pub rx: Receiver<Output>,
    pub can_close: bool,
    pub restoring: bool,
}
impl Job {
    /// Closing the process may abandon a sign-in. No mail has been sent and
    /// the mailbox profile changes only after the UI accepts the result. A
    /// saved browser grant can already have been consumed or replaced in the
    /// OS vault. Interrupted renewal can require fresh interactive sign-in.
    pub fn sign_in(
        ctx: &egui::Context,
        name: &str,
        task: impl FnOnce() -> Output + Send + 'static,
    ) -> Self {
        Self {
            can_close: true,
            ..Self::start(ctx, name, task)
        }
    }
    pub fn start(
        ctx: &egui::Context,
        name: &str,
        task: impl FnOnce() -> Output + Send + 'static,
    ) -> Self {
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(task))
                .unwrap_or_else(|_| {
                    Err("The background task stopped. Your previous data is unchanged.".into())
                });
            let _ = tx.send(result);
            ctx.request_repaint();
        });
        Self {
            name: name.to_owned(),
            rx,
            can_close: false,
            restoring: false,
        }
    }
}
fn file(path: &Path) -> Result<Vec<u8>, String> {
    let mut data = Vec::new();
    // Check before opening as opening a named pipe can block indefinitely.
    // Recheck the opened handle below before reading.
    if !path.metadata().is_ok_and(|m| m.is_file()) {
        return Err("Choose a regular file".into());
    }
    let f = std::fs::File::open(path).map_err(|_| "Could not open the selected file")?;
    if !f.metadata().is_ok_and(|m| m.is_file()) {
        return Err("Choose a regular file".into());
    }
    f.take((sandbox::INPUT + 1) as u64)
        .read_to_end(&mut data)
        .map_err(|_| "Could not read the file")?;
    if data.len() > sandbox::INPUT {
        return Err("File exceeds the 4 MiB limit".into());
    }
    Ok(data)
}
pub fn open(path: &Path) -> Output {
    let bytes = file(path)?;
    if path
        .extension()
        .is_some_and(|x| x.eq_ignore_ascii_case("ics"))
    {
        return String::from_utf8(bytes)
            .map(Change::Invite)
            .map_err(|_| "Use a UTF-8 calendar".to_owned());
    }
    let letters = sandbox::parse(&bytes).map_err(|e| format!("Could not read this mail. {e}"))?;
    Ok(Change::Mail(
        letters.into_iter().map(|d| Item::new(d, "")).collect(),
        0,
    ))
}
fn credential(
    a: &Account,
    session: &Session,
    saved: Option<crate::remember::Saved>,
) -> Result<Secret, String> {
    // Reject a modified destination before a token can be read or refreshed.
    a.validate()?;
    if let Some(saved) = saved {
        return saved.credential(a, session);
    }
    session.credential(
        a.oauth.then(|| *a == Account::browser(true, &a.email)),
        &a.email,
    )
}
pub fn connect(a: Account, s: Session, public_id: String) -> Output {
    let auth = credential(&a, &s, None)?;
    let (items, skipped) = fetch(&a, &auth)?;
    Ok(Change::SignedIn(a, s, public_id, items, skipped))
}
pub fn sync(a: Account, s: Session, saved: Option<crate::remember::Saved>) -> Output {
    let auth = credential(&a, &s, saved)?;
    let (items, skipped) = fetch(&a, &auth)?;
    Ok(Change::Mail(items, skipped))
}
fn fetch(a: &Account, s: &str) -> Result<(Vec<Item>, usize), String> {
    let mut skipped = 0;
    let mut msgs = Vec::new();
    let batch = mailwiz_delivery::fetch_with_stats(a, s)?;
    skipped += batch.skipped;
    let mut budget = 32 * 1024 * 1024usize;
    let mut storage_budget = 56 * 1024 * 1024usize;
    for b in batch.messages {
        match sandbox::parse(&b) {
            Ok(mut d) if d.len() == 1 => {
                let item = Item::new(d.remove(0), &a.email);
                let size = item.index.len() + item.data.calendar.len();
                if size > budget || item.storage_cost() > storage_budget {
                    skipped += 1;
                    continue;
                }
                budget -= size;
                storage_budget -= item.storage_cost();
                msgs.push(item);
            }
            _ => skipped += 1,
        }
    }
    Ok((msgs, skipped))
}
pub fn send(a: Account, s: Session, d: Draft, saved: Option<crate::remember::Saved>) -> Output {
    if a.email != d.from {
        return Err("Sender changed. Review the draft.".into());
    }
    let auth = match credential(&a, &s, saved) {
        Ok(auth) => auth,
        Err(reason) => return Ok(Change::BeforeSmtp(d, reason)),
    };
    mailwiz_delivery::send_with_files(
        &a, &auth, &d.to, &d.cc, &d.bcc, &d.subject, &d.body, &d.files,
    )?;
    Ok(Change::Sent(d))
}
pub fn calendar_export(path: &Path, data: String) -> Output {
    use std::io::Write;
    if !path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("ics"))
    {
        return Err("Choose a new file ending in .ics".into());
    }
    let mut f = std::fs::File::create_new(path)
        .map_err(|_| "Choose a new filename in a writable folder")?;
    f.write_all(data.as_bytes())
        .and_then(|_| f.sync_all())
        .map_err(|_| "Calendar export incomplete")?;
    Ok(Change::Exported)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn closing_can_abandon_a_login_but_not_an_ordinary_job() {
        let ctx = egui::Context::default();
        assert!(Job::sign_in(&ctx, "Sign in", || Err("Cancelled".into())).can_close);
        assert!(!Job::start(&ctx, "Work", || Err("Failed".into())).can_close);
    }
    #[test]
    fn directories_and_oversized_imports_are_rejected() {
        let dir = std::env::temp_dir();
        assert!(file(&dir).is_err());
        let target = dir.join(format!("mailwiz-{}-oversized.eml", std::process::id()));
        std::fs::File::create_new(&target)
            .unwrap()
            .set_len(sandbox::INPUT as u64 + 1)
            .unwrap();
        let err = file(&target).unwrap_err();
        std::fs::remove_file(target).unwrap();
        assert!(err.contains("4 MiB"));
    }
    #[test]
    fn no_overwrite() {
        let dir = std::env::temp_dir();
        let file = dir.join(format!("mailwiz-{}-calendar.ics", std::process::id()));
        if file.exists() {
            panic!("stale fixture")
        };
        calendar_export(&file, "one".into()).unwrap();
        assert!(calendar_export(&file, "two".into()).is_err());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "one");
        std::fs::remove_file(file).unwrap();
    }
}
