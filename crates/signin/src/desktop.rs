//! Read a Google Desktop registration or Microsoft Entra manifest. Nothing from
//! this file determines where the browser opens or where a token is exchanged.
use crate::valid_id;
use serde::Deserialize;
use std::fs::{File, OpenOptions};
use std::io::Read;
use std::path::Path;
use zeroize::Zeroizing;

const LIMIT: usize = 64 * 1024;
const INVALID: &str = "Choose a local Google Desktop app JSON file up to 64 KiB.";

/// Read a single file chosen in the desktop file picker. Returns the public
/// client ID and a session-only application secret (empty when omitted).
/// Errors omit the path, registration values and the parser's diagnostics.
pub fn read_google_desktop(path: &Path) -> Result<(String, Zeroizing<String>), String> {
    let file = open_local(path).ok_or(INVALID)?;
    read_bounded(file).ok_or_else(|| INVALID.into())
}

const INVALID_ENTRA: &str =
    "Choose a Microsoft Entra desktop manifest with http://localhost, up to 64 KiB.";

/// Read only the public application ID. Never derive an authorization server,
/// redirect, mail host or requested permission from registration metadata.
pub fn read_microsoft_desktop(path: &Path) -> Result<String, String> {
    open_local(path)
        .and_then(microsoft)
        .ok_or_else(|| INVALID_ENTRA.into())
}

fn microsoft(reader: impl Read) -> Option<String> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Manifest<'a> {
        app_id: &'a str,
        #[serde(borrow)]
        public_client: Client<'a>,
        sign_in_audience: Option<&'a str>,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Client<'a> {
        #[serde(borrow)]
        redirect_uris: Vec<&'a str>,
    }
    let bytes = read_bytes(reader)?;
    let document = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes);
    let registration: Manifest<'_> = serde_json::from_slice(document).ok()?;
    // The configured authorization URL uses the common tenant. A single-tenant
    // app would need a different authority, which the file cannot provide.
    if !valid_id(true, registration.app_id)
        || !matches!(
            registration.sign_in_audience,
            None | Some(
                "AzureADMultipleOrgs"
                    | "AzureADandPersonalMicrosoftAccount"
                    | "PersonalMicrosoftAccount"
            )
        )
        || !registration
            .public_client
            .redirect_uris
            .iter()
            .any(|url| matches!(*url, "http://localhost" | "http://localhost/"))
    {
        return None;
    }
    Some(registration.app_id.to_owned())
}

fn open_local(path: &Path) -> Option<File> {
    if !path.is_absolute() {
        return None;
    }
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
        use std::path::{Component, Prefix};
        // Check the spelling before any filesystem call, including metadata.
        // Only a drive-rooted picker path can reach the filesystem.
        let mut components = path.components();
        if !matches!(components.next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_)))
            || components.next() != Some(Component::RootDir)
            || components.any(|part| !matches!(part, Component::Normal(name) if local_name(name)))
        {
            return None;
        }
        const REPARSE_POINT: u32 = 0x400;
        for parent in path
            .ancestors()
            .skip(1)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
        {
            if parent.symlink_metadata().ok()?.file_attributes() & REPARSE_POINT != 0 {
                return None;
            }
        }
        // Inspect the selected entry itself even if replaced with a link.
        const OPEN_REPARSE_POINT: u32 = 0x0020_0000;
        options.custom_flags(OPEN_REPARSE_POINT);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        // A FIFO swapped into place after the metadata check must not block.
        options.custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW);
    }
    let regular = |metadata: std::fs::Metadata| {
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            if metadata.file_attributes() & 0x400 != 0 {
                return false;
            }
        }
        metadata.is_file() && metadata.len() <= LIMIT as u64
    };
    if !regular(path.symlink_metadata().ok()?) {
        return None;
    }
    let file = options.open(path).ok()?;
    regular(file.metadata().ok()?).then_some(file)
}

#[cfg(windows)]
fn local_name(name: &std::ffi::OsStr) -> bool {
    let name = name.to_string_lossy();
    let stem = name
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end()
        .to_ascii_uppercase();
    !name.contains(':')
        && !matches!(
            stem.as_str(),
            "CON" | "NUL" | "PRN" | "AUX" | "CONIN$" | "CONOUT$"
        )
        && !["COM", "LPT"].iter().any(|prefix| {
            stem.strip_prefix(prefix).is_some_and(|suffix| {
                matches!(
                    suffix,
                    "0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
                )
            })
        })
}

fn read_bytes(reader: impl Read) -> Option<Zeroizing<Vec<u8>>> {
    // Reserve the entire budget before reading to avoid moving the secret
    // through abandoned allocations. The extra byte detects growth after open.
    let mut bytes = Zeroizing::new(Vec::with_capacity(LIMIT + 1));
    reader
        .take((LIMIT + 1) as u64)
        .read_to_end(&mut bytes)
        .ok()?;
    (bytes.len() <= LIMIT).then_some(bytes)
}

