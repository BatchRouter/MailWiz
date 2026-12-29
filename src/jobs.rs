use crate::{
    sandbox,
    store::{Draft, Item},
};
use eframe::egui;
use mailwiz_delivery::Account;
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
    SignedIn(Account, Secret, String, Vec<Item>, usize),
    Sent(Draft),
    Invite(String),
    Exported,
}
pub struct Job {
    pub name: String,
    pub rx: Receiver<Output>,
}
impl Job {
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
pub fn connect(a: Account, s: Secret, public_id: String) -> Output {
    let (items, skipped) = fetch(&a, &s)?;
    Ok(Change::SignedIn(a, s, public_id, items, skipped))
}
pub fn sync(a: Account, s: Secret) -> Output {
    let (items, skipped) = fetch(&a, &s)?;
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
pub fn send(a: Account, s: Secret, d: Draft) -> Output {
    if a.email != d.from {
        return Err("Sender changed. Review the draft.".into());
    }
    mailwiz_delivery::send_many(&a, &s, &d.to, &d.cc, &d.bcc, &d.subject, &d.body)?;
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
