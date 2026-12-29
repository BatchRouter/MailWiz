//! Local browser and provider doubles. No external accounts or mail servers.
use super::*;
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use oauth2::url::form_urlencoded;
use sha2::{Digest, Sha256};
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::io::Write;
use std::net::TcpStream;

const GOOGLE: &str = "123456789-test.apps.googleusercontent.com";
const AZURE: &str = "12345678-9123-4567-89ab-cd0123456789";
const EMAIL: &str = "test+mail@example.invalid";
const SECRET: &str = "fake-desktop-secret";
const SESSION: &[u8] =
    br#"{"access_token":"sample-token","expires_in":3600,"token_type":"Bearer"}"#;

fn parameters(url: &Url) -> BTreeMap<String, String> {
    url.query_pairs().into_owned().collect()
}

fn fake_browser(url: &Url, outcome: &str) -> TcpStream {
    let params = parameters(url);
    let redirect = Url::parse(&params["redirect_uri"]).unwrap();
    let port = redirect.port().unwrap();
    let host = redirect.host_str().unwrap();
    assert!(matches!(host, "localhost" | "127.0.0.1"));
    assert_eq!(redirect.path(), "/");
    assert_eq!(redirect.scheme(), "http");
    let mut socket = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
    socket
        .set_read_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    write!(
        socket,
        "GET /?state={}&{outcome} HTTP/1.1\r\nHost: {host}:{port}\r\n\r\n",
        params["state"]
    )
    .unwrap();
    socket
}

fn ok_response(body: &[u8]) -> io::Result<HttpResponse> {
    Ok(oauth2::http::Response::builder()
        .header("Content-Type", "application/json")
        .body(body.to_vec())
        .unwrap())
}

fn check_flow(microsoft: bool, secret: &str) {
    let client_id = if microsoft { AZURE } else { GOOGLE };
    let registration = Registration::new(microsoft, EMAIL, client_id, secret).unwrap();
    let chosen = RefCell::new(BTreeMap::new());
    let mut tab = None;
    let token = sign_in(
        registration,
        false,
        |url| {
            assert_eq!(url.scheme(), "https");
            assert_eq!(
                url.host_str().unwrap(),
                if microsoft {
                    "login.microsoftonline.com"
                } else {
                    "accounts.google.com"
                }
            );
            let params = parameters(url);
            assert_eq!(params["client_id"], client_id);
            assert_eq!(params["login_hint"], EMAIL);
            assert_eq!(params["response_type"], "code");
            assert_eq!(params["code_challenge_method"], "S256");
            assert!(params["state"].len() >= 20);
            assert_eq!(params["code_challenge"].len(), 43);
            assert!(!params.contains_key("code_verifier"));
            assert!(!params.contains_key("client_secret"));
            assert!(!url.as_str().contains(SECRET));
            if microsoft {
                assert_eq!(params["scope"], format!("{IMAP} {SMTP}"));
                assert!(params["redirect_uri"].starts_with("http://localhost:"));
                assert_eq!(params["response_mode"], "query");
            } else {
                assert_eq!(params["scope"], GMAIL);
                assert!(params["redirect_uri"].starts_with("http://127.0.0.1:"));
                assert_eq!(params["access_type"], "online");
            }
            chosen.replace(params);
            tab = Some(fake_browser(
                url,
                "code=fake%2Bauth%2Fvalue&session_state=x",
            ));
            Ok(())
        },
        &|request: HttpRequest| {
            let params = chosen.borrow();
            assert_eq!(request.method(), "POST");
            assert_eq!(
                request.uri().to_string(),
                if microsoft {
                    "https://login.microsoftonline.com/common/oauth2/v2.0/token"
                } else {
                    "https://oauth2.googleapis.com/token"
                }
            );
            assert!(!request.headers().contains_key("Authorization"));
            assert!(request.uri().query().is_none());
            let body: BTreeMap<_, _> = form_urlencoded::parse(request.body())
                .into_owned()
                .collect();
            assert_eq!(body["client_id"], client_id);
            assert_eq!(body["redirect_uri"], params["redirect_uri"]);
            assert_eq!(body["grant_type"], "authorization_code");
            assert_eq!(body["code"], "fake+auth/value");
            assert_eq!(
                URL_SAFE_NO_PAD.encode(Sha256::digest(body["code_verifier"].as_bytes())),
                params["code_challenge"]
            );
            if microsoft || secret.is_empty() {
                assert!(!body.contains_key("client_secret"));
            } else {
                assert_eq!(body["client_secret"], SECRET);
            }
            ok_response(SESSION)
        },
        Duration::from_secs(3),
    )
    .unwrap();
    assert_eq!(token.access.as_str(), "sample-token");
    let mut reply = String::new();
    tab.unwrap().read_to_string(&mut reply).unwrap();
    assert!(reply.starts_with("HTTP/1.1 200 OK"));
    assert!(reply.contains("Cache-Control: no-store"));
    for secret in [
        "fake+auth",
        EMAIL,
        SECRET,
        "sample-token",
        &chosen.borrow()["state"],
    ] {
        assert!(!reply.contains(secret));
    }
}

