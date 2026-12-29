//! System browser authorization for mail and independent, read-only calendar access.
//! See docs/providers.md for registration, permissions, and account restrictions.
#![forbid(unsafe_code)]

mod calendar;
mod callback;
mod desktop;
mod session;
pub use calendar::{CalendarFeed, calendar};
pub use desktop::{read_google_desktop, read_microsoft_desktop};
pub use session::Session;

use oauth2::{
    AuthType, AuthUrl, AuthorizationCode, ClientId, ClientSecret, CsrfToken, HttpRequest,
    HttpResponse, PkceCodeChallenge, RedirectUrl, Scope, SyncHttpClient, TokenUrl,
    basic::BasicClient, url::Url,
};
use std::io::{self, Read};
use std::net::{Ipv4Addr, TcpListener};
use std::time::Duration;
use zeroize::Zeroizing;

const GOOGLE_ID: &str = match option_env!("MAILWIZ_GOOGLE_CLIENT_ID") {
    Some(id) => id,
    None => "",
};
const MICROSOFT_ID: &str = match option_env!("MAILWIZ_MICROSOFT_CLIENT_ID") {
    Some(id) => id,
    None => "",
};
const GOOGLE_SECRET: &str = match option_env!("MAILWIZ_GOOGLE_CLIENT_SECRET") {
    Some(secret) => secret,
    None => "",
};

const GMAIL: &str = "https://mail.google.com/";
const IMAP: &str = "https://outlook.office.com/IMAP.AccessAsUser.All";
const SMTP: &str = "https://outlook.office.com/SMTP.Send";
const EXCHANGE_FAILED: &str =
    "Sign-in failed. Check the desktop app registration, mail permissions and connection.";
const REJECTED: &str = "Sign-in cancelled or denied. Return to MailWiz to try again.";
const DEADLINE: Duration = Duration::from_secs(180);
const TOKEN_BODY_LIMIT: usize = 64 * 1024;

/// True when a provider client ID is included at build time.
/// This checks the identifier's shape. Consent and account access are checked by the provider.
pub fn configured(microsoft: bool) -> bool {
    valid_id(microsoft, bundled_id(microsoft))
}

/// Only offer a direct Google reconnect for a complete bundled registration.
/// Desktop client values can be extracted from a build and never authenticate a user.
pub fn google_secret_configured() -> bool {
    let secret = GOOGLE_SECRET.trim();
    configured(false)
        && !secret.is_empty()
        && secret.len() <= 512
        && secret.bytes().all(|c| c.is_ascii_graphic())
}

fn bundled_id(microsoft: bool) -> &'static str {
    if microsoft { MICROSOFT_ID } else { GOOGLE_ID }
}

/// Check the exact shape of a Microsoft application ID or Google desktop ID locally.
/// The provider checks registration and permissions during consent.
pub fn valid_id(microsoft: bool, id: &str) -> bool {
    if microsoft {
        return id.len() == 36
            && id != "00000000-0000-0000-0000-000000000000"
            && id.bytes().enumerate().all(|(index, ch)| {
                if matches!(index, 8 | 13 | 18 | 23) {
                    ch == b'-'
                } else {
                    ch.is_ascii_hexdigit()
                }
            });
    }
    id.strip_suffix(".apps.googleusercontent.com")
        .is_some_and(|prefix| {
            (1..=240).contains(&prefix.len())
                && prefix
                    .bytes()
                    .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, b'-' | b'_'))
        })
}

fn validate_email(email: &str) -> Result<(), String> {
    if email.len() > 320
        || email.split_once('@').is_none_or(|(user, domain)| {
            user.is_empty() || domain.is_empty() || domain.contains('@')
        })
        || email.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return Err("Enter the email address to use for sign-in.".into());
    }
    Ok(())
}

#[derive(Clone, Copy)]
struct Registration<'a> {
    microsoft: bool,
    email: &'a str,
    id: &'a str,
    bundled: bool,
    secret: &'a str,
}

impl<'a> Registration<'a> {
    fn new(
        microsoft: bool,
        email: &'a str,
        client_id: &'a str,
        google_secret: &'a str,
    ) -> Result<Self, String> {
        let email = email.trim();
        validate_email(email)?;
        let supplied_id = client_id.trim();
        let id = if supplied_id.is_empty() {
            bundled_id(microsoft).trim()
        } else {
            supplied_id
        };
        if !valid_id(microsoft, id) {
            return Err(if microsoft {
                "Enter a Microsoft desktop Application (client) ID from the app registration."
            } else {
                "Enter a Google Desktop app client ID ending in .apps.googleusercontent.com."
            }
            .into());
        }
        // A pasted ID and its secret form one pair. Never mix them with a bundled registration.
        let secret = if microsoft {
            ""
        } else if supplied_id.is_empty() && google_secret.trim().is_empty() {
            GOOGLE_SECRET.trim()
        } else {
            google_secret.trim()
        };
        if secret.len() > 512 || !secret.bytes().all(|c| c.is_ascii_graphic()) {
            return Err("Check the Google desktop client secret.".into());
        }
        Ok(Self {
            microsoft,
            email,
            id,
            bundled: supplied_id.is_empty(),
            secret,
        })
    }
}

/// Validate the session fields locally without opening a browser or contacting a provider.
/// This uses exactly the same validation as the worker-side exchange.
pub fn validate(
    microsoft: bool,
    email: &str,
    client_id: &str,
    google_secret: &str,
) -> Result<(), String> {
    Registration::new(microsoft, email, client_id, google_secret).map(|_| ())
}

