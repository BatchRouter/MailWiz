//! Reviewed, opt-in MIME alternatives. Only static markup emitted here can become HTML.
use super::{Account, MAX_MESSAGE, OutgoingFile, message_with_format, send_mail};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Style {
    Text,
    Title,
    Bullet,
    Quote,
    Bold,
    Italic,
}

/// Limited, non-recursive line and span vocabulary shared by preview and submission.
/// Unrecognized syntax, including all raw HTML, stays visible as literal text.
pub fn spans(mut line: &str, mut emit: impl FnMut(Style, &str)) {
    for (marker, kind) in [
        ("# ", Style::Title),
        ("- ", Style::Bullet),
        ("> ", Style::Quote),
    ] {
        if let Some(text) = line.strip_prefix(marker) {
            emit(kind, text);
            return;
        }
    }
    while let Some(index) = line.find(['*', '_']) {
        emit(Style::Text, &line[..index]);
        line = &line[index..];
        let (token, style) = if line.starts_with("**") {
            ("**", Style::Bold)
        } else if line.starts_with('_') {
            ("_", Style::Italic)
        } else {
            emit(Style::Text, "*");
            line = &line[1..];
            continue;
        };
        let Some((inner, rest)) = line[token.len()..].split_once(token) else {
            // Finish this line as literal text to keep pathological input linear.
            break;
        };
        if inner.is_empty() || inner.trim() != inner {
            emit(Style::Text, &line[..inner.len() + 2 * token.len()]);
        } else {
            emit(style, inner);
        }
        line = rest;
    }
    emit(Style::Text, line);
}

pub(super) fn html(body: &str) -> Result<String, String> {
    let mut out = String::new();
    for line in body.lines() {
        spans(line, |style, text| {
            let (start, end) = match style {
                Style::Text => ("", ""),
                Style::Title => ("<h2>", "</h2>"),
                Style::Bullet => ("&#8226; ", ""),
                Style::Quote => ("<blockquote>", "</blockquote>"),
                Style::Bold => ("<strong>", "</strong>"),
                Style::Italic => ("<em>", "</em>"),
            };
            out.push_str(start);
            for c in text.chars() {
                match c {
                    '&' => out.push_str("&amp;"),
                    '<' => out.push_str("&lt;"),
                    '>' => out.push_str("&gt;"),
                    '"' => out.push_str("&quot;"),
                    '\'' => out.push_str("&#39;"),
                    '\r' => out.push_str("<br>"),
                    _ => out.push(c),
                }
            }
            out.push_str(end);
        });
        out.push_str("<br>\r\n");
        if out.len() > MAX_MESSAGE {
            return Err("Formatted message too large. Shorten it or choose plain text.".into());
        }
    }
    Ok(out)
}

#[allow(clippy::too_many_arguments)]
pub fn validate_with_format(
    from: &str,
    to: &str,
    cc: &str,
    bcc: &str,
    subject: &str,
    body: &str,
    files: &[OutgoingFile],
    formatted: bool,
) -> Result<(), String> {
    message_with_format(from, to, cc, bcc, subject, body, files, formatted).map(drop)
}

#[allow(clippy::too_many_arguments)]
pub fn send_with_format(
    account: &Account,
    secret: &str,
    to: &str,
    cc: &str,
    bcc: &str,
    subject: &str,
    body: &str,
    files: &[OutgoingFile],
    formatted: bool,
) -> Result<(), String> {
    let mail = message_with_format(&account.email, to, cc, bcc, subject, body, files, formatted)?;
    send_mail(account, secret, mail)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_constant_tags_can_reach_html() {
        let input = "# <style>\n- <img src='http://test.invalid'>\n> **hello**\n**Hej & 世界** _test_ <script>\"'&";
        let result = html(input).unwrap();
        assert_eq!(
            result,
            "<h2>&lt;style&gt;</h2><br>\r\n&#8226; &lt;img src=&#39;http://test.invalid&#39;&gt;<br>\r\n<blockquote>**hello**</blockquote><br>\r\n<strong>Hej &amp; 世界</strong> <em>test</em> &lt;script&gt;&quot;&#39;&amp;<br>\r\n"
        );
        assert_eq!(html("**oops &<").unwrap(), "**oops &amp;&lt;<br>\r\n");
        assert!(html(&"<".repeat(MAX_MESSAGE / 4 + 1)).is_err());
    }
    #[test]
    fn formatted_alternatives_keep_plain_fallback_private_bcc_and_snapshots() {
        for with_files in [false, true] {
            let files: Vec<_> = with_files
                .then(|| OutgoingFile::from_bytes("fixture.txt", vec![1, 2, 3]).unwrap())
                .into_iter()
                .collect();
            let mail = message_with_format(
                "a@example.invalid",
                "b@example.invalid",
                "",
                "hidden@example.invalid",
                "Topic",
                "**Test**",
                &files,
                true,
            )
            .unwrap();
            assert_eq!(mail.envelope().to().len(), 2);
            let wire = String::from_utf8(mail.formatted()).unwrap();
            assert!(!wire.contains("hidden@example.invalid"));
            assert!(wire.contains("multipart/alternative"));
            assert!(wire.contains("text/plain") && wire.contains("text/html"));
            assert!(wire.contains("**Test**") && wire.contains("<strong>Test</strong>"));
            assert_eq!(wire.contains("multipart/mixed"), with_files);
            assert_eq!(wire.contains("fixture.txt"), with_files);
        }
    }
}