#[test]
fn google_pkce_session() {
    check_flow(false, SECRET);
}

#[test]
fn google_public_client_without_desktop_secret() {
    check_flow(false, "");
}

#[test]
fn microsoft_public_client_ignores_any_secret_field() {
    check_flow(true, SECRET);
}

#[test]
fn distinct_session_state_and_proofs() {
    let mut seen = Vec::new();
    for _ in 0..2 {
        let registration = Registration::new(true, EMAIL, AZURE, "").unwrap();
        let result = sign_in(
            registration,
            false,
            |url| {
                let params = parameters(url);
                seen.push((params["state"].clone(), params["code_challenge"].clone()));
                Err("Synthetic browser closed".into())
            },
            &|_| ok_response(SESSION),
            Duration::from_secs(2),
        );
        assert_eq!(result.err().unwrap(), "Synthetic browser closed");
    }
    assert_ne!(seen[0].0, seen[1].0);
    assert_ne!(seen[0].1, seen[1].1);
}

#[test]
fn invalid_callbacks_do_not_consume_sign_in() {
    let registration = Registration::new(true, EMAIL, AZURE, "").unwrap();
    let result = sign_in(
        registration,
        false,
        |url| {
            let mut bad = url.clone();
            bad.query_pairs_mut()
                .clear()
                .append_pair("state", "old-session")
                .append_pair("redirect_uri", &parameters(url)["redirect_uri"]);
            let _ignore = fake_browser(&bad, "code=bad");
            let _tab = fake_browser(url, "code=good");
            Ok(())
        },
        &|request: HttpRequest| {
            assert!(request.body().windows(9).any(|s| s == b"code=good"));
            ok_response(SESSION)
        },
        Duration::from_secs(3),
    );
    assert_eq!(result.unwrap().access.as_str(), "sample-token");
}

#[test]
fn denial_is_terminal_and_redacted() {
    let used = Cell::new(false);
    let registration = Registration::new(false, EMAIL, GOOGLE, SECRET).unwrap();
    let result = sign_in(
        registration,
        false,
        |url| {
            let _tab = fake_browser(url, "error=access_denied&error_description=private-data");
            Ok(())
        },
        &|_| {
            used.set(true);
            ok_response(SESSION)
        },
        Duration::from_secs(2),
    );
    assert_eq!(result.err().unwrap(), REJECTED);
    assert!(!used.get());
}

#[test]
fn listener_expires_and_closes() {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let local = listener.local_addr().unwrap();
    let result = callback::wait(
        listener,
        &local.to_string(),
        &CsrfToken::new_random(),
        true,
        Duration::ZERO,
    );
    assert!(result.unwrap_err().contains("timed out"));
    assert!(TcpStream::connect_timeout(&local, Duration::from_millis(100)).is_err());
}

