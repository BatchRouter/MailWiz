//! Credentials have no serialization or logging implementations. Jobs clone a handle to one
//! mailbox, so a rotated token belongs to all workers and the last handle clears the grant.
use super::{EXCHANGE_FAILED, Registration, exchange, http_client, open_browser, token_url};
use oauth2::{
    AuthType, ClientId, ClientSecret, HttpRequest, RefreshToken, SyncHttpClient, TokenResponse,
    basic::{BasicClient, BasicTokenResponse, BasicTokenType},
};
use std::sync::{Arc, Mutex, OnceLock};

#[path = "vault.rs"]
mod vault;
use std::time::{Duration, Instant, SystemTime};
use zeroize::{Zeroize, Zeroizing};

type Secret = Zeroizing<String>;
const RECONNECT: &str = "Browser sign-in expired. Choose Accounts → Reconnect.";
const RENEW_FAILED: &str =
    "Could not renew browser sign-in. Check your connection and choose Accounts → Reconnect.";
const MISMATCH: &str = "Sign-in settings changed. Reconnect this mailbox in Accounts.";

#[derive(Clone)]
pub struct Session(Arc<Credentials>);

enum Credentials {
    Password {
        secret: Secret,
        // Session::password predates account selection. Bind its first use across all clones.
        email: OnceLock<Secret>,
    },
    Browser {
        microsoft: bool,
        email: String,
        state: Mutex<Browser>,
    },
}

struct Browser {
    grant: Grant,
    renewal: Option<Renewal>,
}

struct Renewal {
    id: String,
    bundled: bool,
    secret: Secret,
    token: Secret,
}

/// Some platforms pause the monotonic timer while sleeping. Check both clocks and
/// treat a backwards wall clock as a reason to revalidate.
#[derive(Clone, Copy)]
pub(super) struct Issued {
    monotonic: Instant,
    wall: SystemTime,
}

impl Issued {
    pub(super) fn now() -> Self {
        Self {
            monotonic: Instant::now(),
            wall: SystemTime::now(),
        }
    }

    fn elapsed(self) -> Duration {
        self.monotonic
            .elapsed()
            .max(self.wall.elapsed().unwrap_or(Duration::MAX))
    }
}

pub(super) struct Grant {
    pub(super) access: Secret,
    issued: Issued,
    lifetime: Option<Duration>,
    refresh: Option<Secret>,
}

fn valid(value: &str) -> bool {
    !value.is_empty() && value.len() <= 8192 && value.bytes().all(|b| b.is_ascii_graphic())
}

impl Grant {
    pub(super) fn checked(
        token: BasicTokenResponse,
        issued: Issued,
        renew: bool,
    ) -> Result<Self, String> {
        let lifetime = token.expires_in();
        // Keep only zeroizing credentials in the session. The underlying OAuth and
        // transport libraries may create transient copies during the exchange.
        let access = Secret::new(token.access_token().secret().clone());
        let mut refresh = token
            .refresh_token()
            .map(|t| Secret::new(t.secret().clone()));
        if token.token_type() != &BasicTokenType::Bearer
            || lifetime.is_some_and(|d| d.is_zero() || issued.elapsed() >= d)
            || !valid(&access)
        {
            return Err(EXCHANGE_FAILED.into());
        }
        if !renew || lifetime.is_none() {
            refresh = None;
        } else if refresh
            .as_ref()
            .is_some_and(|v| !valid(v) || **v == *access)
        {
            return Err(EXCHANGE_FAILED.into());
        }
        Ok(Self {
            access,
            issued,
            lifetime,
            refresh,
        })
    }
}

impl Session {
    pub fn password(secret: Secret) -> Self {
        Self(Arc::new(Credentials::Password {
            secret,
            email: OnceLock::new(),
        }))
    }

    /// Run on the sign-in worker. Renewal applies only to this authorization.
    pub fn authorize(
        microsoft: bool,
        email: &str,
        client_id: &str,
        google_secret: &str,
        renew: bool,
    ) -> Result<Self, String> {
        let app = Registration::new(microsoft, email, client_id, google_secret)?;
        let grant = open_browser(app, renew)?;
        Ok(Self::browser(app, grant))
    }

    pub(super) fn browser(app: Registration<'_>, mut grant: Grant) -> Self {
        let renewal = grant.refresh.take().map(|token| Renewal {
            id: app.id.to_owned(),
            bundled: app.bundled,
            secret: Secret::new(app.secret.to_owned()),
            token,
        });
        Self(Arc::new(Credentials::Browser {
            microsoft: app.microsoft,
            email: app.email.to_owned(),
            state: Mutex::new(Browser { grant, renewal }),
        }))
    }

