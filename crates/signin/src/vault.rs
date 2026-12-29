//! Small versioned credential payload for the host's protected credential store.
//! The caller owns OS authentication, preset binding and atomic deletion or replacement.
//! There is no filesystem access, arbitrary endpoint or automatic browser fallback here.
use super::{
    Credentials, MISMATCH, RECONNECT, Registration, Renewal, Secret, Session, SyncHttpClient,
    https, valid,
};
use crate::{GOOGLE_SECRET, validate_email};
use std::sync::OnceLock;
use zeroize::Zeroizing;

// The Windows host prepends a 32-byte account and server-preset binding.
const MAX: usize = 2560 - 32;
const INVALID: &str = "Saved sign-in is unavailable. Reconnect in Accounts.";
const NO_SPACE: &str = "Sign-in is too large to remember. Use this session only.";
const MAGIC: &[u8] = b"MW\x01";
type Blob = Zeroizing<Vec<u8>>;

fn password_valid(value: &str) -> bool {
    !value.trim().is_empty() && !value.chars().any(char::is_control)
}

pub(super) fn bind_password(slot: &OnceLock<Secret>, address: &str) -> Result<(), String> {
    validate_email(address)?;
    if slot
        .get_or_init(|| Secret::new(address.to_owned()))
        .as_str()
        != address
    {
        return Err(MISMATCH.into());
    }
    Ok(())
}

// The method byte distinguishes a user-supplied ID from a bundled ID with the
// very same value. Neither source can silently fall back to the other.
fn method(microsoft: bool, bundled: bool) -> u8 {
    match (microsoft, bundled) {
        (true, true) => b'm',
        (true, false) => b'M',
        (false, true) => b'g',
        (false, false) => b'G',
    }
}

fn size(fields: &[&str]) -> usize {
    MAGIC.len() + 1 + fields.iter().map(|f| 2 + f.len()).sum::<usize>()
}

fn encode(method: u8, fields: &[&str]) -> Result<Blob, String> {
    let len = size(fields);
    if len > MAX {
        return Err(NO_SPACE.into());
    }
    // Allocate once. A growing Vec could leave copies of a credential behind.
    let mut blob = Blob::new(Vec::with_capacity(len));
    blob.extend_from_slice(MAGIC);
    blob.push(method);
    for field in fields {
        blob.extend_from_slice(&(field.len() as u16).to_be_bytes());
        blob.extend_from_slice(field.as_bytes());
    }
    Ok(blob)
}

fn field<'a>(input: &mut &'a [u8]) -> Result<&'a str, String> {
    let (prefix, rest) = input.split_at_checked(2).ok_or(INVALID)?;
    let len = usize::from(u16::from_be_bytes([prefix[0], prefix[1]]));
    let (value, tail) = rest.split_at_checked(len).ok_or(INVALID)?;
    *input = tail;
    std::str::from_utf8(value).map_err(|_| INVALID.into())
}

impl Renewal {
    fn saved_secret(&self) -> &str {
        // Use the build's own value again on restore when available.
        if self.bundled && self.secret.as_str() == GOOGLE_SECRET.trim() {
            ""
        } else {
            &self.secret
        }
    }

    fn fields<'a>(&'a self, email: &'a str) -> [&'a str; 4] {
        [email, &self.id, self.saved_secret(), &self.token]
    }
}

impl Session {
    /// Whether this session has a reusable credential that fits a vault entry.
    /// The caller must additionally opt into storage and verify all server fields.
    pub fn resumable(&self) -> bool {
        match self.0.as_ref() {
            Credentials::Password { secret, email } => {
                let address = email.get().map_or("", |v| v.as_str());
                secret.len() <= MAX && password_valid(secret) && size(&[address, secret]) <= MAX
            }
            Credentials::Browser { state, email, .. } => state.lock().is_ok_and(|state| {
                state
                    .renewal
                    .as_ref()
                    .is_some_and(|r| size(&r.fields(email)) <= MAX)
            }),
        }
    }