#[test]
fn provider_failures_are_redacted_and_tokens_are_validated() {
    for reply in [
        r#"{"access_token":"private","token_type":"xyz"}"#,
        r#"{"error":"private"}"#,
        r#"{"access_token":"","token_type":"Bearer"}"#,
        r#"{"access_token":"private\u0001payload","token_type":"Bearer"}"#,
        r#"{"access_token":"private","token_type":"Bearer","expires_in":0}"#,
        "private",
    ] {
        let registration = Registration::new(true, EMAIL, AZURE, "").unwrap();
        let result = sign_in(
            registration,
            false,
            |url| {
                let _tab = fake_browser(url, "code=approved");
                Ok(())
            },
            &|_| ok_response(reply.as_bytes()),
            Duration::from_secs(2),
        );
        assert_eq!(result.err().unwrap(), EXCHANGE_FAILED);
    }
}

#[test]
fn rejects_malformed_registration_before_browser_or_network() {
    for invalid in [
        "",
        "a@",
        "@test",
        "foo @example.org",
        "user@example.org\r\ncc:x",
        "a@b@c",
    ] {
        assert!(Registration::new(false, invalid, GOOGLE, SECRET).is_err());
    }
    assert!(Registration::new(false, EMAIL, AZURE, SECRET).is_err());
    assert!(Registration::new(true, EMAIL, GOOGLE, SECRET).is_err());
    assert!(
        Registration::new(
            false,
            EMAIL,
            "id.apps.googleusercontent.com.attacker.test",
            SECRET
        )
        .is_err()
    );
    assert!(Registration::new(false, EMAIL, GOOGLE, "a\nb").is_err());
    assert!(
        Registration::new(false, EMAIL, "https://a.apps.googleusercontent.com", SECRET).is_err()
    );
    assert!(Registration::new(true, EMAIL, "id/../redirect", "").is_err());
    assert_eq!(
        Registration::new(false, EMAIL, GOOGLE, "").unwrap().secret,
        ""
    );
    assert_eq!(
        Registration::new(true, EMAIL, AZURE, SECRET)
            .unwrap()
            .secret,
        ""
    );
}

#[test]
fn https_only_exchange_rejects_cleartext_before_connecting() {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    listener.set_nonblocking(true).unwrap();
    let request = oauth2::http::Request::builder()
        .method("POST")
        .uri(format!("http://{}/token", listener.local_addr().unwrap()))
        .body(b"synthetic".to_vec())
        .unwrap();
    assert!(exchange(&http_client().unwrap(), request).is_err());
    assert!(matches!(listener.accept(),Err(e) if e.kind()==io::ErrorKind::WouldBlock));
}

const INITIAL: &[u8] = br#"{"access_token":"sample-token","refresh_token":"initial","expires_in":3600,"token_type":"Bearer"}"#;
const ROTATED: &[u8] = br#"{"access_token":"new-access","refresh_token":"rotated","expires_in":3600,"token_type":"Bearer"}"#;

fn synthetic_session(microsoft: bool, renew: bool, response: &[u8]) -> Session {
    let id = if microsoft { AZURE } else { GOOGLE };
    let registration = Registration::new(microsoft, EMAIL, id, SECRET).unwrap();
    let grant = sign_in(
        registration,
        renew,
        |url| {
            let params = parameters(url);
            if microsoft {
                let scopes = if renew {
                    format!("{IMAP} {SMTP} offline_access")
                } else {
                    format!("{IMAP} {SMTP}")
                };
                assert_eq!(params["scope"], scopes);
                assert!(!params.contains_key("access_type"));
            } else {
                assert_eq!(params["scope"], GMAIL);
                assert_eq!(
                    params["access_type"],
                    if renew { "offline" } else { "online" }
                );
                assert_eq!(
                    params.get("prompt").map(String::as_str),
                    renew.then_some("consent")
                );
            }
            assert!(!url.as_str().contains(SECRET));
            let _tab = fake_browser(url, "code=accepted");
            Ok(())
        },
        &|_: HttpRequest| ok_response(response),
        Duration::from_secs(3),
    )
    .unwrap();
    Session::browser(registration, grant)
}

