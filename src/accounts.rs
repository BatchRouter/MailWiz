//! Session credentials stay separate from saved addresses and server settings.
use crate::*;
use eframe::egui;
use mailwiz_signin::Session;
use wiz_ui::settings::settings_card;
#[cfg(test)]
use zeroize::Zeroizing;

pub(super) const GOOGLE: usize = 1;
pub(super) const MICROSOFT: usize = 2;
const ICLOUD: usize = 3;
const YAHOO: usize = 4;
const FASTMAIL: usize = 5;
pub(super) const CUSTOM: usize = 6;

// A local hint only. Use complete domains so suffixes, lookalikes and
// partial addresses never select a remote service.
fn suggested_provider(email: &str) -> usize {
    let email = email.trim_matches(' ');
    let Some((user, domain)) = email.split_once('@') else {
        return 0;
    };
    if user.is_empty() || email.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return 0;
    }
    match domain.to_ascii_lowercase().as_str() {
        "gmail.com" | "googlemail.com" => GOOGLE,
        "outlook.com" | "hotmail.com" | "live.com" | "msn.com" | "outlook.se" | "hotmail.se"
        | "live.se" | "hotmail.co.uk" | "outlook.co.uk" => MICROSOFT,
        "icloud.com" | "me.com" | "mac.com" => ICLOUD,
        "yahoo.com" | "yahoo.se" | "yahoo.co.uk" | "ymail.com" | "rocketmail.com" => YAHOO,
        "fastmail.com" | "fastmail.fm" => FASTMAIL,
        _ => 0,
    }
}

fn preset(provider: usize, email: &str, browser: bool) -> Account {
    let (incoming, outgoing, port) = match provider {
        GOOGLE => {
            return Account {
                oauth: browser,
                ..Account::browser(false, email)
            };
        }
        MICROSOFT => return Account::browser(true, email),
        ICLOUD => ("imap.mail.me.com", "smtp.mail.me.com", 587),
        YAHOO => ("imap.mail.yahoo.com", "smtp.mail.yahoo.com", 465),
        FASTMAIL => ("imap.fastmail.com", "smtp.fastmail.com", 465),
        _ => ("", "", 465),
    };
    Account {
        email: email.into(),
        imap_host: incoming.into(),
        smtp_host: outgoing.into(),
        smtp_port: port,
        ..Default::default()
    }
}

pub(super) fn saved_provider(account: &Account) -> usize {
    (GOOGLE..=FASTMAIL)
        .find(|&n| preset(n, &account.email, account.oauth) == *account)
        .unwrap_or(CUSTOM)
}

fn field(ui: &mut egui::Ui, name: &str, value: &mut String, password: bool) -> bool {
    let title = ui.label(name);
    let response = ui.add(
        wiz_ui::text_edit(ui, value)
            .desired_width(f32::INFINITY)
            .char_limit(512)
            .password(password),
    );
    // Clear egui's shared edit history on every frame, including a frame
    // where the user leaves this provider or submits the form.
    if password
        && let Some(mut history) = egui::text_edit::TextEditState::load(ui.ctx(), response.id)
    {
        history.clear_undoer();
    }
    response.labelled_by(title.id).changed()
}

impl Login {
    fn choose(&mut self, provider: usize) {
        *self = Self {
            provider,
            account: Account {
                email: std::mem::take(&mut self.account.email),
                ..Default::default()
            },
            browser: provider == MICROSOFT
                || (provider == GOOGLE && mailwiz_signin::configured(false)),
            ..Default::default()
        };
    }

    fn reconnect(account: &Account) -> Self {
        let provider = saved_provider(account);
        let mut saved = account.clone();
        // Browser tokens are only issued for a recognized, immutable preset.
        saved.oauth = provider != CUSTOM && account.oauth;
        Self {
            provider,
            browser: saved.oauth,
            account: saved,
            ..Default::default()
        }
    }

    fn address_changed(&mut self, previous_hint: usize) {
        self.clear_credentials();
        self.client_id.clear();
        // Keep a deliberate override for organization mail and custom IMAP.
        if self.provider == 0 || self.provider == previous_hint {
            let hint = suggested_provider(&self.account.email);
            if hint != self.provider {
                self.choose(hint);
            }
        }
    }

    fn restore_id(&mut self, saved: Option<&String>) {
        if self.account.oauth
            && matches!(self.provider, GOOGLE | MICROSOFT)
            && self.account == preset(self.provider, &self.account.email, true)
            && !mailwiz_signin::configured(self.provider == MICROSOFT)
            && let Some(id) = saved
            && mailwiz_signin::valid_id(self.provider == MICROSOFT, id)
        {
            self.client_id.clone_from(id);
        }
    }

    fn clear_for(&mut self, email: &str) {
        if self.account.email.trim() == email {
            *self = Self::default();
        }
    }

    pub(super) fn in_progress(&self) -> bool {
        self.provider != 0 || !self.account.email.is_empty()
    }

    fn browser_login(&self) -> bool {
        self.provider == MICROSOFT || self.provider == GOOGLE && self.browser
    }