fn read_bounded(reader: impl Read) -> Option<(String, Zeroizing<String>)> {
    let bytes = read_bytes(reader)?;
    if bytes.contains(&b'\\') {
        // Google's plain registration fields require no JSON escapes. Prevent
        // the decoder from copying escaped strings into a scratch allocation.
        return None;
    }
    let registration: Registration<'_> = serde_json::from_slice(&bytes).ok()?;
    let app = registration.installed;
    if !valid_id(false, app.client_id)
        || app.client_secret.len() > 512
        || !app.client_secret.bytes().all(|c| c.is_ascii_graphic())
        || !matches!(
            app.auth_uri,
            "https://accounts.google.com/o/oauth2/auth"
                | "https://accounts.google.com/o/oauth2/v2/auth"
        )
        || app.token_uri != "https://oauth2.googleapis.com/token"
        || app.auth_provider_x509_cert_url != "https://www.googleapis.com/oauth2/v1/certs"
        || app.redirect_uris.is_empty()
        || !app.redirect_uris.iter().all(|uri| {
            matches!(
                *uri,
                "http://localhost" | "http://localhost/" | "http://127.0.0.1" | "http://127.0.0.1/"
            )
        })
    {
        return None;
    }
    Some((
        app.client_id.to_owned(),
        Zeroizing::new(app.client_secret.to_owned()),
    ))
}

// Derived structs reject duplicate fields. Borrow strings directly from the
// zeroizing input, including the secret on all failed validation paths.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Registration<'a> {
    #[serde(borrow)]
    installed: Installed<'a>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Installed<'a> {
    client_id: &'a str,
    #[serde(default)]
    client_secret: &'a str,
    redirect_uris: Vec<&'a str>,
    #[serde(default = "auth")]
    auth_uri: &'a str,
    #[serde(default = "token")]
    token_uri: &'a str,
    #[serde(default = "certs")]
    auth_provider_x509_cert_url: &'a str,
    #[serde(default, rename = "project_id")]
    _project_id: &'a str,
}

fn auth() -> &'static str {
    "https://accounts.google.com/o/oauth2/auth"
}
fn token() -> &'static str {
    "https://oauth2.googleapis.com/token"
}
fn certs() -> &'static str {
    "https://www.googleapis.com/oauth2/v1/certs"
}

#[cfg(test)]
mod tests {
    use super::*;
    const ENTRA: &str = r#"{"appId":"00000000-0000-4000-8000-000000000001","id":"other","signInAudience":"AzureADandPersonalMicrosoftAccount","publicClient":{"redirectUris":["http://localhost"]},"web":{"redirectUris":["https://example.invalid"]},"displayName":"Synthetic"}"#;

    #[test]
    fn entra_import_uses_only_the_desktop_client_id() {
        let path = std::env::temp_dir().join(format!("mailwiz-entra-{}.json", std::process::id()));
        let mut f = File::create_new(&path).unwrap();
        std::io::Write::write_all(&mut f, ENTRA.as_bytes()).unwrap();
        drop(f);
        let id = read_microsoft_desktop(&path).unwrap();
        assert_eq!(id, "00000000-0000-4000-8000-000000000001");
        assert!(read_google_desktop(&path).is_err());
        std::fs::write(&path, DESKTOP).unwrap();
        assert_eq!(read_microsoft_desktop(&path).unwrap_err(), INVALID_ENTRA);
        std::fs::remove_file(path).unwrap();
        assert_eq!(
            microsoft(format!("\u{feff}{}", ENTRA.replace("localhost", "localhost/")).as_bytes()),
            Some(id)
        );
    }

    #[test]
    fn entra_import_requires_an_unambiguous_compatible_public_registration() {
        for damaged in [
            ENTRA.replace("appId", "otherId"),
            ENTRA.replace("publicClient", "otherClient"),
            ENTRA.replace("4000-8000", "zzzz-0000"),
            ENTRA.replace("http://localhost", "http://localhost.evil.invalid"),
            ENTRA.replace("http://localhost", "http://localhost/callback"),
            ENTRA.replace("http://localhost", "https://example.invalid"),
            ENTRA.replace("AzureADandPersonalMicrosoftAccount", "AzureADMyOrg"),
            ENTRA.replacen(
                '{',
                r#"{"appId":"00000000-0000-4000-8000-000000000002","#,
                1,
            ),
            ENTRA.replacen(
                '{',
                r#"{"publicClient":{"redirectUris":["http://localhost"]},"#,
                1,
            ),
            format!("{ENTRA}{{}}"),
        ] {
            assert!(microsoft(damaged.as_bytes()).is_none());
        }
        let mut body = ENTRA.as_bytes().to_vec();
        body.resize(LIMIT, b' ');
        assert!(microsoft(&body[..]).is_some());
        body.extend([b' '; 3]);
        let mut growing = body.as_slice();
        assert!(microsoft(&mut growing).is_none());
        assert_eq!(growing.len(), 2);
    }