    /// Return sensitive plaintext for immediate protection by the host.
    /// Call on a worker or when idle because a renewal may hold the session lock.
    /// Use the original public ID, or an empty string for a bundled registration.
    /// A password session accepts only None and an empty ID.
    pub fn export_for_vault(
        &self,
        microsoft: Option<bool>,
        email: &str,
        public_id: &str,
    ) -> Result<Zeroizing<Vec<u8>>, String> {
        match self.0.as_ref() {
            Credentials::Password {
                secret,
                email: saved,
            } if microsoft.is_none() && public_id.is_empty() => {
                if secret.len() > MAX || !password_valid(secret) {
                    return Err(INVALID.into());
                }
                bind_password(saved, email)?;
                encode(b'P', &[email, secret])
            }
            Credentials::Browser {
                microsoft: provider,
                email: saved,
                state,
            } if microsoft == Some(*provider) && email == saved => {
                let state = state.lock().map_err(|_| RECONNECT)?;
                let renewal = state.renewal.as_ref().ok_or(RECONNECT)?;
                let app = Registration::new(*provider, email, public_id, renewal.saved_secret())
                    .map_err(|_| MISMATCH)?;
                if public_id != public_id.trim()
                    || app.id != renewal.id
                    || app.bundled != renewal.bundled
                    || app.secret != renewal.secret.as_str()
                {
                    return Err(MISMATCH.into());
                }
                encode(method(*provider, app.bundled), &renewal.fields(email))
            }
            _ => Err(MISMATCH.into()),
        }
    }

    /// Run on a worker after checking the mail endpoints and removing the existing
    /// OS entry. A successful browser renewal can rotate the grant. Export that
    /// replacement before another use. The caller must wipe its borrowed input.
    pub fn resume_from_vault(
        microsoft: Option<bool>,
        email: &str,
        public_id: &str,
        bytes: &[u8],
    ) -> Result<Self, String> {
        Self::restore(microsoft, email, public_id, bytes, &https)
    }

    pub(crate) fn restore(
        microsoft: Option<bool>,
        email: &str,
        public_id: &str,
        bytes: &[u8],
        transport: &impl SyncHttpClient,
    ) -> Result<Self, String> {
        if bytes.len() > MAX || public_id.trim() != public_id {
            return Err(INVALID.into());
        }
        let (&kind, mut data) = bytes
            .strip_prefix(MAGIC)
            .and_then(|b| b.split_first())
            .ok_or(INVALID)?;
        let saved = field(&mut data)?;
        if saved != email {
            return Err(MISMATCH.into());
        }
        let Some(ms) = microsoft else {
            if kind != b'P' || !public_id.is_empty() {
                return Err(MISMATCH.into());
            }
            let password = field(&mut data)?;
            if !data.is_empty() || !password_valid(password) {
                return Err(INVALID.into());
            }
            validate_email(email)?;
            return Ok(Self(std::sync::Arc::new(Credentials::Password {
                secret: Secret::new(password.to_owned()),
                email: OnceLock::from(Secret::new(email.to_owned())),
            })));
        };
        if kind != method(ms, public_id.is_empty()) {
            return Err(MISMATCH.into());
        }
        let id = field(&mut data)?;
        let secret = field(&mut data)?;
        let token = field(&mut data)?;
        if !data.is_empty() || !valid(token) {
            return Err(INVALID.into());
        }
        let app = Registration::new(ms, email, public_id, secret).map_err(|_| INVALID)?;
        if app.id != id || app.email != email || !secret.is_empty() && app.secret != secret {
            return Err(MISMATCH.into());
        }
        let mut renewal = Renewal {
            id: app.id.to_owned(),
            bundled: app.bundled,
            secret: Secret::new(app.secret.to_owned()),
            token: Secret::new(token.to_owned()),
        };
        let mut grant = renewal.exchange(ms, transport)?;
        if grant.lifetime.is_none() {
            return Err(RECONNECT.into());
        }
        if grant.refresh.is_none() {
            grant.refresh = Some(renewal.token);
        }
        Ok(Self::browser(app, grant))
    }
}