    fn action(&self, sv: bool) -> &'static str {
        match self.provider {
            GOOGLE if self.browser => t(sv, "Continue with Google", "Fortsätt med Google"),
            MICROSOFT => t(sv, "Continue with Microsoft", "Fortsätt med Microsoft"),
            _ => t(sv, "Connect account", "Anslut konto"),
        }
    }

    fn registration_ready(&self) -> bool {
        let ms = self.provider == MICROSOFT;
        if self.client_id.trim().is_empty() {
            mailwiz_signin::configured(ms)
        } else {
            mailwiz_signin::valid_id(ms, self.client_id.trim())
        }
    }

    // Called only for a saved account row. The visible address and the endpoints
    // must describe the exact preset, even when a newer build bundles an ID.
    fn quick_sign_in(&self, saved: Option<&String>) -> bool {
        if !self.browser_login()
            || !self.browser
            || !self.account.oauth
            || self.account != preset(self.provider, &self.account.email, true)
            || self.account.email != self.account.email.trim()
            || self.account.validate().is_err()
            || !self.secret.is_empty()
            || !self.client_secret.is_empty()
            || self.renew
        {
            return false;
        }
        let ms = self.provider == MICROSOFT;
        match saved {
            // An imported Google registration can need its secret again.
            Some(id) => ms && id == &self.client_id && mailwiz_signin::valid_id(true, id),
            None => {
                self.client_id.is_empty()
                    && if ms {
                        mailwiz_signin::configured(true)
                    } else {
                        mailwiz_signin::google_secret_configured()
                    }
            }
        }
    }

    // Drop both kinds of credential before resolving the file picker result.
    fn apply_import(&mut self, result: Result<(String, Secret), String>) -> Result<(), String> {
        self.clear_credentials();
        self.client_id.clear();
        let (id, secret) = result?;
        let ms = self.provider == MICROSOFT;
        if !self.browser_login()
            || !self.browser
            || !mailwiz_signin::valid_id(ms, &id)
            || (ms && !secret.is_empty())
        {
            return Err("Choose a desktop registration for the selected provider.".into());
        }
        self.client_id = id;
        self.client_secret = secret;
        Ok(())
    }

    fn clear_credentials(&mut self) {
        self.renew = false;
        self.secret = Secret::default();
        self.client_secret = Secret::default();
    }

    fn ready_account_with_password(&self, password: &str) -> Result<Account, String> {
        let email = self.account.email.trim_matches(' ');
        // Recreate provider endpoints at the trust boundary. The editable account
        // and any persisted host values cannot override the browser destination.
        let mut account = preset(self.provider, email, self.browser);
        match self.provider {
            CUSTOM => {
                account.username = self.account.username.trim().to_owned();
                account.imap_host = self.account.imap_host.trim().to_owned();
                account.smtp_host = self.account.smtp_host.trim().to_owned();
                account.imap_port = self.account.imap_port;
                account.smtp_port = self.account.smtp_port;
            }
            GOOGLE..=FASTMAIL => {}
            _ => return Err("Choose a provider.".into()),
        }
        account.validate()?;
        if !account.oauth && password.is_empty() {
            return Err("Enter an app password.".into());
        }
        Ok(account)
    }

    fn submit(&mut self) -> Result<(Account, Secret, Secret), String> {
        // Retain the public configuration for retries. Each secret leaves the
        // form exactly once and is dropped even if local validation fails.
        let mut password = std::mem::take(&mut self.secret);
        let google_secret = std::mem::take(&mut self.client_secret);
        let account = self.ready_account_with_password(&password)?;
        if account.oauth {
            let google_secret = if self.provider == GOOGLE {
                google_secret
            } else {
                Secret::default()
            };
            mailwiz_signin::validate(
                self.provider == MICROSOFT,
                &account.email,
                &self.client_id,
                &google_secret,
            )?;
            return Ok((account, Secret::default(), google_secret));
        }
        if self.provider == GOOGLE {
            // Generated passwords appear in groups of four in Google settings.
            password.retain(|c| c != ' ');
            if password.is_empty() {
                return Err("Enter the app password Google generated.".into());
            }
        }
        Ok((account, password, Secret::default()))
    }

    fn address_and_provider(&mut self, ui: &mut egui::Ui, sv: bool) -> bool {
        let tr = |en, sw| t(sv, en, sw);
        let previous = suggested_provider(&self.account.email);
        let mut changed = field(
            ui,
            tr("Email address", "E-postadress"),
            &mut self.account.email,
            false,
        );
        if changed {
            self.address_changed(previous);
        }
        if self.provider == 0 {
            ui.small(tr(
                "Choose your mail service. For another IMAP server, choose Custom.",
                "Välj din e-posttjänst. För en annan IMAP-server väljer du Eget.",
            ));
        } else if suggested_provider(&self.account.email) == self.provider {
            ui.small(tr(
                "Suggested from your address.",
                "Förslag utifrån din adress.",
            ));
        }
        ui.horizontal_wrapped(|ui| {
            let colors = wiz_ui::palette(ui.ctx());
            for (id, name) in [
                (GOOGLE, "Gmail"),
                (MICROSOFT, "Outlook"),
                (ICLOUD, "iCloud"),
                (YAHOO, "Yahoo"),
                (FASTMAIL, "Fastmail"),
                (CUSTOM, tr("Custom", "Eget")),
            ] {
                let selected = self.provider == id;
                let button = egui::Button::new(name)
                    .selected(selected)
                    .frame(true)
                    .stroke(egui::Stroke::new(
                        1.0_f32,
                        if selected { colors.accent } else { colors.line },
                    ))
                    .min_size(egui::vec2(94., 32.));
                if ui.add(button).clicked() && !selected {
                    self.choose(id);
                    changed = true;
                }
            }
        });
        changed
    }

    fn registration_fields(
        &mut self,
        ui: &mut egui::Ui,
        sv: bool,
        demo: bool,
        saved: Option<&String>,
        notice: &mut String,
    ) {
        let tr = |en, sw| t(sv, en, sw);
        let microsoft = self.provider == MICROSOFT;
        if mailwiz_signin::configured(microsoft) && self.client_id.is_empty() {
            ui.small(tr(
                "MailWiz will open your browser with its built-in registration.",
                "MailWiz öppnar webbläsaren med den inbyggda registreringen.",
            ));
            return;
        }

        ui.label(if microsoft {
            tr(
                "Microsoft sign-in requires a desktop app ID. Import a manifest or paste the ID.",
                "Microsoft-inloggning kräver ett app-ID. Importera ett manifest eller klistra in ID:t.",
            )
        } else {
            tr(
                "Import your Google Desktop app file to set up browser sign-in.",
                "Importera registreringen för Googles skrivbordsapp för att logga in i webbläsaren.",
            )
        });
        ui.horizontal_wrapped(|ui| {
            let import = if microsoft {
                tr("Import Entra manifest", "Importera Entra-manifest")
            } else {
                tr("Import Google Desktop JSON", "Importera Google Desktop-JSON")
            };
            if ui.add_enabled(!demo, Button::secondary(Icon::Folder, import)).clicked() && !demo {
                self.clear_credentials();
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter("JSON", &["json"])
                    .pick_file()
                {
                    let result = if microsoft {
                        mailwiz_signin::read_microsoft_desktop(&path).map(|id|(id,Secret::default()))
                    } else {
                        mailwiz_signin::read_google_desktop(&path)
                    };
                    *notice = match self.apply_import(result) {
                        Ok(()) => tr(
                            "Registration loaded. Check the client ID before continuing.",
                            "Registreringen har lästs in. Kontrollera klient-ID:t innan du fortsätter.",
                        ).into(),
                        Err(_) if sv && microsoft => "Välj ett giltigt Entra-manifest för en skrivbordsapp.".into(),
                        Err(_) if sv => "Välj en giltig JSON-fil för en skrivbordsapp från Google Cloud.".into(),
                        Err(e) => e,
                    };
                }
            }
            ui.hyperlink_to(
                tr("Setup guide", "Installationsguide"),
                if microsoft {
                    "https://github.com/BatchRouter/MailWiz/blob/main/docs/providers.md#outlookcom-and-microsoft-365"
                } else {
                    "https://github.com/BatchRouter/MailWiz/blob/main/docs/providers.md#gmail-and-google-workspace"
                },
            );
        });
        if microsoft {
            self.client_id_field(ui, sv, notice);
        } else {
            let details = ui.collapsing(
                tr(
                    "Enter client details manually",
                    "Ange klientuppgifter manuellt",
                ),
                |ui| {
                    self.client_id_field(ui, sv, notice);
                    field(
                        ui,
                        tr(
                            "Desktop client secret, if issued",
                            "Klienthemlighet om en sådan finns",
                        ),
                        &mut self.client_secret,
                        true,
                    );
                },
            );
            if details.body_returned.is_none() && !self.client_id.trim().is_empty() {
                ui.add(
                    egui::Label::new(format!(
                        "{} · {}",
                        tr("Client ID", "Klient-ID"),
                        self.client_id.trim()
                    ))
                    .wrap()
                    .selectable(true),
                );
                ui.small(if self.client_secret.is_empty() {
                    tr(
                        "Import the JSON again if Google issued a desktop secret.",
                        "Importera JSON-filen igen om Google har gett dig en klienthemlighet.",
                    )
                } else {
                    tr(
                        "Desktop secret entered for this attempt.",
                        "Klienthemligheten har angetts för detta försök.",
                    )
                });
            }
        }
        let id = self.client_id.trim();
        if !id.is_empty() {
            ui.small(if !mailwiz_signin::valid_id(microsoft, id) {
                if microsoft {
                    tr(
                        "Check the ID. Expected 36 characters including four hyphens.",
                        "Kontrollera ID:t. Det ska ha 36 tecken inklusive fyra bindestreck.",
                    )
                } else {
                    tr(
                        "Use a client ID ending in .apps.googleusercontent.com.",
                        "Ange ett klient-ID som slutar på .apps.googleusercontent.com.",
                    )
                }
            } else if saved.is_some_and(|s| s == id) {
                tr(
                    "Using this account’s saved client ID.",
                    "Kontots sparade klient-ID används.",
                )
            } else {
                tr(
                    "MailWiz remembers this public ID after you connect.",
                    "MailWiz sparar det offentliga ID:t efter anslutningen.",
                )
            });
        }
    }

    fn client_id_field(&mut self, ui: &mut egui::Ui, sv: bool, notice: &mut String) {
        if field(
            ui,
            t(sv, "Application (client) ID", "Program-ID (klient-ID)"),
            &mut self.client_id,
            false,
        ) {
            self.clear_credentials();
            notice.clear();
        }
    }

    fn fields(
        &mut self,
        ui: &mut egui::Ui,
        sv: bool,
        demo: bool,
        saved: Option<&String>,
        notice: &mut String,
    ) {
        let tr = |en, sw| t(sv, en, sw);
        if self.provider == GOOGLE {
            ui.horizontal_wrapped(|ui| {
                for (browser, text, icon) in [
                    (false, tr("App password", "Applösenord"), Icon::Lock),
                    (
                        true,
                        tr("Sign in with Google", "Logga in med Google"),
                        Icon::Network,
                    ),
                ] {
                    if ui
                        .add(Button::tab(self.browser == browser, icon, text))
                        .clicked()
                        && self.browser != browser
                    {
                        self.clear_credentials();
                        self.browser = browser;
                    }
                }
            });
        }
        if self.provider == CUSTOM {
            if field(
                ui,
                tr(
                    "Username (defaults to your email)",
                    "Användarnamn (annars e-postadressen)",
                ),
                &mut self.account.username,
                false,
            ) {
                self.clear_credentials();
            }
            let mut changed = false;
            ui.columns(2, |cols| {
                changed |= field(
                    &mut cols[0],
                    tr("Incoming · IMAP", "Inkommande · IMAP"),
                    &mut self.account.imap_host,
                    false,
                );
                changed |= field(
                    &mut cols[1],
                    tr("Outgoing · SMTP", "Utgående · SMTP"),
                    &mut self.account.smtp_host,
                    false,
                );
                cols[0].horizontal(|ui| {
                    ui.label("TLS");
                    changed |= ui
                        .add(egui::DragValue::new(&mut self.account.imap_port).range(1..=65535))
                        .changed();
                });
                cols[1].horizontal_wrapped(|ui| {
                    changed |= ui
                        .selectable_value(&mut self.account.smtp_port, 465, "465 TLS")
                        .changed();
                    changed |= ui
                        .selectable_value(&mut self.account.smtp_port, 587, "587 STARTTLS")
                        .changed();
                });
            });
            if changed {
                self.clear_credentials()
            }
        }
        if self.browser_login() {
            self.registration_fields(ui, sv, demo, saved, notice);
            wiz_ui::checkbox(
                ui,
                &mut self.renew,
                tr(
                    "Stay signed in this session",
                    "Förbli inloggad under sessionen",
                ),
            );
            ui.small(if self.renew {
                tr(
                    "Allows offline access to renew sign-in during mail checks and sends. By default, sign-out or exit clears it.",
                    "Tillåter offlineåtkomst för förnyelse när du hämtar eller skickar e-post. Som standard rensas uppgifterna när du loggar ut eller stänger appen.",
                )
            } else {
                tr(
                    "Choose the same address in your browser. Closing MailWiz signs you out.",
                    "Välj samma adress i webbläsaren. Du loggas ut när MailWiz stängs.",
                )
            });
        } else {
            if self.provider == GOOGLE {
                ui.label(tr(
                    "Turn on 2-Step Verification, then paste the 16-character app password from Google.",
                    "Aktivera tvåstegsverifiering och klistra in ditt applösenord på 16 tecken från Google.",
                ));
                ui.horizontal_wrapped(|ui| {
                    ui.hyperlink_to(
                        tr("Create app password", "Skapa applösenord"),
                        "https://myaccount.google.com/apppasswords",
                    );
                    ui.hyperlink_to(
                        tr("Missing this option?", "Saknas alternativet?"),
                        "https://support.google.com/accounts/answer/185833",
                    );
                });
            }
            field(
                ui,
                tr("App password", "Applösenord"),
                &mut self.secret,
                true,
            );
            let help = match self.provider {
                ICLOUD => Some("https://support.apple.com/102654"),
                YAHOO => Some("https://help.yahoo.com/kb/SLN15241.html"),
                FASTMAIL => {
                    Some("https://www.fastmail.help/hc/en-us/articles/360058752854-App-passwords")
                }
                _ => None,
            };
            if let Some(url) = help {
                ui.hyperlink_to(
                    tr("How to get an app password", "Så skapar du ett applösenord"),
                    url,
                );
            }
            ui.small(tr("Use an app password from your provider. MailWiz keeps it in memory for this session.","Använd ett applösenord från din leverantör. MailWiz behåller det i minnet under sessionen."));
        }
        if self.provider != CUSTOM {
            let a = preset(self.provider, self.account.email.trim(), self.browser);
            ui.collapsing(tr("Server details", "Serveruppgifter"), |ui| {
                ui.small(format!("{} · 993 TLS", a.imap_host));
                let security = if a.smtp_port == 587 {
                    "STARTTLS"
                } else {
                    "TLS"
                };
                ui.small(format!("{} · {} {security}", a.smtp_host, a.smtp_port));
            });
        }
    }
}

