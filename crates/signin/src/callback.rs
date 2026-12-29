//! One short-lived browser callback listener per authorization request.
use oauth2::{AuthorizationCode, CsrfToken, url::form_urlencoded};
use std::io::{self, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::time::{Duration, Instant};

const LIMIT: usize = 16 * 1024;
const WAIT: Duration = Duration::from_secs(2);

enum Callback {
    Code(AuthorizationCode),
    Declined,
    Ignore,
}

fn issuer_matches(microsoft: bool, issuer: &str) -> bool {
    if !microsoft {
        return issuer == "https://accounts.google.com";
    }
    issuer
        .strip_prefix("https://login.microsoftonline.com/")
        .and_then(|v| v.strip_suffix("/v2.0"))
        .is_some_and(|tenant| tenant == "common" || super::valid_id(true, tenant))
}

fn parse(bytes: &[u8], authority: &str, state: &CsrfToken, microsoft: bool) -> Callback {
    let mut headers = [httparse::EMPTY_HEADER; 64];
    let mut request = httparse::Request::new(&mut headers);
    if request.parse(bytes) != Ok(httparse::Status::Complete(bytes.len()))
        || request.method != Some("GET")
        || request.version != Some(1)
    {
        return Callback::Ignore;
    }
    let mut hosts = request
        .headers
        .iter()
        .filter(|h| h.name.eq_ignore_ascii_case("host"));
    if hosts.next().map(|h| h.value) != Some(authority.as_bytes()) || hosts.next().is_some() {
        return Callback::Ignore;
    }
    let Some(query) = request.path.and_then(|s| s.strip_prefix("/?")) else {
        return Callback::Ignore;
    };
    // This listener consumes exactly one bodyless redirect per connection.
    // Reject framing headers and malformed escapes before form decoding.
    if request.headers.iter().any(|header| {
        header.name.eq_ignore_ascii_case("transfer-encoding")
            || header.name.eq_ignore_ascii_case("content-length")
    }) || query.contains('#')
        || query.split('%').skip(1).any(|part| {
            part.as_bytes()
                .get(..2)
                .is_none_or(|hex| !hex.iter().all(u8::is_ascii_hexdigit))
        })
    {
        return Callback::Ignore;
    }
    let (mut code, mut returned_state, mut error, mut issuer) = (None, None, None, None);
    for (name, value) in form_urlencoded::parse(query.as_bytes()) {
        let field = match name.as_ref() {
            "code" => &mut code,
            "state" => &mut returned_state,
            "error" => &mut error,
            "iss" => &mut issuer,
            _ => continue,
        };
        if field.replace(value.into_owned()).is_some() {
            return Callback::Ignore;
        }
    }
    if returned_state.map(CsrfToken::new).as_ref() != Some(state)
        || issuer.is_some_and(|v| !issuer_matches(microsoft, &v))
    {
        return Callback::Ignore;
    }
    match (code, error) {
        (Some(code), None)
            if !code.is_empty()
                && code.len() <= 8192
                && code.bytes().all(|c| c.is_ascii_graphic()) =>
        {
            Callback::Code(AuthorizationCode::new(code))
        }
        (None, Some(_)) => Callback::Declined,
        _ => Callback::Ignore,
    }
}

fn receive(
    socket: &mut TcpStream,
    authority: &str,
    state: &CsrfToken,
    microsoft: bool,
    deadline: Instant,
) -> io::Result<Callback> {
    let mut request = [0; LIMIT];
    let mut length = 0;
    while length < LIMIT {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            break;
        }
        socket.set_read_timeout(Some(remaining))?;
        let n = socket.read(&mut request[length..])?;
        if n == 0 {
            break;
        }
        let start = length.saturating_sub(3);
        length += n;
        if request[start..length].windows(4).any(|s| s == b"\r\n\r\n") {
            return Ok(parse(&request[..length], authority, state, microsoft));
        }
    }
    Ok(Callback::Ignore)
}

fn respond(socket: &mut TcpStream, outcome: &Callback) {
    let (status, text) = match outcome {
        Callback::Code(_) => (
            "200 OK",
            "Return to MailWiz to finish signing in. You can close this tab.",
        ),
        Callback::Declined => ("200 OK", super::REJECTED),
        Callback::Ignore => (
            "400 Bad Request",
            "This request did not match a pending MailWiz sign-in.",
        ),
    };
    if socket
        .set_write_timeout(Some(Duration::from_millis(300)))
        .is_err()
    {
        return;
    }
    let _ = write!(
        socket,
        "HTTP/1.1 {status}\r\nConnection: close\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nContent-Security-Policy: default-src 'none'; frame-ancestors 'none'\r\nX-Content-Type-Options: nosniff\r\n\r\n{text}",
        text.len()
    );
}