    /// Worker-only. The caller first validates the destination against the saved preset.
    /// Use None for password sessions, Some(false) for Google and Some(true) for Microsoft.
    /// This operation never opens a browser or retries a mail operation.
    pub fn credential(&self, microsoft: Option<bool>, email: &str) -> Result<Secret, String> {
        self.credential_before_renew(microsoft, email, || Ok(()))
    }

    /// The host can retire a saved credential immediately before rotation. The
    /// callback runs once under the grant lock, on the worker. Never call back
    /// into this session from the callback. A failed callback cancels the request.
    pub fn credential_before_renew(
        &self,
        microsoft: Option<bool>,
        email: &str,
        before: impl FnOnce() -> Result<(), String>,
    ) -> Result<Secret, String> {
        self.obtain_with(microsoft, email, &https, before)
    }

    #[cfg(test)]
    pub(super) fn obtain(
        &self,
        provider: Option<bool>,
        address: &str,
        transport: &impl SyncHttpClient,
    ) -> Result<Secret, String> {
        self.obtain_with(provider, address, transport, || Ok(()))
    }

    pub(super) fn obtain_with(
        &self,
        provider: Option<bool>,
        address: &str,
        transport: &impl SyncHttpClient,
        before: impl FnOnce() -> Result<(), String>,
    ) -> Result<Secret, String> {
        match self.0.as_ref() {
            Credentials::Password { secret, email } if provider.is_none() => {
                vault::bind_password(email, address)?;
                Ok(secret.clone())
            }
            Credentials::Browser {
                microsoft,
                email,
                state,
            } if provider == Some(*microsoft) && address == email => {
                // Hold the lock across the bounded request so concurrent workers cannot
                // race to redeem the same renewal token.
                let mut browser = state.lock().map_err(|_| RECONNECT)?;
                browser.access(*microsoft, transport, before)
            }
            _ => Err(MISMATCH.into()),
        }
    }
}

fn https(request: HttpRequest) -> std::io::Result<oauth2::HttpResponse> {
    let client = http_client().map_err(|_| std::io::Error::other("No HTTPS client"))?;
    exchange(&client, request)
}

impl Browser {
    fn access(
        &mut self,
        microsoft: bool,
        transport: &impl SyncHttpClient,
        before: impl FnOnce() -> Result<(), String>,
    ) -> Result<Secret, String> {
        if self.grant.access.is_empty() {
            return Err(RECONNECT.into());
        }
        let elapsed = self.grant.issued.elapsed();
        if let Some(lifetime) = self.grant.lifetime {
            let early = Duration::from_secs(60).min(lifetime / 4);
            if elapsed >= lifetime - early && self.renewal.is_some() {
                before().map_err(
                    |_| "Could not update saved sign-in. Check Accounts before trying again.",
                )?;
                let mut renewal = self.renewal.take().ok_or(RECONNECT)?;
                // A failed request could already have rotated the credential. Require
                // interactive reconnect instead of silently resubmitting it.
                let mut grant = renewal.exchange(microsoft, transport).inspect_err(|_| {
                    self.grant.access.zeroize();
                })?;
                if let Some(replacement) = grant.refresh.take() {
                    renewal.token = replacement;
                }
                if grant.lifetime.is_some() {
                    self.renewal = Some(renewal);
                }
                self.grant = grant;
            } else if elapsed >= lifetime {
                return Err(RECONNECT.into());
            }
        }
        Ok(self.grant.access.clone())
    }
}

impl Renewal {
    fn exchange(
        &mut self,
        microsoft: bool,
        transport: &impl SyncHttpClient,
    ) -> Result<Grant, String> {
        let mut client = BasicClient::new(ClientId::new(self.id.clone()))
            .set_token_uri(token_url(microsoft)?)
            .set_auth_type(AuthType::RequestBody);
        if !self.secret.is_empty() {
            client = client.set_client_secret(ClientSecret::new(self.secret.to_string()));
        }
        let issued = Issued::now();
        let token = RefreshToken::new(std::mem::take(&mut *self.token));
        let result = client.exchange_refresh_token(&token).request(transport);
        *self.token = token.into_secret();
        let response = result.map_err(|_| RENEW_FAILED)?;
        let grant = Grant::checked(response, issued, true).map_err(|_| RENEW_FAILED)?;
        if *grant.access == *self.token {
            return Err(RENEW_FAILED.into());
        }
        Ok(grant)
    }
}

#[cfg(test)]
impl Session {
    /// Simulate suspension across the expiry boundary without wall-clock sleeps.
    pub(super) fn simulate_sleep(&self, elapsed: Duration) {
        let Credentials::Browser { state, .. } = self.0.as_ref() else {
            panic!()
        };
        state.lock().unwrap().grant.issued.wall -= elapsed;
    }
}
