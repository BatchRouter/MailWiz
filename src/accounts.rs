//! Session credentials stay separate from saved addresses and server settings.
use crate::*;
use eframe::egui;
use wiz_ui::settings::settings_card;
use zeroize::Zeroizing;

const GOOGLE: usize = 1;
const MICROSOFT: usize = 2;
const ICLOUD: usize = 3;
const YAHOO: usize = 4;
const FASTMAIL: usize = 5;
const CUSTOM: usize = 6;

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

fn saved_provider(account: &Account) -> usize {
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

    fn clear_credentials(&mut self) {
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

    fn fields(&mut self, ui: &mut egui::Ui, sv: bool) {
        let tr = |en, sw| t(sv, en, sw);
        if field(
            ui,
            tr("Email address", "E-postadress"),
            &mut self.account.email,
            false,
        ) {
            self.clear_credentials();
        }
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
        if self.provider == MICROSOFT || self.provider == GOOGLE && self.browser {
            let microsoft = self.provider == MICROSOFT;
            if !mailwiz_signin::configured(microsoft) {
                if microsoft {
                    ui.label(tr(
                        "Outlook uses browser sign-in. This preview needs a desktop client ID from Microsoft Entra.",
                        "Outlook använder webbläsaren. Förhandsversionen kräver ett klient-ID för en skrivbordsapp från Microsoft Entra.",
                    ));
                    ui.hyperlink_to(
                        tr("Open Microsoft Entra", "Öppna Microsoft Entra"),
                        "https://entra.microsoft.com/",
                    );
                } else {
                    ui.label(tr(
                        "For browser sign-in, use a Google desktop client ID. You can also choose App password above.",
                        "För webbinloggning behövs ett Google-klient-ID för en skrivbordsapp. Du kan också välja Applösenord ovan.",
                    ));
                    ui.hyperlink_to(
                        tr("Open Google Cloud clients", "Öppna Google Cloud-klienter"),
                        "https://console.cloud.google.com/auth/clients",
                    );
                }
                ui.hyperlink_to(
                    tr("Registration guide", "Registreringsguide"),
                    "https://github.com/BatchRouter/MailWiz/blob/dev/docs/providers.md",
                );
                if field(
                    ui,
                    tr("Application (client) ID", "Program-ID (klient-ID)"),
                    &mut self.client_id,
                    false,
                ) {
                    self.clear_credentials();
                }
                if !microsoft {
                    field(
                        ui,
                        tr(
                            "Desktop client secret, if issued",
                            "Klienthemlighet om en sådan finns",
                        ),
                        &mut self.client_secret,
                        true,
                    );
                }
            }
            ui.small(tr("Choose this address in your browser. The session ends when the token expires or MailWiz closes.","Välj den här adressen i webbläsaren. Sessionen avslutas när token går ut eller MailWiz stängs."));
        } else {
            if self.provider == GOOGLE {
                ui.label(tr(
                    "With 2-Step Verification on, generate an app password in your Google Account. Paste the 16 characters here.",
                    "Aktivera tvåstegsverifiering och skapa ett applösenord i ditt Google-konto. Klistra in de 16 tecknen här.",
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
            ui.small(format!(
                "{} · 993 TLS      {} · {} {}",
                a.imap_host,
                a.smtp_host,
                a.smtp_port,
                if a.smtp_port == 587 {
                    "STARTTLS"
                } else {
                    "TLS"
                }
            ));
        }
    }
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
        let client_id = self.login.client_id.clone();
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
        self.job = Some(Job::start(ctx, name, move || {
            let secret = if account.oauth {
                Zeroizing::new(mailwiz_signin::authorize(
                    microsoft,
                    &account.email,
                    &client_id,
                    &google_secret,
                )?)
            } else {
                password
            };
            jobs::connect(account, secret)
        }));
    }

    fn saved_accounts(&mut self, ui: &mut egui::Ui, sv: bool) {
        let tr = |en, sw| t(sv, en, sw);
        let mut remove = None;
        for (index, a) in self.p.accounts.iter().enumerate() {
            let connected = self.sessions.contains_key(&a.email);
            ui.push_id(index,|ui|{
                settings_card(ui,&a.email,Some(&a.imap_host),|ui|{
                    if self.confirm==Confirm::Remove(index){
                        ui.label(tr("Forget these server settings? Downloaded messages will stay on this device.","Glöm serverinställningarna? Hämtade meddelanden finns kvar på enheten."));
                        ui.horizontal_wrapped(|ui|{
                            if ui.add(Button::secondary(Icon::Trash,tr("Forget account","Glöm konto"))).clicked(){remove=Some(index)}
                            if ui.add(Button::quiet(Icon::Close,tr("Cancel","Avbryt"))).clicked(){self.confirm=Confirm::None}
                        });
                    }else{
                        ui.horizontal_wrapped(|ui|{
                            if connected && ui.add(Button::secondary(Icon::Lock,tr("Sign out","Logga ut"))).clicked(){
                                self.sessions.remove(&a.email);
                                self.login=Login::default();
                                self.notice=tr("Signed out. Local messages are available.","Utloggad. Lokala meddelanden finns kvar.").into();
                            }
                            if ui.add(Button::secondary(Icon::Refresh,tr("Reconnect","Anslut igen"))).clicked(){
                                self.login=Login::reconnect(a);
                                self.confirm=Confirm::None;
                                self.notice.clear();
                            }
                            if ui.add(Button::quiet(Icon::Trash,tr("Forget","Glöm"))).clicked(){
                                self.confirm=Confirm::Remove(index);
                            }
                        });
                    }
                });
            });
        }
        if let Some(i) = remove {
            let removed = self.p.accounts.remove(i);
            self.sessions.remove(&removed.email);
            if self.account.as_ref() == Some(&removed.email) {
                self.account = None
            }
            if self.p.draft.from == removed.email
                && self.p.submission == crate::submission::Submission::Editing
            {
                self.p.draft.from.clear()
            }
            self.login = Login::default();
            self.confirm = Confirm::None;
            self.notice = tr(
                "Account forgotten. Local messages remain.",
                "Kontot har glömts. Lokala meddelanden finns kvar.",
            )
            .into();
            self.dirty();
        }
    }

    pub(super) fn accounts(&mut self, root: &mut egui::Ui) {
        let sv = self.p.appearance.sv;
        let tr = |en, sw| t(sv, en, sw);
        egui::CentralPanel::default().show_inside(root,|ui|{
            egui::ScrollArea::vertical().id_salt("mailwiz accounts").auto_shrink([false,false]).show(ui,|ui|{
                let width=ui.available_width().min(650.);
                ui.add_space(16.);
                ui.horizontal(|ui|{
                    ui.add_space(((ui.available_width()-width)/2.).max(0.));
                    ui.vertical(|ui|{
                        ui.set_width(width);
                        ui.spacing_mut().item_spacing.y=9.;
                        ui.label(wiz_ui::fonts::weight(ui.ctx(),tr("Accounts","Konton"),680.).size(23.));
                        if self.demo {
                            ui.label(tr("Demo mode · Explore setup with sample details only.","Demoläge · Prova inställningarna med exempeluppgifter."));
                        }
                        ui.add_enabled_ui(self.job.is_none(),|ui|{
                            self.saved_accounts(ui,sv);
                            settings_card(ui,tr("Add an account","Lägg till ett konto"),None,|ui|{
                                ui.horizontal_wrapped(|ui|{
                                    for (id,name) in [(GOOGLE,"Gmail"),(MICROSOFT,"Outlook"),(ICLOUD,"iCloud"),(YAHOO,"Yahoo"),(FASTMAIL,"Fastmail"),(CUSTOM,tr("Custom","Eget"))]{
                                        let selected = self.login.provider == id;
                                        let colors = wiz_ui::palette(ui.ctx());
                                        let button = egui::Button::new(name)
                                            .selected(selected)
                                            .frame(true)
                                            .stroke(egui::Stroke::new(1.0_f32, if selected { colors.accent } else { colors.line }))
                                            .min_size(egui::vec2(94.,32.));
                                        if ui.add(button).clicked() && self.login.provider!=id{
                                            self.login.choose(id);
                                            self.confirm=Confirm::None;
                                            self.notice.clear();
                                        }
                                    }
                                });
                                if self.login.provider==0 {
                                    ui.small(tr("Choose your provider to see sign-in options. Use Custom for another IMAP server.","Välj din leverantör för att se inloggningsalternativ. Välj Eget för en annan IMAP-server."));
                                } else {
                                    ui.add_space(6.);
                                    self.login.fields(ui,sv);
                                    ui.add_space(5.);
                                    let label=match self.login.provider {
                                        GOOGLE if self.login.browser=>tr("Continue with Google","Fortsätt med Google"),
                                        MICROSOFT=>tr("Continue with Microsoft","Fortsätt med Microsoft"),
                                        _=>tr("Connect account","Anslut konto"),
                                    };
                                    if ui.add_enabled(!self.demo,Button::primary(Icon::Lock,label)).clicked(){
                                        self.connect_mailbox(ui.ctx());
                                    }
                                }
                            });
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
    fn provider_changes_clear_all_credential_inputs() {
        let mut form = setup(GOOGLE);
        form.client_id = "example.apps.googleusercontent.com".into();
        form.client_secret = Zeroizing::new("example".to_owned());
        form.choose(CUSTOM);
        assert!(form.account.email.is_empty());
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
                            login.fields(ui, sv);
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