// Defer mutations until the account list has finished rendering. Even a
// successful confirmation must pass the credential store checks again.
enum SavedAction {
    Review(Login),
    Authorize(Login),
    Resume(usize),
    Remember(usize),
    RemoveAccess(usize),
    SignOut(usize),
    Forget(usize),
}

fn remember_prompt(ui: &mut egui::Ui, sv: bool) -> (bool, bool) {
    let tr = |en, sw| t(sv, en, sw);
    ui.label(tr(
        "Save this sign-in in Windows Credential Manager? Other apps running as this Windows user may read it.",
        "Spara inloggningen i Windows Autentiseringshanteraren? Andra appar som körs som den här Windows-användaren kan läsa den.",
    ));
    ui.label(tr(
        "It stays saved until you sign out or remove it. Choose when to connect each time you open MailWiz.",
        "Den sparas tills du loggar ut eller tar bort den. Du väljer när du ansluter varje gång du öppnar MailWiz.",
    ));
    let mut remember = false;
    let mut cancel = false;
    ui.horizontal_wrapped(|ui| {
        remember = ui
            .add(Button::primary(
                Icon::Lock,
                tr("Save sign-in", "Spara inloggning"),
            ))
            .clicked();
        cancel = ui
            .add(Button::quiet(Icon::Close, tr("Cancel", "Avbryt")))
            .clicked();
    });
    (remember, cancel)
}