pub(super) fn wait(
    listener: TcpListener,
    authority: &str,
    state: &CsrfToken,
    microsoft: bool,
    timeout: Duration,
) -> Result<AuthorizationCode, String> {
    const LOCAL_ERROR: &str = "The local sign-in listener stopped. Try again.";
    listener.set_nonblocking(true).map_err(|_| LOCAL_ERROR)?;
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        match listener.accept() {
            Ok((mut socket, peer)) if peer.ip().is_loopback() => {
                if socket.set_nonblocking(false).is_err() {
                    continue;
                }
                let Ok(outcome) = receive(
                    &mut socket,
                    authority,
                    state,
                    microsoft,
                    deadline.min(Instant::now() + WAIT),
                ) else {
                    continue;
                };
                respond(&mut socket, &outcome);
                match outcome {
                    Callback::Code(code) => return Ok(code),
                    Callback::Declined => return Err(super::REJECTED.into()),
                    Callback::Ignore => {}
                }
            }
            Ok(_) => {}
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(25))
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => return Err(LOCAL_ERROR.into()),
        }
    }
    Err("Sign-in timed out. Start a new sign-in and finish it within three minutes.".into())
}
#[cfg(test)]
mod tests {
    use super::*;
    const HOST: &str = "localhost:31031";

    #[test]
    fn reject_ambiguous_malformed_or_wrong_callbacks() {
        let expected = CsrfToken::new("one".into());
        for packet in [
            "GET /?state=one&code=ok HTTP/1.1\r\nHost: wrong:31031",
            "GET /?state=one&code=ok HTTP/1.1\r\nHost: localhost:31031\r\nHost: localhost:31031",
            "GET /?state=one&code=ok HTTP/1.1\r\nHost: localhost:31031\r\nContent-Length: 4",
            "GET /?state=one&code=ok HTTP/1.1\r\nHost: localhost:31031\r\nTransfer-Encoding: chunked",
            "GET /?state=one&code=bad% HTTP/1.1\r\nHost: localhost:31031",
            "GET /?state=one&code=bad%0x HTTP/1.1\r\nHost: localhost:31031",
            "GET /?state=one&code=ok HTTP/1.1",
            "POST /?state=one&code=ok HTTP/1.1\r\nHost: localhost:31031",
            "GET http://localhost:31031/?state=one&code=ok HTTP/1.1\r\nHost: localhost:31031",
            "GET //wrong.example/?state=one&code=ok HTTP/1.1\r\nHost: localhost:31031",
            "GET /callback?state=one&code=ok HTTP/1.1\r\nHost: localhost:31031",
            "GET /?state=wrong&code=ok HTTP/1.1\r\nHost: localhost:31031",
            "GET /?code=ok HTTP/1.1\r\nHost: localhost:31031",
            "GET /?state=one&state=two&code=ok HTTP/1.1\r\nHost: localhost:31031",
            "GET /?state=one&code=ok&code=bad HTTP/1.1\r\nHost: localhost:31031",
            "GET /?state=one&code=ok&error=bad HTTP/1.1\r\nHost: localhost:31031",
            "GET /?state=one&code=ok&iss=https://accounts.google.com HTTP/1.1\r\nHost: localhost:31031",
            "GET /?state=one&code=bad%0d%0a HTTP/1.1\r\nHost: localhost:31031",
            "GET /?state=one&code= HTTP/1.1\r\nHost: localhost:31031",
            "GET /?state=one&error=denied&error=other HTTP/1.1\r\nHost: localhost:31031",
        ] {
            let request = format!("{packet}\r\n\r\n");
            assert!(
                matches!(
                    parse(request.as_bytes(), HOST, &expected, true),
                    Callback::Ignore
                ),
                "{packet}"
            );
        }
    }

    #[test]
    fn issuer_matches_selected_provider() {
        assert!(issuer_matches(false, "https://accounts.google.com"));
        assert!(!issuer_matches(true, "https://accounts.google.com"));
        assert!(!issuer_matches(
            false,
            "https://accounts.google.com.other.test"
        ));
        assert!(issuer_matches(
            true,
            "https://login.microsoftonline.com/12345678-1234-1234-1234-123456789abc/v2.0"
        ));
        assert!(!issuer_matches(
            true,
            "https://login.microsoftonline.com/rogue/v2.0"
        ));
    }
}
