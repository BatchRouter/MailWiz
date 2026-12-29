//! Opt-in local profiles on macOS and Linux. A profile is sealed before any
//! bytes reach the filesystem. OS sign-in credentials have a separate lifetime.
use crate::{
    store::{self, Profile},
    t,
};
use anyhow::{Result, anyhow, ensure};
use argon2::{Algorithm, Argon2, Block, Params, Version};
use chacha20poly1305::{
    KeyInit, XChaCha20Poly1305, XNonce,
    aead::{Aead, Payload},
};
use eframe::egui::{self, Ui};
use std::{
    cell::RefCell,
    fs::{self, File},
    io::{ErrorKind, Read},
    path::Path,
    sync::{Arc, Mutex, mpsc},
};
use wiz_ui::{Button, Icon};
use zeroize::Zeroizing;

// V1 fixes the KDF parameters. Never accept costs supplied by a file.
// Layout: format | salt | nonce | ciphertext | authentication tag.
const MAGIC: &[u8] = b"MailWiz\x00\x01";
const SALT_LEN: usize = 16;
const PREFIX: usize = MAGIC.len() + SALT_LEN;
const NONCE_LEN: usize = 24;
const TAG_LEN: usize = 16;

struct SessionKey {
    salt: [u8; SALT_LEN],
    bytes: Zeroizing<[u8; 32]>,
}

// The worker temporarily owns the key while parsing. Move it to the UI
// thread only after authenticated decoding and all profile checks succeed.
thread_local! {
    static ACTIVE: RefCell<Option<SessionKey>> = const { RefCell::new(None) };
}

fn random<const N: usize>() -> Result<[u8; N]> {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes).map_err(|_| anyhow!("Randomness unavailable"))?;
    Ok(bytes)
}

impl SessionKey {
    fn derive(passphrase: &str, salt: [u8; SALT_LEN]) -> Result<Self> {
        ensure!(!passphrase.is_empty(), "Missing passphrase");
        // RFC 9106 section 7.4, second recommended profile. Supply an
        // explicitly zeroized working area even on unsuccessful derivations.
        let params = Params::new(65536, 3, 4, Some(32)).map_err(|_| anyhow!("Invalid KDF"))?;
        let mut memory = Zeroizing::new(Vec::new());
        memory.try_reserve_exact(params.block_count())?;
        memory.resize_with(params.block_count(), Block::default);
        let mut bytes = Zeroizing::new([0; 32]);
        Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
            .hash_password_into_with_memory(passphrase.as_bytes(), &salt, &mut *bytes, &mut *memory)
            .map_err(|_| anyhow!("Could not derive the profile key"))?;
        Ok(Self { salt, bytes })
    }

    fn seal(&self, data: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
        let nonce = XNonce::from(random::<NONCE_LEN>()?);
        let mut out = Zeroizing::new(Vec::with_capacity(
            PREFIX + NONCE_LEN + data.len() + TAG_LEN,
        ));
        out.extend_from_slice(MAGIC);
        out.extend_from_slice(&self.salt);
        let cipher = XChaCha20Poly1305::new((&*self.bytes).into());
        let sealed = cipher
            .encrypt(
                &nonce,
                Payload {
                    msg: data,
                    aad: &out,
                },
            )
            .map_err(|_| anyhow!("Profile encryption failed"))?;
        out.extend_from_slice(&nonce);
        out.extend_from_slice(&sealed);
        Ok(out)
    }

    fn open(&self, data: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
        ensure!(
            data.len() >= PREFIX + NONCE_LEN + TAG_LEN,
            "Incomplete profile"
        );
        let (prefix, rest) = data.split_at(PREFIX);
        ensure!(
            prefix.starts_with(MAGIC) && prefix[MAGIC.len()..] == self.salt,
            "Unexpected profile"
        );
        let (nonce, sealed) = rest.split_at(NONCE_LEN);
        let nonce = XNonce::try_from(nonce).map_err(|_| anyhow!("Missing nonce"))?;
        let cipher = XChaCha20Poly1305::new((&*self.bytes).into());
        let plain = cipher
            .decrypt(
                &nonce,
                Payload {
                    msg: sealed,
                    aad: prefix,
                },
            )
            .map_err(|_| anyhow!("Could not unlock profile"))?;
        Ok(Zeroizing::new(plain))
    }
}