impl Desk {
    fn connect_mailbox(&mut self, ctx: &egui::Context) {
        if self.demo || self.job.is_some() {
            return;
        }
        let (account, password, google_secret) = match self.login.submit() {
            Ok(data) => data,
            Err(e) => {
                self.notice = e;
                return;
            }
        };
        let microsoft = self.login.provider == MICROSOFT;
        let renew = std::mem::take(&mut self.login.renew);
        let client_id = if account.oauth && !mailwiz_signin::configured(microsoft) {
            self.login.client_id.trim().to_owned()
        } else {
            String::new()
        };
        let name = if account.oauth {
            t(
                self.p.appearance.sv,
                "Finish sign-in in your browser within 3 minutes…",
                "Logga in i webbläsaren inom 3 minuter…",
            )
        } else {
            t(self.p.appearance.sv, "Connecting…", "Ansluter…")
        };
        self.notice.clear();
        self.job = Some(Job::sign_in(ctx, name, move || {
            let secret = if account.oauth {
                Session::authorize(microsoft, &account.email, &client_id, &google_secret, renew)?
            } else {
                Session::password(password)
            };
            jobs::connect(account, secret, client_id)
        }));
    }

    fn saved_accounts(&mut self, ui: &mut egui::Ui, sv: bool) {
        let tr = |en, sw| t(sv, en, sw);
        let mut action = None;
        if !self.p.accounts.is_empty() && self.login.in_progress() {
            ui.horizontal_wrapped(|ui| {
                ui.small(tr(
                    "Finish or clear the form before switching accounts.",
                    "Slutför eller rensa formuläret innan du byter konto.",
                ));
                if ui
                    .add(Button::quiet(
                        Icon::Close,
                        tr("Clear form", "Rensa formulär"),
                    ))
                    .clicked()
                {
                    self.login = Login::default();
                    self.confirm = Confirm::None;
                    self.notice.clear();
                }
            });
        }
        let editing = self.login.in_progress();
        for (index, a) in self.p.accounts.iter().enumerate() {
            let connected = self.sessions.contains_key(&a.email);
            let remembered = self.has_saved_access(a);
            let offer = connected && !remembered && self.can_remember(a);
            ui.push_id(index, |ui| {
                settings_card(ui, &a.email, Some(&a.imap_host), |ui| {
                    if self.confirm == Confirm::Remove(index) {
                        ui.label(if remembered {
                            tr(
                                "Forget this account and remove its saved sign-in? Downloaded messages will stay on this device.",
                                "Glöm kontot och ta bort den sparade inloggningen? Hämtade meddelanden finns kvar på enheten.",
                            )
                        } else {
                            tr(
                                "Forget these server settings? Downloaded messages will stay on this device.",
                                "Glöm serverinställningarna? Hämtade meddelanden finns kvar på enheten.",
                            )
                        });
                        ui.horizontal_wrapped(|ui| {
                            if ui.add(Button::secondary(Icon::Trash, tr("Forget account", "Glöm konto"))).clicked() {
                                action = Some(SavedAction::Forget(index))
                            }
                            if ui.add(Button::quiet(Icon::Close, tr("Cancel", "Avbryt"))).clicked() {
                                self.confirm = Confirm::None
                            }
                        });
                        return;
                    }
                    if self.confirm == Confirm::Remember(index) && offer {
                        let (save,cancel)=remember_prompt(ui,sv);
                        if save {
                            action=Some(SavedAction::Remember(index));
                        } else if cancel {
                            self.confirm=Confirm::None;
                        }
                        return;
                    }
                    ui.horizontal_wrapped(|ui| {
                        if connected && ui.add(Button::secondary(Icon::Lock, tr("Sign out", "Logga ut"))).clicked() {
                            action=Some(SavedAction::SignOut(index));
                        }
                        let stored = self.p.client_ids.get(&a.email);
                        let mut login = Login::reconnect(a);
                        login.restore_id(stored);
                        let quick = !connected && !remembered && login.quick_sign_in(stored);
                        let label = if quick || !connected && remembered {
                            tr("Sign-in options", "Inloggningsalternativ")
                        } else {
                            tr("Reconnect", "Anslut igen")
                        };
                        if !connected && remembered && ui.add_enabled(!self.demo && !editing, Button::primary(Icon::Lock,tr("Connect saved account","Anslut sparat konto"))).clicked() {
                            action=Some(SavedAction::Resume(index));
                        } else if quick && ui.add_enabled(!self.demo && !editing,Button::primary(Icon::Lock,login.action(sv))).clicked() {
                            action=Some(SavedAction::Authorize(login));
                        } else if ui.add_enabled(!editing,Button::secondary(Icon::Refresh,label)).clicked() {
                            action=Some(SavedAction::Review(login));
                        }
                        if offer && ui.add(Button::secondary(Icon::Lock,tr("Remember on this PC…","Kom ihåg på den här datorn…"))).clicked() {
                            self.confirm=Confirm::Remember(index);
                        }
                        if remembered && ui.add(Button::quiet(Icon::Trash,tr("Remove saved sign-in","Ta bort sparad inloggning"))).clicked() {
                            action=Some(SavedAction::RemoveAccess(index));
                        }
                        if ui.add(Button::quiet(Icon::Trash,tr("Forget","Glöm"))).clicked() {
                            self.confirm=Confirm::Remove(index);
                        }
                    });
                });
            });
        }
        let Some(action) = action else { return };
        if let SavedAction::Remember(index) = action {
            if !self.demo && self.confirm == Confirm::Remember(index) {
                self.remember_access(index);
            }
            return;
        }
        self.confirm = Confirm::None;
        match action {
            SavedAction::Review(login) if !editing => {
                self.login = login;
                self.notice.clear();
                ui.scroll_to_cursor(Some(egui::Align::Min));
            }
            SavedAction::Authorize(login) if !editing && !self.demo => {
                self.login = login;
                self.connect_mailbox(ui.ctx());
            }
            SavedAction::Resume(index) if !editing && !self.demo => {
                self.resume_access(ui.ctx(), index)
            }
            SavedAction::RemoveAccess(index) => {
                self.remove_access(index);
            }
            SavedAction::SignOut(index) => self.sign_out(index),
            SavedAction::Forget(index) => self.forget(index),
            _ => {}
        }
    }

    fn disconnect(&mut self, index: usize) -> bool {
        let Some(a) = self.p.accounts.get(index) else {
            return false;
        };
        // Stop local access even when Windows cannot delete a vault entry.
        // Leave the reference visible for cleanup and keep the error notice.
        self.sessions.remove(&a.email);
        self.sync_state.forget(&a.email);
        self.login.clear_for(&a.email);
        self.confirm = Confirm::None;
        self.remove_access(index)
    }