/// Blocking operation for a background worker. Opens the default browser and returns an
/// access token for a fixed provider's XOAUTH2 mail endpoints. The caller owns the session.
pub fn authorize(
    microsoft: bool,
    email: &str,
    client_id: &str,
    google_secret: &str,
) -> Result<String, String> {
    Ok(open_browser(
        Registration::new(microsoft, email, client_id, google_secret)?,
        false,
    )?
    .access
    .to_string())
}

fn open_browser(registration: Registration<'_>, renew: bool) -> Result<session::Grant, String> {
    let http = http_client()?;
    sign_in(
        registration,
        renew,
        |url| {
            webbrowser::open(url.as_str())
                .map_err(|_| "Open your default browser and try signing in again.".into())
        },
        &|request| exchange(&http, request),
        DEADLINE,
    )
}

fn http_client() -> Result<reqwest::blocking::Client, String> {
    reqwest::blocking::Client::builder()
        .https_only(true)
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(25))
        .build()
        .map_err(|_| "Could not start the secure sign-in connection.".into())
}

// Provider responses can contain authorization codes, tokens and account details. Restrict
// their size and surface only static, actionable errors at the UI boundary.
fn exchange(client: &reqwest::blocking::Client, request: HttpRequest) -> io::Result<HttpResponse> {
    let request = reqwest::blocking::Request::try_from(request)
        .map_err(|_| io::Error::other("Invalid exchange request"))?;
    let reply = client
        .execute(request)
        .map_err(|_| io::Error::other("Token endpoint unavailable"))?;
    if !reply.status().is_success() {
        return Err(io::Error::other("Token exchange failed"));
    }
    let mut bytes = Zeroizing::new(Vec::new());
    reply
        .take(TOKEN_BODY_LIMIT as u64 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > TOKEN_BODY_LIMIT {
        return Err(io::Error::other("Token response too large"));
    }
    oauth2::http::Response::builder()
        .header("Content-Type", "application/json")
        .body(std::mem::take(&mut *bytes))
        .map_err(io::Error::other)
}

fn token_url(microsoft: bool) -> Result<TokenUrl, String> {
    let url = if microsoft {
        "https://login.microsoftonline.com/common/oauth2/v2.0/token"
    } else {
        "https://oauth2.googleapis.com/token"
    };
    TokenUrl::new(url.into()).map_err(|_| EXCHANGE_FAILED.into())
}

#[derive(Clone, Copy)]
enum Permission {
    Mail { renew: bool },
    Calendar,
}

fn sign_in(
    app: Registration<'_>,
    renew: bool,
    launch: impl FnOnce(&Url) -> Result<(), String>,
    transport: &impl SyncHttpClient,
    timeout: Duration,
) -> Result<session::Grant, String> {
    interactive(app, Permission::Mail { renew }, launch, transport, timeout)
}

fn interactive(
    app: Registration<'_>,
    purpose: Permission,
    launch: impl FnOnce(&Url) -> Result<(), String>,
    transport: &impl SyncHttpClient,
    timeout: Duration,
) -> Result<session::Grant, String> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .map_err(|_| "Could not start the local sign-in listener. Check your firewall.")?;
    let port = listener
        .local_addr()
        .map_err(|_| "Local sign-in failed.")?
        .port();
    let renew = matches!(purpose, Permission::Mail { renew: true });
    let (auth, host, mail): (_, _, &[&str]) = if app.microsoft {
        (
            "https://login.microsoftonline.com/common/oauth2/v2.0/authorize",
            "localhost",
            &[IMAP, SMTP],
        )
    } else {
        (
            "https://accounts.google.com/o/oauth2/v2/auth",
            "127.0.0.1",
            &[GMAIL],
        )
    };
    let scopes = match purpose {
        Permission::Mail { .. } => mail,
        Permission::Calendar => calendar::scopes(app.microsoft),
    };
    let authority = format!("{host}:{port}");
    let mut client = BasicClient::new(ClientId::new(app.id.to_owned()))
        .set_auth_uri(AuthUrl::new(auth.into()).map_err(|_| EXCHANGE_FAILED)?)
        .set_token_uri(token_url(app.microsoft)?)
        .set_auth_type(AuthType::RequestBody)
        .set_redirect_uri(
            RedirectUrl::new(format!("http://{authority}/")).map_err(|_| EXCHANGE_FAILED)?,
        );
    if !app.secret.is_empty() {
        client = client.set_client_secret(ClientSecret::new(app.secret.to_owned()));
    }
    let (challenge, verifier) = PkceCodeChallenge::new_random_sha256();
    let mut request = client
        .authorize_url(CsrfToken::new_random)
        .set_pkce_challenge(challenge)
        .add_extra_param("login_hint", app.email)
        .add_scopes(scopes.iter().map(|s| Scope::new((*s).to_string())));
    if app.microsoft {
        request = request.add_extra_param("response_mode", "query");
        if renew {
            request = request.add_scope(Scope::new("offline_access".into()));
        }
    } else if renew {
        // With no on-disk grant, a fresh consent can be necessary on the next launch.
        request = request
            .add_extra_param("access_type", "offline")
            .add_extra_param("prompt", "consent");
    } else {
        request = request.add_extra_param("access_type", "online");
    }
    if matches!(purpose, Permission::Calendar) {
        request = request.add_extra_param("prompt", "select_account");
    }
    let (url, state) = request.url();
    launch(&url)?;
    let code: AuthorizationCode =
        callback::wait(listener, &authority, &state, app.microsoft, timeout)?;
    let issued = session::Issued::now();
    let token = client
        .exchange_code(code)
        .set_pkce_verifier(verifier)
        .request(transport)
        .map_err(|_| EXCHANGE_FAILED)?;
    if matches!(purpose, Permission::Calendar) {
        calendar::check_permissions(app.microsoft, &token)?;
    }
    session::Grant::checked(token, issued, renew)
}

#[cfg(test)]
mod tests;