pub(crate) fn protect(data: &mut [u8], encrypt: bool) -> Result<Zeroizing<Vec<u8>>> {
    ACTIVE.with_borrow(|slot| {
        let key = slot
            .as_ref()
            .ok_or_else(|| anyhow!("Unlock a profile first"))?;
        if encrypt {
            key.seal(data)
        } else {
            key.open(data)
        }
    })
}

fn exists(path: &Path) -> Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(meta) => {
            ensure!(meta.is_file(), "Expected a regular mailbox");
            Ok(true)
        }
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.into()),
    }
}

struct Unlocked {
    profile: Profile,
    lock: File,
    key: SessionKey,
}

fn unlock(path: &Path, create: bool, passphrase: Zeroizing<String>) -> Result<Unlocked> {
    let lock = store::lock(path)?;
    ensure!(exists(path)? != create, "Profile changed");
    let salt = if create {
        random()?
    } else {
        let mut header = [0; PREFIX];
        File::open(path)?.read_exact(&mut header)?;
        ensure!(header.starts_with(MAGIC), "Unknown profile format");
        header[MAGIC.len()..].try_into()?
    };
    let key = SessionKey::derive(&passphrase, salt)?;
    drop(passphrase);
    if create {
        let profile = Profile::default();
        let data = Zeroizing::new(serde_json::to_vec(&profile)?);
        let encrypted = key.seal(&data)?;
        // A competing file must never be replaced by an empty profile.
        wiz_base::save::create_with(path, |f| {
            use std::io::Write;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                f.set_permissions(fs::Permissions::from_mode(0o600))?;
            }
            f.write_all(&encrypted)
        })?;
        Ok(Unlocked { profile, lock, key })
    } else {
        ACTIVE.set(Some(key));
        let result = Profile::load(path);
        let key = ACTIVE.take().ok_or_else(|| anyhow!("Profile locked"))?;
        Ok(Unlocked {
            profile: result?,
            lock,
            key,
        })
    }
}

#[derive(Default)]
struct Prompt {
    create: Option<bool>,
    first: Zeroizing<String>,
    repeat: Zeroizing<String>,
    error: Option<&'static str>,
    pending: Option<mpsc::Receiver<Result<Unlocked>>>,
}

fn field(ui: &mut Ui, label: &str, text: &mut String) -> bool {
    let name = ui.label(label);
    let response = ui
        .add(
            wiz_ui::text_edit(ui, text)
                .password(true)
                .char_limit(513)
                .desired_width(f32::INFINITY),
        )
        .labelled_by(name.id);
    if let Some(mut history) = egui::text_edit::TextEditState::load(ui.ctx(), response.id) {
        history.clear_undoer();
    }
    response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))
}

type Choice = Option<(Profile, Option<File>)>;