#[test]
fn renewal_is_opt_in_and_bound_to_mailbox_provider_and_method() {
    fn never(_: HttpRequest) -> io::Result<HttpResponse> {
        panic!("unexpected network call")
    }
    for ms in [true, false] {
        let password = Session::password(Zeroizing::new("temporary".to_owned()));
        assert!(password.obtain(Some(ms), EMAIL, &never).is_err());
        assert_eq!(
            password.credential(None, EMAIL).unwrap().as_str(),
            "temporary"
        );
        let session = synthetic_session(ms, false, INITIAL);
        assert!(session.obtain(None, EMAIL, &never).is_err());
        assert!(session.obtain(Some(!ms), EMAIL, &never).is_err());
        assert!(
            session
                .obtain(Some(ms), "wrong@example.invalid", &never)
                .is_err()
        );
        assert_eq!(
            session.credential(Some(ms), EMAIL).unwrap().as_str(),
            "sample-token"
        );
        session.simulate_sleep(Duration::from_secs(3601));
        assert!(session.obtain(Some(ms), EMAIL, &never).is_err());
        let declined = synthetic_session(ms, true, SESSION);
        assert_eq!(
            declined.obtain(Some(ms), EMAIL, &never).unwrap().as_str(),
            "sample-token"
        );
        declined.simulate_sleep(Duration::from_secs(3601));
        assert!(declined.obtain(Some(ms), EMAIL, &never).is_err());
    }
}

#[test]
fn both_providers_refresh_only_on_use_and_rotate_across_workers() {
    for ms in [true, false] {
        let session = synthetic_session(ms, true, INITIAL);
        let another = session.clone();
        let calls = Cell::new(0);
        let fake = |req: HttpRequest| {
            assert_eq!(
                req.uri().to_string(),
                if ms {
                    "https://login.microsoftonline.com/common/oauth2/v2.0/token"
                } else {
                    "https://oauth2.googleapis.com/token"
                }
            );
            assert_eq!(req.method(), "POST");
            assert!(req.uri().query().is_none());
            assert!(!req.headers().contains_key("Authorization"));
            let body: BTreeMap<_, _> = form_urlencoded::parse(req.body()).into_owned().collect();
            assert_eq!(body["client_id"], if ms { AZURE } else { GOOGLE });
            assert_eq!(
                body.get("client_secret").map(String::as_str),
                (!ms).then_some(SECRET)
            );
            assert_eq!(body["grant_type"], "refresh_token");
            assert_eq!(
                body["refresh_token"],
                if calls.get() == 0 {
                    "initial"
                } else {
                    "rotated"
                }
            );
            assert_eq!(body.len(), if ms { 3 } else { 4 });
            calls.set(calls.get() + 1);
            // Google commonly omits a replacement. Keep the last known token then.
            ok_response(if calls.get() == 1 { ROTATED } else { SESSION })
        };
        session.simulate_sleep(Duration::from_secs(3200));
        assert_eq!(
            session.obtain(Some(ms), EMAIL, &fake).unwrap().as_str(),
            "sample-token"
        );
        session.simulate_sleep(Duration::from_secs(345));
        assert!(session.obtain(Some(!ms), EMAIL, &fake).is_err());
        assert!(
            session
                .obtain(Some(ms), "other@example.invalid", &fake)
                .is_err()
        );
        assert_eq!(calls.get(), 0);
        assert_eq!(
            another.obtain(Some(ms), EMAIL, &fake).unwrap().as_str(),
            "new-access"
        );
        assert_eq!(
            session.obtain(Some(ms), EMAIL, &fake).unwrap().as_str(),
            "new-access"
        );
        assert_eq!(calls.get(), 1);
        for n in 2..=3 {
            another.simulate_sleep(Duration::from_secs(5000));
            assert_eq!(
                session.obtain(Some(ms), EMAIL, &fake).unwrap().as_str(),
                "sample-token"
            );
            assert_eq!(calls.get(), n);
        }
    }
}