    const DESKTOP: &str = r#"{"installed":{
        "client_id":"synthetic.apps.googleusercontent.com",
        "client_secret":"synthetic-desktop-secret",
        "project_id":"synthetic-123",
        "auth_uri":"https://accounts.google.com/o/oauth2/auth",
        "token_uri":"https://oauth2.googleapis.com/token",
        "auth_provider_x509_cert_url":"https://www.googleapis.com/oauth2/v1/certs",
        "redirect_uris":["http://localhost"]
    }}"#;

    #[test]
    fn picker_imports_only_the_registration_pair_and_redacts_errors() {
        let directory = std::env::temp_dir();
        let path = directory.join(format!("mailwiz-synthetic-{}.json", std::process::id()));
        assert_eq!(read_google_desktop(&directory).unwrap_err(), INVALID);
        assert_eq!(read_google_desktop(&path).unwrap_err(), INVALID);
        let mut file = File::create_new(&path).unwrap();
        std::io::Write::write_all(&mut file, DESKTOP.as_bytes()).unwrap();
        drop(file);
        let pair = read_google_desktop(&path).unwrap();
        assert_eq!(pair.0, "synthetic.apps.googleusercontent.com");
        assert_eq!(pair.1.as_str(), "synthetic-desktop-secret");
        std::fs::write(&path, "synthetic-desktop-secret").unwrap();
        assert_eq!(read_google_desktop(&path).unwrap_err(), INVALID);
        std::fs::write(&path, vec![b' '; LIMIT + 1]).unwrap();
        assert_eq!(read_google_desktop(&path).unwrap_err(), INVALID);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn bounded_stream_accepts_a_public_client_and_stops_at_one_extra_byte() {
        let mut public = br#"{"installed":{"client_id":"fake.apps.googleusercontent.com","redirect_uris":["http://127.0.0.1/"]}}"#.to_vec();
        public.resize(LIMIT, b' ');
        let (id, secret) = read_bounded(public.as_slice()).unwrap();
        assert!(secret.is_empty() && valid_id(false, &id));
        public.extend_from_slice(b"   ");
        let mut growing = public.as_slice();
        assert!(read_bounded(&mut growing).is_none());
        assert_eq!(growing.len(), 2);
    }

    #[test]
    fn ambiguous_provider_redirect_and_secret_fields_fail_closed() {
        for invalid in [
            DESKTOP.replace("installed", "web"),
            DESKTOP.replacen('{', r#"{"web":{},"#, 1),
            DESKTOP.replacen('{', r#"{"installed":{},"#, 1),
            DESKTOP.replace(r#""client_id":"#, r#""client_id":null,"client_id":"#),
            DESKTOP.replace(
                r#""client_secret":"#,
                r#""client_secret":"other","client_secret":"#,
            ),
            DESKTOP.replace(
                "synthetic.apps.googleusercontent.com",
                "01234567-0123-4567-89ab-cd0123456789",
            ),
            DESKTOP.replace("synthetic-desktop-secret", "spaces in secret"),
            DESKTOP.replace("synthetic-desktop-secret", &"a".repeat(513)),
            DESKTOP.replace(r#""synthetic-desktop-secret""#, "null"),
            DESKTOP.replace("synthetic-desktop-secret", r"secret\u000a"),
            DESKTOP.replace("accounts.google.com", "accounts.google.com.other.invalid"),
            DESKTOP.replace("oauth2.googleapis.com", "login.example.invalid"),
            DESKTOP.replace("www.googleapis.com", "certs.example.invalid"),
            DESKTOP.replace(r#"["http://localhost"]"#, "[]"),
            DESKTOP.replace(
                r#"["http://localhost"]"#,
                r#"["http://localhost","https://other.invalid"]"#,
            ),
            DESKTOP.replace("http://localhost", "http://localhost@other.invalid"),
            DESKTOP.replace("http://localhost", "http://localhost/callback"),
            DESKTOP.replace("http://localhost", "http://localhost#other"),
            format!("{DESKTOP}{{}}"),
        ] {
            assert!(read_bounded(invalid.as_bytes()).is_none());
        }
    }

    #[cfg(windows)]
    #[test]
    fn windows_rejects_network_paths_device_names_and_streams_before_reading() {
        for path in [
            r"\\example.invalid\share\client.json",
            r"\\?\C:\client.json",
            r"\\.\pipe\mailwiz",
            r"C:\NUL.json",
            r"C:\COM1",
            r"C:\client.json:stream",
            r"C:client.json",
            r"client.json",
        ] {
            assert_eq!(read_google_desktop(Path::new(path)).unwrap_err(), INVALID);
        }
    }

    #[cfg(unix)]
    #[test]
    fn unix_rejects_symlinks_and_special_files() {
        let path = std::env::temp_dir().join(format!("mailwiz-link-{}.json", std::process::id()));
        std::os::unix::fs::symlink(std::env::current_exe().unwrap(), &path).unwrap();
        assert_eq!(read_google_desktop(&path).unwrap_err(), INVALID);
        std::fs::remove_file(path).unwrap();
        assert_eq!(
            read_google_desktop(Path::new("/dev/null")).unwrap_err(),
            INVALID
        );
    }
}