impl Prompt {
    fn show(&mut self, ui: &mut Ui, path: &Path, sv: bool) -> Choice {
        let tr = |a, b| t(sv, a, b);
        if let Some(rx) = &self.pending {
            match rx.try_recv() {
                Ok(Ok(unlocked)) => {
                    ACTIVE.set(Some(unlocked.key));
                    return Some((unlocked.profile, Some(unlocked.lock)));
                }
                Err(mpsc::TryRecvError::Empty) => {
                    ui.horizontal(|ui| {
                        ui.ctx()
                            .request_repaint_after(std::time::Duration::from_secs(1));
                        ui.spinner();
                        ui.label(tr("Opening your mailbox…", "Öppnar brevlådan…"));
                    });
                    return None;
                }
                _ => {
                    self.pending = None;
                    self.error = Some(tr(
                        "Couldn’t open the profile. Check the passphrase, file and other windows.",
                        "Kunde inte öppna profilen. Kontrollera lösenfrasen, filen och andra fönster.",
                    ));
                }
            }
        }
        if let Some(create) = self.create {
            if create {
                ui.label(tr("Keep mail, drafts and settings on this device. Choose a unique passphrase of at least 12 characters. If you lose it, this profile cannot be recovered.", "Spara brev, utkast och inställningar på enheten. Välj en unik lösenfras med minst 12 tecken. Förlorar du den kan profilen inte återställas."));
            } else {
                ui.label(tr(
                    "Enter your local passphrase to read your saved mail.",
                    "Ange din lokala lösenfras för att läsa din sparade e-post.",
                ));
            }
            let enter = field(
                ui,
                tr("Profile passphrase", "Lösenfras för profilen"),
                &mut self.first,
            );
            let submit = if create {
                field(
                    ui,
                    tr("Confirm passphrase", "Upprepa lösenfrasen"),
                    &mut self.repeat,
                )
            } else {
                enter
            };
            let action = if create {
                tr("Create encrypted profile", "Skapa krypterad profil")
            } else {
                tr("Unlock", "Lås upp")
            };
            if ui
                .add(Button::primary(
                    if create { Icon::Lock } else { Icon::Unlock },
                    action,
                ))
                .clicked()
                || submit
            {
                self.error = None;
                if !(12..=512).contains(&self.first.chars().count()) || self.first.trim().is_empty()
                {
                    self.error = Some(tr(
                        "Choose 12 to 512 characters.",
                        "Välj 12 till 512 tecken.",
                    ));
                } else if create && self.repeat != self.first {
                    self.error = Some(tr(
                        "Passphrases differ. Try again.",
                        "Lösenfraserna skiljer sig. Försök igen.",
                    ));
                } else {
                    let password = std::mem::take(&mut self.first);
                    self.repeat = Default::default();
                    let (tx, rx) = mpsc::channel();
                    let ctx = ui.ctx().clone();
                    let path = path.to_owned();
                    let worker = std::thread::Builder::new().spawn(move || {
                        let _ = tx.send(unlock(&path, create, password));
                        ctx.request_repaint();
                    });
                    if worker.is_ok() {
                        self.pending = Some(rx);
                        ui.ctx().request_repaint();
                        return None;
                    }
                    self.error = Some(tr(
                        "Couldn’t start decryption.",
                        "Kunde inte starta dekryptering.",
                    ));
                }
            }
            if let Some(msg) = self.error {
                ui.colored_label(wiz_ui::palette(ui.ctx()).warning, msg);
            }
        } else {
            ui.label(tr(
                "Profile unavailable. Check the folder and reopen MailWiz.",
                "Profilen är inte tillgänglig. Kontrollera mappen och öppna MailWiz igen.",
            ));
        }
        ui.separator();
        ui.label(tr(
            "A temporary session starts empty. Changes disappear when you close MailWiz.",
            "En tillfällig session börjar tom. Ändringar försvinner när du stänger MailWiz.",
        ));
        if ui
            .add(Button::quiet(
                Icon::Stopwatch,
                tr("Use a temporary session", "Använd en tillfällig session"),
            ))
            .clicked()
        {
            ACTIVE.set(None);
            return Some((Profile::default(), None));
        }
        None
    }
}