    pub(super) fn sign_out(&mut self, index: usize) {
        if !self.disconnect(index) {
            return;
        }
        self.notice = t(
            self.p.appearance.sv,
            "Signed out. Local messages are available.",
            "Utloggad. Lokala meddelanden finns kvar.",
        )
        .into();
    }

    pub(super) fn forget(&mut self, index: usize) {
        if !self.disconnect(index) {
            return;
        }
        let removed = self.p.accounts.remove(index);
        self.p.client_ids.remove(&removed.email);
        self.p.signature_by_sender.remove(&removed.email);
        if self.account.as_ref() == Some(&removed.email) {
            self.account = None
        }
        if self.p.draft.from == removed.email
            && self.p.submission == crate::submission::Submission::Editing
        {
            self.p.draft.from.clear()
        }
        self.notice = t(
            self.p.appearance.sv,
            "Account forgotten. Local messages remain.",
            "Kontot har glömts. Lokala meddelanden finns kvar.",
        )
        .into();
        self.dirty();
    }

    pub(super) fn accounts(&mut self, root: &mut egui::Ui) {
        let sv = self.p.appearance.sv;
        let tr = |en, sw| t(sv, en, sw);
        egui::CentralPanel::default().show_inside(root, |ui| {
            egui::ScrollArea::vertical()
                .id_salt("mailwiz accounts")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let width = ui.available_width().min(650.);
                    ui.add_space(16.);
                    ui.horizontal(|ui| {
                        ui.add_space(((ui.available_width() - width) / 2.).max(0.));
                        ui.vertical(|ui| {
                            ui.set_width(width);
                            ui.spacing_mut().item_spacing.y = 9.;
                            ui.label(
                                wiz_ui::fonts::weight(ui.ctx(), tr("Accounts", "Konton"), 680.)
                                    .size(23.),
                            );
                            if self.demo {
                                ui.label(tr(
                                    "Demo mode · Explore setup with sample details only.",
                                    "Demoläge · Prova inställningarna med exempeluppgifter.",
                                ));
                            }
                            ui.add_enabled_ui(self.job.is_none(), |ui| {
                                self.saved_accounts(ui, sv);
                                settings_card(
                                    ui,
                                    if self
                                        .p
                                        .accounts
                                        .iter()
                                        .any(|a| a.email == self.login.account.email.trim())
                                    {
                                        tr("Reconnect", "Anslut igen")
                                    } else {
                                        tr("Add an account", "Lägg till ett konto")
                                    },
                                    None,
                                    |ui| {
                                        if self.login.address_and_provider(ui, sv) {
                                            self.confirm = Confirm::None;
                                            self.notice.clear();
                                        }
                                        if self.login.provider != 0 {
                                            ui.add_space(6.);
                                            let saved = self
                                                .p
                                                .client_ids
                                                .get(self.login.account.email.trim());
                                            self.login.fields(
                                                ui,
                                                sv,
                                                self.demo,
                                                saved,
                                                &mut self.notice,
                                            );
                                            ui.add_space(5.);
                                            let ready = !self.login.browser_login()
                                                || self.login.registration_ready();
                                            ui.horizontal_wrapped(|ui| {
                                                if ui
                                                    .add_enabled(
                                                        !self.demo && self.job.is_none() && ready,
                                                        Button::primary(
                                                            Icon::Lock,
                                                            self.login.action(sv),
                                                        ),
                                                    )
                                                    .clicked()
                                                {
                                                    self.connect_mailbox(ui.ctx());
                                                }
                                                if self.p.accounts.is_empty()
                                                    && ui
                                                        .add(Button::quiet(
                                                            Icon::Close,
                                                            tr("Clear form", "Rensa formulär"),
                                                        ))
                                                        .clicked()
                                                {
                                                    self.login = Login::default();
                                                    self.notice.clear();
                                                }
                                            });
                                        }
                                    },
                                );
                                self.inbox_schedule(ui, sv);
                            });
                        });
                    });
                });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup(provider: usize) -> Login {
        let mut login = Login::default();
        login.choose(provider);
        login.browser = matches!(provider, GOOGLE | MICROSOFT);
        login.account.email = "sample@example.invalid".into();
        login.secret = Zeroizing::new("temporary".to_owned());
        login
    }

    #[test]
    fn invalid_sender_and_outgoing_host_fail_before_credentials_leave_the_form() {
        let mut login = setup(CUSTOM);
        login.account.imap_host = "imap.example.invalid".into();
        login.account.smtp_host = "https://smtp.example.invalid".into();
        assert!(login.submit().is_err());
        assert!(login.secret.is_empty());
        login.account.smtp_host = "smtp.example.invalid".into();
        for invalid in [
            "\ruser@example.invalid",
            "user\u{202e}@example.invalid",
            "user@invalid..domain",
        ] {
            login.account.email = invalid.into();
            assert!(login.ready_account_with_password("fake").is_err());
        }
    }

    #[test]
    fn provider_presets_select_the_documented_tls_hosts() {
        for (provider, imap, smtp, port, oauth) in [
            (GOOGLE, "imap.gmail.com", "smtp.gmail.com", 465, true),
            (
                MICROSOFT,
                "outlook.office365.com",
                "smtp.office365.com",
                587,
                true,
            ),
            (ICLOUD, "imap.mail.me.com", "smtp.mail.me.com", 587, false),
            (
                YAHOO,
                "imap.mail.yahoo.com",
                "smtp.mail.yahoo.com",
                465,
                false,
            ),
            (
                FASTMAIL,
                "imap.fastmail.com",
                "smtp.fastmail.com",
                465,
                false,
            ),
        ] {
            let form = setup(provider);
            let a = form.ready_account_with_password(&form.secret).unwrap();
            assert_eq!(a.imap_host, imap);
            assert_eq!(a.imap_port, 993);
            assert_eq!(a.smtp_host, smtp);
            assert_eq!(a.smtp_port, port);
            assert_eq!(a.oauth, oauth);
            assert_eq!(saved_provider(&a), provider);
            let restored = Login::reconnect(&a);
            assert_eq!(restored.provider, provider);
            assert_eq!(restored.browser, oauth);
            assert!(restored.secret.is_empty() && restored.client_secret.is_empty());
        }
        let personal = preset(MICROSOFT, "sample@Outlook.com", true);
        assert_eq!(personal.smtp_host, "smtp-mail.outlook.com");
    }

    #[test]
    fn browser_sessions_cannot_use_edited_or_unrecognized_servers() {
        for provider in [GOOGLE, MICROSOFT] {
            let mut login = setup(provider);
            login.account.imap_host = "incoming.example.invalid".into();
            login.account.smtp_host = "outgoing.example.invalid".into();
            login.account.smtp_port = 999;
            login.account.username = "other".into();
            let a = login.ready_account_with_password(&login.secret).unwrap();
            assert!(a.oauth && a.username.is_empty());
            assert_eq!(saved_provider(&a), provider);
            let mut altered = a;
            altered.smtp_host = "outgoing.example.invalid".into();
            let reconnect = Login::reconnect(&altered);
            assert_eq!(reconnect.provider, CUSTOM);
            assert!(!reconnect.browser && !reconnect.account.oauth);
            assert!(
                reconnect
                    .ready_account_with_password(&reconnect.secret)
                    .is_err()
            );
        }
    }

    #[test]
    fn provider_changes_keep_the_address_and_clear_all_credential_inputs() {
        let mut form = setup(GOOGLE);
        form.client_id = "example.apps.googleusercontent.com".into();
        form.client_secret = Zeroizing::new("example".to_owned());
        form.choose(CUSTOM);
        assert_eq!(form.account.email, "sample@example.invalid");
        assert!(
            form.secret.is_empty() && form.client_secret.is_empty() && form.client_id.is_empty()
        );
        assert!(!form.browser);
        form.account.email = "first@example.invalid".into();
        assert!(form.ready_account_with_password(&form.secret).is_err());
        form.account.imap_host = "imap.example.invalid".into();
        form.account.smtp_host = "smtp.example.invalid".into();
        form.account.oauth = true;
        form.browser = true;
        form.secret = Zeroizing::new("example".to_owned());
        assert!(
            !form
                .ready_account_with_password(&form.secret)
                .unwrap()
                .oauth
        );
        form.account.smtp_port = 25;
        assert!(form.ready_account_with_password(&form.secret).is_err());
        form.clear_credentials();
        assert!(form.secret.is_empty());
    }

    #[test]
    fn google_password_and_oauth_modes_use_the_same_destinations() {
        let mut login = setup(GOOGLE);
        let browser = login.ready_account_with_password(&login.secret).unwrap();
        login.browser = false;
        let password = login.ready_account_with_password(&login.secret).unwrap();
        assert!(!password.oauth && browser.oauth);
        assert_eq!(browser.imap_host, password.imap_host);
        assert_eq!(browser.smtp_host, password.smtp_host);
        login.clear_credentials();
        assert!(login.ready_account_with_password(&login.secret).is_err());
        login.account.email = "header\r\ncc:x@invalid".into();
        login.browser = true;
        assert!(login.ready_account_with_password(&login.secret).is_err());
    }

    #[test]
    fn default_sign_in_follows_the_desktop_registration() {
        let mut form = Login::default();
        form.choose(GOOGLE);
        assert_eq!(form.browser, mailwiz_signin::configured(false));
        form.choose(MICROSOFT);
        assert!(form.browser);
        form.choose(ICLOUD);
        assert!(!form.browser);
    }

    #[test]
    fn browser_validation_preserves_public_fields_and_consumes_secrets() {
        for (provider, id) in [
            (GOOGLE, "12345-demo.apps.googleusercontent.com"),
            (MICROSOFT, "12345678-9123-4567-89ab-cd0123456789"),
        ] {
            let mut form = setup(provider);
            let original = form.account.email.clone();
            for malformed in ["", "bad-id"] {
                if malformed.is_empty() && mailwiz_signin::configured(provider == MICROSOFT) {
                    continue;
                }
                form.client_id = malformed.into();
                form.client_secret = Zeroizing::new("temporary".to_owned());
                assert!(form.submit().is_err());
                assert_eq!(form.account.email, original);
                assert_eq!(form.client_id, malformed);
                assert!(form.client_secret.is_empty() && form.secret.is_empty());
            }
            form.client_id = id.into();
            form.client_secret = Zeroizing::new("example".to_owned());
            let (account, secret, google_secret) = form.submit().unwrap();
            assert!(account.oauth && secret.is_empty());
            assert_eq!(google_secret.is_empty(), provider == MICROSOFT);
            assert!(form.client_secret.is_empty() && form.secret.is_empty());
            assert_eq!(form.account.email, original);
            assert_eq!(form.client_id, id);
        }
    }

    #[test]
    fn gmail_app_password_ignores_group_spaces_and_keeps_address_for_retry() {
        let mut form = setup(GOOGLE);
        form.browser = false;
        form.secret = Zeroizing::new("abcd efgh ijkl mnop".to_owned());
        let (account, password, secret) = form.submit().unwrap();
        assert_eq!(&*password, "abcdefghijklmnop");
        assert!(!account.oauth && secret.is_empty() && form.secret.is_empty());
        assert_eq!(form.account.email, account.email);
        form.secret = Zeroizing::new("    ".to_owned());
        assert!(form.submit().is_err());
        assert!(form.secret.is_empty());
        assert_eq!(form.account.email, account.email);
    }

    #[test]
    fn exact_domains_suggest_a_provider_locally() {
        for (domain, id) in [
            ("Gmail.COM", GOOGLE),
            ("googlemail.com", GOOGLE),
            ("outlook.com", MICROSOFT),
            ("hotmail.se", MICROSOFT),
            ("icloud.com", ICLOUD),
            ("Yahoo.com", YAHOO),
            ("fastmail.com", FASTMAIL),
        ] {
            let mut login = Login::default();
            login.account.email = format!("user+alias@{domain}");
            login.address_changed(0);
            assert_eq!(login.provider, id);
            assert_eq!(login.account.email, format!("user+alias@{domain}"));
            assert!(login.account.imap_host.is_empty() && login.account.smtp_host.is_empty());
            assert!(login.secret.is_empty() && login.client_secret.is_empty());
        }
        for email in [
            "",
            "john@",
            "@gmail.com",
            "user@corp.gmail.com",
            "user@gmail.com.invalid",
            "user@outlook.example",
            "user@@yahoo.com",
            "user@icloud.com.",
            "user
@gmail.com",
            "user@googleusercontent.com",
        ] {
            assert_eq!(suggested_provider(email), 0);
        }
    }

    #[test]
    fn changing_the_address_resets_sign_in_and_preserves_a_manual_override() {
        let mut login = setup(GOOGLE);
        login.account.email = "sample@outlook.com".into();
        login.client_id = "example.apps.googleusercontent.com".into();
        login.client_secret = Secret::new("temporary".to_owned());
        login.address_changed(GOOGLE);
        assert_eq!(login.provider, MICROSOFT);
        assert!(
            login.secret.is_empty() && login.client_id.is_empty() && login.client_secret.is_empty()
        );
        login.choose(CUSTOM);
        login.account.imap_host = "imap.example.invalid".into();
        login.secret = Secret::new("temporary".to_owned());
        login.account.email = "second@outlook.com".into();
        login.address_changed(MICROSOFT);
        assert_eq!(login.provider, CUSTOM);
        assert_eq!(login.account.imap_host, "imap.example.invalid");
        assert!(login.secret.is_empty());
        login.choose(YAHOO);
        assert_eq!(login.account.email, "second@outlook.com");
        assert!(login.account.imap_host.is_empty());
    }

    #[test]
    fn restore_only_recognized_oauth_profiles_without_a_bundled_registration() {
        for (provider, id) in [
            (GOOGLE, "12345-demo.apps.googleusercontent.com"),
            (MICROSOFT, "12345678-9123-4567-89ab-cd0123456789"),
        ] {
            let id = id.to_owned();
            let account = preset(provider, "demo@example.invalid", true);
            let mut login = Login::reconnect(&account);
            login.restore_id(Some(&id));
            if mailwiz_signin::configured(provider == MICROSOFT) {
                assert!(login.client_id.is_empty());
            } else {
                assert_eq!(login.client_id, id);
            }
            assert!(login.secret.is_empty() && login.client_secret.is_empty());
            let mut altered = account;
            altered.imap_host = "imap.example.invalid".into();
            let mut custom = Login::reconnect(&altered);
            custom.restore_id(Some(&id));
            assert!(custom.client_id.is_empty() && !custom.browser);
            let mut unrelated = Login::reconnect(&preset(provider, "demo@example.invalid", true));
            unrelated.restore_id(Some(&"invalid".to_owned()));
            assert!(unrelated.client_id.is_empty());
        }
        let mut password = Login::reconnect(&preset(GOOGLE, "sample@gmail.com", false));
        password.restore_id(Some(&"12345-test.apps.googleusercontent.com".to_owned()));
        assert!(password.client_id.is_empty());
    }

    #[test]
    fn imported_client_credentials_cannot_survive_a_failed_import_or_switch() {
        let mut login = setup(GOOGLE);
        let id = "12345-demo.apps.googleusercontent.com".to_owned();
        login
            .apply_import(Ok((id.clone(), Secret::new("synthetic".into()))))
            .unwrap();
        assert_eq!(login.client_id, id);
        assert_eq!(&*login.client_secret, "synthetic");
        assert!(login.secret.is_empty());
        assert!(login.apply_import(Err("invalid".into())).is_err());
        assert!(login.secret.is_empty() && login.client_secret.is_empty());
        login.choose(MICROSOFT);
        assert!(
            login
                .apply_import(Ok((id, Secret::new("synthetic".into()))))
                .is_err()
        );
        assert!(login.client_id.is_empty() && login.client_secret.is_empty());
    }

    const ENTRA_ID: &str = "12345678-9123-4567-89ab-cd0123456789";
    const GOOGLE_ID: &str = "12345-demo.apps.googleusercontent.com";

    #[test]
    fn imports_require_the_selected_provider_and_clear_previous_registration_on_failure() {
        let mut login = setup(MICROSOFT);
        login.client_secret = Secret::new("temporary".into());
        login.renew = true;
        login
            .apply_import(Ok((ENTRA_ID.into(), Secret::default())))
            .unwrap();
        assert_eq!(login.client_id, ENTRA_ID);
        assert!(login.registration_ready() && !login.renew);
        assert!(login.secret.is_empty() && login.client_secret.is_empty());
        assert_eq!(login.account.email, "sample@example.invalid");
        for bad in [
            Err("invalid registration".into()),
            Ok((
                "00000000-0000-0000-0000-000000000000".into(),
                Secret::default(),
            )),
            Ok((GOOGLE_ID.into(), Secret::default())),
            Ok((ENTRA_ID.into(), Secret::new("unexpected".into()))),
        ] {
            login.client_id = ENTRA_ID.into();
            login.renew = true;
            assert!(login.apply_import(bad).is_err());
            assert!(login.client_id.is_empty() && login.client_secret.is_empty() && !login.renew);
        }
        let mut google = setup(GOOGLE);
        assert!(
            google
                .apply_import(Ok((ENTRA_ID.into(), Secret::default())))
                .is_err()
        );
        assert!(google.client_id.is_empty() && google.secret.is_empty());
    }

    #[test]
    fn direct_sign_in_requires_an_unchanged_browser_destination_and_registration() {
        for (provider, id) in [(MICROSOFT, ENTRA_ID), (GOOGLE, GOOGLE_ID)] {
            let microsoft = provider == MICROSOFT;
            let stored = id.to_owned();
            let account = preset(provider, "sample@example.invalid", true);
            let mut login = Login::reconnect(&account);
            assert_eq!(
                login.quick_sign_in(None),
                if microsoft {
                    mailwiz_signin::configured(true)
                } else {
                    mailwiz_signin::google_secret_configured()
                }
            );
            login.restore_id(Some(&stored));
            assert_eq!(
                login.quick_sign_in(Some(&stored)),
                microsoft && !mailwiz_signin::configured(true)
            );
            assert!(!login.quick_sign_in(Some(&String::from("bad-id"))));
            assert!(!login.quick_sign_in(Some(&format!(" {id}"))));
            login.account.smtp_host = "elsewhere.example.invalid".into();
            assert!(!login.quick_sign_in(Some(&stored)) && !login.quick_sign_in(None));
            for address in ["x@example.invalid\r\n", "bad address", " x@example.invalid"] {
                let mut form = Login::reconnect(&preset(provider, address, true));
                form.restore_id(Some(&stored));
                assert!(!form.quick_sign_in(Some(&stored)) && !form.quick_sign_in(None));
            }
        }
        assert!(
            !Login::reconnect(&preset(GOOGLE, "sample@example.invalid", false)).quick_sign_in(None)
        );
    }

    #[test]
    fn signed_out_or_forgotten_mailbox_does_not_replace_an_unrelated_setup() {
        let mut login = setup(GOOGLE);
        login.client_id = GOOGLE_ID.into();
        login.client_secret = Secret::new("temporary".into());
        login.clear_for("different@example.invalid");
        assert!(login.in_progress());
        assert_eq!(login.client_id, GOOGLE_ID);
        assert!(!login.secret.is_empty() && !login.client_secret.is_empty());
        login.clear_for("sample@example.invalid");
        assert!(!login.in_progress());
        assert!(
            login.secret.is_empty() && login.client_id.is_empty() && login.client_secret.is_empty()
        );
    }

    #[test]
    fn remembering_requires_explicit_consent_in_both_languages() {
        for sv in [true, false] {
            let context = egui::Context::default();
            wiz_ui::configure_product_local(&context, wiz_ui::Product::ShellWiz);
            let mut action = None;
            let frame = context.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(340., 480.),
                    )),
                    ..Default::default()
                },
                |root| {
                    egui::CentralPanel::default().show_inside(root, |ui| {
                        action = Some(remember_prompt(ui, sv));
                    });
                },
            );
            assert_eq!(action, Some((false, false)));
            let labels = frame
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::Shape::Text(txt) => {
                        assert!(txt.visual_bounding_rect().right() <= 341.);
                        Some(txt.galley.text())
                    }
                    _ => None,
                })
                .collect::<Vec<_>>();
            assert!(labels.contains(&t(sv, "Save sign-in", "Spara inloggning")));
            assert!(labels.contains(&t(sv, "Cancel", "Avbryt")));
            assert!(
                labels
                    .iter()
                    .any(|label| label.contains(t(sv, "Other apps", "Andra appar")))
            );
            assert!(labels.iter().any(|label| label.contains(t(
                sv,
                "sign out or remove",
                "loggar ut eller tar bort"
            ))));
        }
    }

    #[test]
    fn sign_out_retains_settings_and_forget_clears_only_the_editable_sender() {
        let ctx = egui::Context::default();
        for editing in [true, false] {
            let mut desk = Desk::new(&ctx, true, View::Accounts);
            let email = "sample@example.invalid";
            desk.p.accounts.push(preset(MICROSOFT, email, true));
            desk.p.client_ids.insert(email.into(), ENTRA_ID.into());
            desk.sessions.insert(
                email.into(),
                Session::password(Secret::new("temporary".into())),
            );
            desk.login = setup(MICROSOFT);
            desk.account = Some(email.into());
            desk.p.draft.from = email.into();
            desk.p.draft.body = "Keep this draft".into();
            let count = desk.p.mail.len();
            if !editing {
                desk.p.submission = crate::submission::Submission::CheckDelivery;
            }
            desk.sign_out(0);
            assert!(desk.sessions.is_empty() && !desk.login.in_progress());
            assert_eq!(desk.p.accounts.len(), 1);
            assert_eq!(desk.p.client_ids[email], ENTRA_ID);
            assert_eq!(desk.account.as_deref(), Some(email));
            assert_eq!(desk.p.draft.from, email);
            desk.confirm = Confirm::Remove(0);
            desk.forget(0);
            assert!(desk.p.accounts.is_empty() && desk.p.client_ids.is_empty());
            assert!(desk.account.is_none() && desk.sessions.is_empty());
            assert!(desk.confirm == Confirm::None && desk.dirty.is_some());
            assert_eq!(desk.p.draft.from, if editing { "" } else { email });
            assert_eq!(desk.p.draft.body, "Keep this draft");
            assert_eq!(desk.p.mail.len(), count);
        }
    }

    #[test]
    fn a_failed_removal_ends_the_session_and_preserves_the_cleanup_reference() {
        let ctx = egui::Context::default();
        let mut desk = Desk::new(&ctx, true, View::Accounts);
        let email = "sample@example.invalid";
        desk.p.accounts.push(preset(GOOGLE, email, false));
        desk.sessions.insert(
            email.into(),
            Session::password(Secret::new("temporary".into())),
        );
        // A demo cannot use Credential Manager. This dangling reference models
        // a failed removal without ever touching the current user's store.
        desk.p.vault_keys.insert(email.into(), "synthetic".into());
        desk.login = setup(GOOGLE);
        assert!(desk.path.is_none() && !desk.has_saved_access(&desk.p.accounts[0]));
        assert!(!desk.can_remember(&desk.p.accounts[0]));
        desk.sign_out(0);
        assert!(desk.sessions.is_empty() && !desk.login.in_progress());
        desk.forget(0);
        assert_eq!(desk.p.accounts.len(), 1);
        assert_eq!(desk.p.vault_keys[email], "synthetic");
        assert!(desk.sessions.is_empty() && !desk.login.in_progress());
        assert!(!desk.notice.is_empty() && desk.dirty.is_none());
    }

    #[test]
    fn first_frame_has_an_address_and_all_six_presets_without_credentials() {
        for sv in [true, false] {
            for width in [340., 650.] {
                let mut form = Login::default();
                let context = egui::Context::default();
                wiz_ui::configure_product_local(&context, wiz_ui::Product::ShellWiz);
                let frame = context.run_ui(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(width, 740.),
                        )),
                        ..Default::default()
                    },
                    |root| {
                        egui::CentralPanel::default().show_inside(root, |ui| {
                            form.address_and_provider(ui, sv);
                        });
                    },
                );
                let visible = frame
                    .shapes
                    .iter()
                    .filter_map(|s| match &s.shape {
                        egui::Shape::Text(txt) => Some(txt.galley.text()),
                        _ => None,
                    })
                    .collect::<Vec<_>>();
                assert_eq!(
                    visible.first().copied(),
                    Some(t(sv, "Email address", "E-postadress"))
                );
                for name in [
                    "Gmail",
                    "Outlook",
                    "iCloud",
                    "Yahoo",
                    "Fastmail",
                    t(sv, "Custom", "Eget"),
                ] {
                    assert!(visible.contains(&name), "{name} missing from {visible:?}");
                }
                assert_eq!(form.provider, 0);
                assert!(form.secret.is_empty() && form.client_secret.is_empty());
            }
        }
    }

    #[test]
    fn renewal_is_opt_in_for_each_mailbox_and_provider() {
        for provider in [GOOGLE, MICROSOFT] {
            let mut form = setup(provider);
            assert!(!form.renew);
            form.renew = true;
            form.account.email = "other@example.invalid".into();
            form.address_changed(0);
            assert!(!form.renew);
            form.renew = true;
            form.choose(CUSTOM);
            assert!(!form.renew);
            let saved = preset(provider, "saved@example.invalid", true);
            assert!(!Login::reconnect(&saved).renew);
        }
    }

    #[test]
    fn browser_setup_keeps_continue_visible_and_manual_google_details_folded() {
        for sv in [false, true] {
            for provider in [GOOGLE, MICROSOFT] {
                let context = egui::Context::default();
                wiz_ui::configure_product_local(&context, wiz_ui::Product::ShellWiz);
                let mut desk = Desk::new(&context, true, View::Accounts);
                desk.p.appearance.sv = sv;
                desk.login = setup(provider);
                desk.login.secret = Secret::default();
                let action = desk.login.action(sv);
                let frame = context.run_ui(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(1230., 770.),
                        )),
                        ..Default::default()
                    },
                    |root| desk.accounts(root),
                );
                let labels = frame
                    .shapes
                    .iter()
                    .filter_map(|s| match &s.shape {
                        egui::Shape::Text(txt) => {
                            Some((txt.galley.text(), txt.visual_bounding_rect().bottom()))
                        }
                        _ => None,
                    })
                    .collect::<Vec<_>>();
                let (_, bottom) = labels
                    .iter()
                    .find(|(name, _)| *name == action)
                    .unwrap_or_else(|| panic!("Missing {action} in {labels:?}"));
                // Allow space for the desktop header and status bar.
                assert!(*bottom < 680., "{action} at {bottom}");
                let present = |name: &str| labels.iter().any(|(label, _)| *label == name);
                let external = !mailwiz_signin::configured(provider == MICROSOFT);
                assert_eq!(
                    present(t(sv, "Import Entra manifest", "Importera Entra-manifest")),
                    external && provider == MICROSOFT
                );
                assert_eq!(
                    present(t(
                        sv,
                        "Import Google Desktop JSON",
                        "Importera Google Desktop-JSON"
                    )),
                    external && provider == GOOGLE
                );
                assert!(!present(t(
                    sv,
                    "Desktop client secret, if issued",
                    "Klienthemlighet om en sådan finns"
                )));
                assert!(desk.job.is_none() && desk.notice.is_empty() && !desk.login.renew);
            }
        }
    }

    #[test]
    fn passwords_stay_masked_in_both_languages() {
        for sv in [false, true] {
            for provider in [GOOGLE, MICROSOFT, ICLOUD, YAHOO, FASTMAIL, CUSTOM] {
                let mut login = setup(provider);
                login.client_secret = Zeroizing::new("hidden-value".to_owned());
                let context = egui::Context::default();
                wiz_ui::configure_product_local(&context, wiz_ui::Product::ShellWiz);
                let frame = context.run_ui(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(460., 760.),
                        )),
                        ..Default::default()
                    },
                    |root| {
                        egui::CentralPanel::default().show_inside(root, |ui| {
                            login.fields(ui, sv, true, None, &mut String::new());
                        });
                    },
                );
                assert!(!frame.shapes.is_empty());
                for shape in &frame.shapes {
                    if let egui::Shape::Text(txt) = &shape.shape {
                        let visible = txt.galley.text();
                        assert!(
                            !visible.contains("temporary") && !visible.contains("hidden-value")
                        );
                    }
                }
            }
        }
    }
}
