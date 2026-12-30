//! Drive the real eframe entry point with synthetic files and no native dialogs.
use super::*;
use eframe::App;
use std::fs;

pub(super) struct Fixture(pub(super) PathBuf);
impl Fixture {
    pub(super) fn new(name: &str) -> Self {
        let folder =
            std::env::temp_dir().join(format!("mailwiz-startup-{}-{name}", std::process::id()));
        fs::create_dir(&folder).unwrap();
        Self(folder)
    }
    fn letter(&self) -> PathBuf {
        let path = self.0.join("fixture.eml");
        fs::write(&path, "From: Tester <from@example.invalid>\r\nSubject: Synthetic startup fixture\r\n\r\nLocal body\r\n").unwrap();
        path
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub(super) fn frame(ctx: &egui::Context, desk: &mut Desk, paths: &[PathBuf]) -> egui::FullOutput {
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(790., 600.),
        )),
        dropped_files: paths
            .iter()
            .map(|path| egui::DroppedFile {
                path: Some(path.clone()),
                ..Default::default()
            })
            .collect(),
        ..Default::default()
    };
    ctx.run_ui(input, |ui| desk.ui(ui, &mut eframe::Frame::_new_kittest()))
}

fn finish(ctx: &egui::Context, desk: &mut Desk) {
    let limit = Instant::now() + Duration::from_secs(8);
    while desk.job.is_some() && Instant::now() < limit {
        desk.poll(ctx);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(desk.job.is_none(), "File reader timed out");
    assert_eq!(
        desk.p
            .mail
            .iter()
            .filter(|item| item.data.subject == "Synthetic startup fixture")
            .count(),
        1,
        "{}",
        desk.notice
    );
}

#[test]
fn demo_skips_startup_paths_but_accepts_deliberate_single_file_drops() {
    let dir = Fixture::new("demo");
    let file = dir.letter();
    let ctx = egui::Context::default();
    let mut desk = Desk::new(&ctx, true, View::Inbox);
    desk.startup_file(Some(file.clone()));
    assert!(desk.p.accounts.is_empty() && desk.p.mail.is_empty() && desk.p.agenda.is_empty());
    assert!(desk.p.book.matches("").is_empty());
    frame(&ctx, &mut desk, &[]);
    assert!(desk.first_file.is_none() && desk.job.is_none());
    frame(&ctx, &mut desk, &[file.clone(), file.clone()]);
    assert!(desk.job.is_none() && desk.p.mail.is_empty());
    assert!(desk.file_notice.unwrap().contains("one local file"));
    frame(&ctx, &mut desk, &[file]);
    finish(&ctx, &mut desk);
    desk.flush();
    assert!(desk.demo && desk.path.is_none() && desk.file_notice.is_none());
    assert_eq!(desk.p.mail.len(), 1);
}

#[test]
fn queued_startup_file_survives_a_busy_frame_and_runs_once() {
    let dir = Fixture::new("deferred");
    let ctx = egui::Context::default();
    let mut desk = Desk::with_profile(&ctx, false, View::Inbox, None);
    let (tx, rx) = std::sync::mpsc::channel();
    desk.job = Some(Job {
        name: "Fixture task".into(),
        rx,
        can_close: false,
        restoring: false,
    });
    desk.startup_file(Some(dir.letter()));
    frame(&ctx, &mut desk, &[dir.0.join("other.eml")]);
    assert!(desk.first_file.is_some() && desk.p.mail.is_empty());
    assert!(desk.file_notice.unwrap().contains("Try again"));
    tx.send(Ok(Change::Exported)).unwrap();
    frame(&ctx, &mut desk, &[]);
    frame(&ctx, &mut desk, &[]);
    assert!(desk.first_file.is_none());
    finish(&ctx, &mut desk);
    frame(&ctx, &mut desk, &[]);
    assert!(desk.job.is_none() && desk.file_notice.is_none());
}

#[cfg(windows)]
#[test]
fn unavailable_profile_keeps_imports_in_memory_and_preserves_the_original() {
    for busy in [true, false] {
        let dir = Fixture::new(if busy { "busy" } else { "damaged" });
        let path = dir.0.join("mailbox.v1");
        if busy {
            let profile = Profile {
                signature: "Synthetic private signature".into(),
                ..Default::default()
            };
            profile.save(&path).unwrap();
        } else {
            fs::write(&path, b"damaged synthetic bytes").unwrap();
        }
        let original = fs::read(&path).unwrap();
        let other_writer = busy.then(|| store::lock(&path).unwrap());
        let ctx = egui::Context::default();
        let mut desk = Desk::with_profile(&ctx, false, View::Inbox, Some(path.clone()));
        assert!(desk.original_profile_failed && desk.p.signature.is_empty());
        desk.startup_file(Some(dir.letter()));
        frame(&ctx, &mut desk, &[]);
        finish(&ctx, &mut desk);
        desk.flush();
        assert_eq!(fs::read(&path).unwrap(), original);
        assert!(!desk.save_error);
        drop(desk);
        drop(other_writer);
        let reopened = Desk::with_profile(&ctx, false, View::Inbox, Some(path));
        assert_eq!(reopened.original_profile_failed, !busy);
        assert!(reopened.p.mail.is_empty());
        if busy {
            assert_eq!(reopened.p.signature, "Synthetic private signature");
        }
    }
}

#[cfg(windows)]
#[test]
fn first_run_import_survives_reopen_in_its_own_profile() {
    let dir = Fixture::new("fresh");
    let path = dir.0.join("mailbox.v1");
    let ctx = egui::Context::default();
    let mut desk = Desk::with_profile(&ctx, false, View::Inbox, Some(path.clone()));
    assert!(!desk.original_profile_failed && desk.p.mail.is_empty());
    desk.startup_file(Some(dir.letter()));
    frame(&ctx, &mut desk, &[]);
    finish(&ctx, &mut desk);
    desk.flush();
    drop(desk);
    let reopened = Desk::with_profile(&ctx, false, View::Inbox, Some(path));
    assert_eq!(reopened.p.mail.len(), 1);
    assert_eq!(reopened.p.mail[0].data.subject, "Synthetic startup fixture");
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
fn startup_file_waits_for_a_session_and_early_drops_need_a_retry() {
    let dir = Fixture::new("temporary");
    let path = dir.0.join("mailbox.v1");
    let ctx = egui::Context::default();
    let mut desk = Desk::with_profile(&ctx, false, View::Inbox, Some(path.clone()));
    desk.startup_file(Some(dir.letter()));
    let _ = frame(&ctx, &mut desk, &[dir.0.join("dropped.eml")]);
    let _ = frame(&ctx, &mut desk, &[]);
    let output = frame(&ctx, &mut desk, &[]);
    assert!(desk.job.is_none() && desk.first_file.is_some());
    assert!(desk.file_notice.unwrap().contains("again"));
    let pos = output
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            egui::Shape::Text(txt) if txt.galley.text() == "Use a temporary session" => {
                Some(txt.pos + txt.galley.size() / 2.)
            }
            _ => None,
        })
        .expect("temporary session available");
    for pressed in [true, false] {
        let _ = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(790., 600.),
                )),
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
    assert!(desk.unlock.is_none() && desk.path.is_none() && desk._lock.is_none());
    frame(&ctx, &mut desk, &[]);
    finish(&ctx, &mut desk);
    desk.flush();
    assert!(!path.exists() && !path.with_extension("lock").exists());
}