#[test]
fn malformed_or_revoked_renewals_stop_and_redact_errors() {
    for response in [
        br#"{"error":"invalid_grant","error_description":"private details"}"#.as_slice(),
        br#"{"access_token":"private","refresh_token":"bad code","token_type":"Bearer","expires_in":3500}"#,
        br#"{"access_token":"private","token_type":"Bearer","expires_in":0}"#,
        br#"{"access_token":"private","token_type":"custom","expires_in":2500}"#,
        br#"{"refresh_token":"bad"}"#,
    ] {
        let session = synthetic_session(false, true, INITIAL);
        session.simulate_sleep(Duration::from_secs(3550));
        let result = session.obtain(Some(false), EMAIL, &|_| ok_response(response));
        assert_eq!(result.unwrap_err(), "Could not renew browser sign-in. Check your connection and choose Accounts → Reconnect.");
        let again = session.obtain(Some(false), EMAIL, &|_: HttpRequest| -> io::Result<HttpResponse> { panic!("reused failed grant") });
        assert!(again.unwrap_err().contains("Reconnect"));
    }
}

#[test]
fn simultaneous_workers_share_one_renewal() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let session = synthetic_session(true, true, INITIAL);
    session.simulate_sleep(Duration::from_secs(3601));
    let calls = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        let worker = || {
            let access = session
                .obtain(Some(true), EMAIL, &|_| {
                    calls.fetch_add(1, Ordering::SeqCst);
                    ok_response(ROTATED)
                })
                .unwrap();
            assert_eq!(access.as_str(), "new-access");
        };
        scope.spawn(worker);
        scope.spawn(worker);
    });
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

fn never_exchange(_: HttpRequest) -> io::Result<HttpResponse> {
    panic!("Unexpected token request")
}

#[test]
fn vault_password_binds_first_use_and_round_trips_only_for_the_exact_mailbox() {
    let password = Session::password(Zeroizing::new("temporary grouped password".into()));
    assert!(password.resumable());
    assert!(password.export_for_vault(None, EMAIL, "nonempty").is_err());
    assert!(
        password
            .export_for_vault(Some(false), EMAIL, GOOGLE)
            .is_err()
    );
    assert!(password.export_for_vault(None, " ", "").is_err());
    let saved = password.export_for_vault(None, EMAIL, "").unwrap();
    let other = "other@example.invalid";
    assert!(password.clone().credential(None, other).is_err());
    assert!(password.export_for_vault(None, other, "").is_err());
    assert!(Session::resume_from_vault(None, other, "", &saved).is_err());
    assert!(Session::resume_from_vault(None, EMAIL, "id", &saved).is_err());
    assert!(Session::resume_from_vault(Some(false), EMAIL, GOOGLE, &saved).is_err());
    assert!(Session::resume_from_vault(Some(true), EMAIL, AZURE, &saved).is_err());
    let restored = Session::resume_from_vault(None, EMAIL, "", &saved).unwrap();
    assert_eq!(
        restored.credential(None, EMAIL).unwrap().as_str(),
        "temporary grouped password"
    );
    assert!(
        restored
            .credential(None, "test+mail@EXAMPLE.INVALID")
            .is_err()
    );
    assert!(restored.credential(Some(false), EMAIL).is_err());
    assert!(restored.export_for_vault(None, other, "").is_err());
    assert_eq!(*restored.export_for_vault(None, EMAIL, "").unwrap(), *saved);
    for value in ["", " ", "a\0b", "p\r\n"] {
        let session = Session::password(Zeroizing::new(value.to_owned()));
        assert!(!session.resumable());
        assert!(session.export_for_vault(None, EMAIL, "").is_err());
    }
}