pub(crate) fn setup(ui: &mut Ui, path: &Path, sv: bool) -> Choice {
    type State = Arc<Mutex<Prompt>>;
    let id = egui::Id::new("mailwiz.portable.startup");
    let state: State = ui.data(|d| d.get_temp::<State>(id)).unwrap_or_else(|| {
        let prompt = Prompt {
            create: exists(path).ok().map(|present| !present),
            ..Default::default()
        };
        let state = Arc::new(Mutex::new(prompt));
        ui.data_mut(|d| d.insert_temp(id, state.clone()));
        state
    });
    let mut form = state.lock().ok()?;
    let mut result = None;
    egui::CentralPanel::default().show_inside(ui, |ui| {
        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.add_space(24.);
            ui.horizontal(|ui| {
                let width = ui.available_width().min(440.);
                ui.add_space(((ui.available_width() - width) / 2.).max(0.));
                ui.vertical(|ui| {
                    ui.set_width(width);
                    wiz_ui::card(ui, Some(t(sv, "Local mailbox", "Lokal brevlåda")), |ui| {
                        ui.spacing_mut().item_spacing.y = 9.;
                        result = form.show(ui, path, sv);
                    });
                });
            });
        });
    });
    if result.is_some() {
        ui.data_mut(|d| d.remove::<State>(id));
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    struct Fixture(PathBuf);
    impl Fixture {
        fn new() -> Result<Self> {
            let folder = std::env::temp_dir().join(format!(
                "mailwiz-local-{:x}",
                u128::from_le_bytes(random()?)
            ));
            fs::create_dir(&folder)?;
            Ok(Self(folder.join("mailbox.v1")))
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.0);
            let _ = fs::remove_file(self.0.with_extension("lock"));
            let _ = fs::remove_dir(self.0.parent().unwrap());
        }
    }

    #[test]
    fn authentication_rejects_modified_headers_nonces_data_tags_and_truncation() -> Result<()> {
        let session = SessionKey {
            salt: [2; 16],
            bytes: Zeroizing::new([7; 32]),
        };
        let original = session.seal(b"synthetic mail")?;
        assert_eq!(session.open(&original)?.as_slice(), b"synthetic mail");
        assert_ne!(original, session.seal(b"synthetic mail")?);
        for i in 0..original.len() {
            assert!(session.open(&original[..i]).is_err());
            let mut damaged = original.clone();
            damaged[i] ^= 1;
            assert!(session.open(&damaged).is_err());
        }
        let other = SessionKey {
            salt: [2; 16],
            bytes: Zeroizing::new([8; 32]),
        };
        assert!(other.open(&original).is_err());
        Ok(())
    }

    #[test]
    fn create_lock_save_unlock_and_reject_wrong_passphrase_in_place() -> Result<()> {
        let dir = Fixture::new()?;
        let path = &dir.0;
        let pass = || Zeroizing::new("synthetic täst phrase 🎨".to_owned());
        assert!(unlock(path, false, pass()).is_err());
        let mut session = unlock(path, true, pass())?;
        assert!(store::lock(path).is_err());
        session.profile.signature = "private local signature".into();
        assert!(session.profile.save(path).is_err());
        ACTIVE.set(Some(session.key));
        session.profile.save(path)?;
        ACTIVE.set(None);
        drop(session.lock);
        let bytes = fs::read(path)?;
        assert!(
            !bytes
                .windows(session.profile.signature.len())
                .any(|w| w == session.profile.signature.as_bytes())
        );
        assert!(unlock(path, true, pass()).is_err());
        assert!(
            unlock(
                path,
                false,
                Zeroizing::new("another synthetic phrase".to_owned())
            )
            .is_err()
        );
        assert!(protect(&mut [], true).is_err());
        assert_eq!(fs::read(path)?, bytes);
        let restored = unlock(path, false, pass())?;
        assert_eq!(restored.profile.signature, session.profile.signature);
        drop(restored);
        let mut bad = bytes;
        bad.truncate(PREFIX - 1);
        fs::write(path, &bad)?;
        assert!(unlock(path, false, pass()).is_err());
        assert_eq!(fs::read(path)?, bad);
        Ok(())
    }

    #[test]
    fn startup_form_fits_a_narrow_window_and_keeps_temp_sessions_off_disk() -> Result<()> {
        let dir = Fixture::new()?;
        let ctx = egui::Context::default();
        for sv in [false, true] {
            let mut selected = None;
            let mut frame = |events| {
                ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(440., 560.),
                        )),
                        events,
                        ..Default::default()
                    },
                    |ui| {
                        if let Some(choice) = setup(ui, &dir.0, sv) {
                            selected = Some(choice);
                        }
                        assert!(ui.min_rect().width() <= 441.);
                    },
                )
            };
            let output = frame(vec![]);
            let name = t(
                sv,
                "Use a temporary session",
                "Använd en tillfällig session",
            );
            let pos = output
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Text(txt) if txt.galley.text() == name => {
                        Some(txt.pos + txt.galley.size() / 2.)
                    }
                    _ => None,
                })
                .expect("temporary session available");
            for pressed in [true, false] {
                frame(vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ]);
            }
            assert!(matches!(selected, Some((_, None))));
            assert!(!dir.0.try_exists()?);
            assert!(!dir.0.with_extension("lock").try_exists()?);
            assert!(protect(&mut [], true).is_err());
        }
        Ok(())
    }
}