#[test]
fn vault_rejects_truncated_overlong_unrecognized_and_ambiguous_payloads_locally() {
    for ms in [false, true] {
        let id = if ms { AZURE } else { GOOGLE };
        let session = synthetic_session(ms, true, INITIAL);
        let payload = session.export_for_vault(Some(ms), EMAIL, id).unwrap();
        for n in 0..payload.len() {
            assert!(Session::restore(Some(ms), EMAIL, id, &payload[..n], &never_exchange).is_err());
        }
        let mut malformed = payload.to_vec();
        malformed.push(0);
        assert!(Session::restore(Some(ms), EMAIL, id, &malformed, &never_exchange).is_err());
        malformed.resize(2561, 0);
        assert!(Session::restore(Some(ms), EMAIL, id, &malformed, &never_exchange).is_err());
        for pos in [0, 2, 3, 4, 5, payload.len() - 1] {
            let mut altered = payload.to_vec();
            altered[pos] = 0xff;
            assert!(Session::restore(Some(ms), EMAIL, id, &altered, &never_exchange).is_err());
        }
        for (provider, email, id) in [
            (Some(ms), "other@example.invalid", id),
            (Some(ms), " test+mail@example.invalid", id),
            (Some(ms), EMAIL, " "),
            (Some(ms), EMAIL, ""),
            (
                Some(ms),
                EMAIL,
                if ms {
                    "12345678-9123-4567-89ab-cd0123456780"
                } else {
                    "another.apps.googleusercontent.com"
                },
            ),
            (None, EMAIL, ""),
            (Some(!ms), EMAIL, if ms { GOOGLE } else { AZURE }),
        ] {
            assert!(session.export_for_vault(provider, email, id).is_err());
            assert!(Session::restore(provider, email, id, &payload, &never_exchange).is_err());
        }
    }
}

#[test]
fn vault_resumes_at_the_fixed_endpoint_and_exports_rotation_without_bearers() {
    for ms in [false, true] {
        let id = if ms { AZURE } else { GOOGLE };
        let session = synthetic_session(ms, true, INITIAL);
        session.simulate_sleep(Duration::from_secs(6000));
        assert!(session.resumable());
        let mut blob = session.export_for_vault(Some(ms), EMAIL, id).unwrap();
        assert!(!blob.windows(12).any(|s| s == b"sample-token"));
        for (old, access, reply) in [
            ("initial", "new-access", ROTATED),
            ("rotated", "sample-token", SESSION),
            ("rotated", "sample-token", SESSION),
        ] {
            let calls = Cell::new(0);
            let restored = Session::restore(Some(ms), EMAIL, id, &blob, &|req: HttpRequest| {
                assert_eq!(req.method(), "POST");
                assert_eq!(
                    req.uri().to_string(),
                    if ms {
                        "https://login.microsoftonline.com/common/oauth2/v2.0/token"
                    } else {
                        "https://oauth2.googleapis.com/token"
                    }
                );
                let params: BTreeMap<_, _> =
                    form_urlencoded::parse(req.body()).into_owned().collect();
                assert_eq!(params["refresh_token"], old);
                assert_eq!(params["grant_type"], "refresh_token");
                assert_eq!(params["client_id"], id);
                assert_eq!(
                    params.get("client_secret").map(String::as_str),
                    (!ms).then_some(SECRET)
                );
                assert!(
                    !params.contains_key("authorization_code") && !params.contains_key("scope")
                );
                calls.set(calls.get() + 1);
                ok_response(reply)
            })
            .unwrap();
            assert!(restored.resumable());
            assert_eq!(calls.get(), 1);
            assert_eq!(
                restored
                    .obtain(Some(ms), EMAIL, &never_exchange)
                    .unwrap()
                    .as_str(),
                access
            );
            blob = restored.export_for_vault(Some(ms), EMAIL, id).unwrap();
            assert!(!blob.windows(access.len()).any(|s| s == access.as_bytes()));
            assert!(blob.ends_with(b"rotated"));
        }
    }
}

#[test]
fn vault_requires_a_renewable_session_and_a_valid_fresh_grant() {
    for ms in [true, false] {
        let id = if ms { AZURE } else { GOOGLE };
        for s in [
            synthetic_session(ms, false, INITIAL),
            synthetic_session(ms, true, SESSION),
        ] {
            assert!(!s.resumable());
            assert!(s.export_for_vault(Some(ms), EMAIL, id).is_err());
        }
        let payload = synthetic_session(ms, true, INITIAL)
            .export_for_vault(Some(ms), EMAIL, id)
            .unwrap();
        for response in [
            br#"{"error":"invalid_grant","error_description":"private"}"#.as_slice(),
            br#"{"access_token":"private","token_type":"Bearer","expires_in":0}"#,
            br#"{"access_token":"private","token_type":"Bearer"}"#,
            br#"{"access_token":"private","refresh_token":"private","expires_in":3600,"token_type":"Bearer"}"#,
            br#"{"access_token":"initial","token_type":"Bearer","expires_in":20}"#,
        ] {
            let error = Session::restore(Some(ms), EMAIL, id, &payload, &|_|ok_response(response)).err().unwrap();
            assert!(!error.contains("private") && !error.contains("initial") && !error.contains(SECRET));
        }
    }
}

#[test]
fn vault_capacity_reserves_a_binding_and_never_truncates() {
    let sample = Session::password(Zeroizing::new("p".into()));
    let overhead = sample.export_for_vault(None, EMAIL, "").unwrap().len() - 1;
    let room = 2560 - 32 - overhead;
    let fits = Session::password(Zeroizing::new("p".repeat(room)));
    let blob = fits.export_for_vault(None, EMAIL, "").unwrap();
    assert_eq!(blob.len(), 2528);
    assert!(fits.resumable());
    let over = Session::password(Zeroizing::new("p".repeat(room + 1)));
    assert!(over.credential(None, EMAIL).is_ok());
    assert!(!over.resumable());
    assert!(over.export_for_vault(None, EMAIL, "").is_err());
    let large = br#"{"access_token":"temporary","refresh_token":"sample","expires_in":3600,"token_type":"Bearer"}"#;
    let encoded = String::from_utf8_lossy(large).replace("sample", &"X".repeat(2528));
    let google = synthetic_session(false, true, encoded.as_bytes());
    assert!(!google.resumable());
    assert!(google.export_for_vault(Some(false), EMAIL, GOOGLE).is_err());
}

#[test]
fn vault_removal_happens_immediately_before_the_first_rotation() {
    let calls = Cell::new(0);
    let account = synthetic_session(false, true, INITIAL);
    let other = account.clone();
    assert!(
        account
            .obtain_with(Some(false), EMAIL, &never_exchange, || panic!("too early"))
            .is_ok()
    );
    let app = Session::password(Zeroizing::new("temporary".to_owned()));
    assert!(
        app.credential_before_renew(None, EMAIL, || panic!("password grant"))
            .is_ok()
    );
    account.simulate_sleep(Duration::from_secs(3601));
    assert!(
        account
            .obtain_with(Some(true), EMAIL, &never_exchange, || panic!(
                "wrong provider"
            ))
            .is_err()
    );
    let error = account
        .credential_before_renew(Some(false), EMAIL, || Err("private".into()))
        .unwrap_err();
    assert!(!error.contains("private"));
    assert!(account.resumable());
    let transport = |_: HttpRequest| {
        assert_eq!(calls.get(), 1);
        calls.set(2);
        ok_response(ROTATED)
    };
    let value = account
        .obtain_with(Some(false), EMAIL, &transport, || {
            assert_eq!(calls.get(), 0);
            calls.set(1);
            Ok(())
        })
        .unwrap();
    assert_eq!(value.as_str(), "new-access");
    assert_eq!(calls.get(), 2);
    let fresh = other.export_for_vault(Some(false), EMAIL, GOOGLE).unwrap();
    assert!(fresh.ends_with(b"rotated"));
    assert!(
        other
            .obtain_with(Some(false), EMAIL, &never_exchange, || panic!(
                "duplicate retirement"
            ))
            .is_ok()
    );
    other.simulate_sleep(Duration::from_secs(3601));
    let refused = other.obtain_with(
        Some(false),
        EMAIL,
        &|_| ok_response(br#"{"error":"invalid_grant"}"#),
        || {
            calls.set(3);
            Ok(())
        },
    );
    assert!(refused.is_err());
    assert_eq!(calls.get(), 3);
    assert!(!account.resumable());
    assert!(
        account
            .export_for_vault(Some(false), EMAIL, GOOGLE)
            .is_err()
    );
}

#[test]
fn vault_bundled_identity_must_match_the_build_without_a_runtime_override() {
    for ms in [true, false] {
        let registration = Registration::new(ms, EMAIL, "", "");
        let fake = Registration {
            microsoft: ms,
            email: EMAIL,
            id: if ms { AZURE } else { GOOGLE },
            bundled: true,
            secret: "",
        };
        if let Ok(app) = registration {
            let grant = session::Grant::checked(
                serde_json::from_slice(INITIAL).unwrap(),
                session::Issued::now(),
                true,
            )
            .unwrap();
            let browser = Session::browser(app, grant);
            let payload = browser.export_for_vault(Some(ms), EMAIL, "").unwrap();
            assert!(browser.export_for_vault(Some(ms), EMAIL, app.id).is_err());
            assert!(Session::restore(Some(ms), EMAIL, app.id, &payload, &never_exchange).is_err());
            assert!(
                Session::restore(Some(ms), EMAIL, "", &payload, &|_| ok_response(SESSION)).is_ok()
            );
            let mut mismatch = payload.to_vec();
            mismatch[6 + EMAIL.len() + 2] ^= 1;
            assert!(Session::restore(Some(ms), EMAIL, "", &mismatch, &never_exchange).is_err());
        } else {
            let grant = session::Grant::checked(
                serde_json::from_slice(INITIAL).unwrap(),
                session::Issued::now(),
                true,
            )
            .unwrap();
            let browser = Session::browser(fake, grant);
            assert!(browser.export_for_vault(Some(ms), EMAIL, "").is_err());
            let mut payload = synthetic_session(ms, true, INITIAL)
                .export_for_vault(Some(ms), EMAIL, fake.id)
                .unwrap();
            payload[3] = payload[3].to_ascii_lowercase();
            assert!(Session::restore(Some(ms), EMAIL, "", &payload, &never_exchange).is_err());
            assert!(Session::restore(Some(ms), EMAIL, fake.id, &payload, &never_exchange).is_err());
        }
    }
}

#[test]
fn separate_calendar_consent_is_read_only_with_pkce_and_no_saved_renewal() {
    for ms in [true, false] {
        let id = if ms { AZURE } else { GOOGLE };
        let registration = Registration::new(ms, EMAIL, id, SECRET).unwrap();
        let challenge = RefCell::new(String::new());
        let access = interactive(
            registration,
            Permission::Calendar,
            |url| {
                let params = parameters(url);
                assert_eq!(params["prompt"], "select_account");
                assert_eq!(params["code_challenge_method"], "S256");
                challenge.replace(params["code_challenge"].clone());
                assert_eq!(params["login_hint"], EMAIL);
                let scopes = params["scope"].split_ascii_whitespace().collect::<Vec<_>>();
                assert_eq!(scopes, calendar::scopes(ms));
                assert!(
                    !scopes
                        .iter()
                        .any(|s| [IMAP, SMTP, GMAIL, "offline_access"].contains(s))
                );
                if ms {
                    assert_eq!(
                        scopes,
                        [
                            "https://graph.microsoft.com/User.Read",
                            "https://graph.microsoft.com/Calendars.ReadBasic"
                        ]
                    );
                    assert!(!params.contains_key("access_type"));
                } else {
                    assert_eq!(
                        scopes,
                        [
                            "openid",
                            "email",
                            "https://www.googleapis.com/auth/calendar.events.owned.readonly"
                        ]
                    );
                    assert_eq!(params["access_type"], "online");
                }
                let _tab = fake_browser(url, "code=approved");
                Ok(())
            },
            &|request: HttpRequest| {
                assert_eq!(
                    request.uri().to_string(),
                    token_url(ms).unwrap().url().to_string()
                );
                let form: BTreeMap<_, _> = form_urlencoded::parse(request.body())
                    .into_owned()
                    .collect();
                assert_eq!(form["client_id"], id);
                assert_eq!(form["grant_type"], "authorization_code");
                assert_eq!(
                    URL_SAFE_NO_PAD.encode(Sha256::digest(form["code_verifier"].as_bytes())),
                    *challenge.borrow()
                );
                ok_response(INITIAL)
            },
            Duration::from_secs(3),
        )
        .unwrap();
        assert_eq!(access.access.as_str(), "sample-token");
        // Even a provider that unexpectedly supplied a refresh grant cannot
        // make this browser exchange resumable, including in the host vault.
        assert!(!Session::browser(registration, access).resumable());
    }
}
