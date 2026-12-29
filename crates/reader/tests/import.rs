use mailwiz_reader::decode_json;
use serde_json::Value;

fn read(raw: &[u8]) -> Value {
    serde_json::from_slice(&decode_json(raw)).unwrap()
}

fn one(raw: &[u8]) -> Value {
    let messages = read(raw);
    assert_eq!(messages.as_array().map(Vec::len), Some(1), "{messages}");
    messages[0].clone()
}

#[test]
fn conversation_hints_are_validated_and_bounded() {
    let history = (0..35)
        .map(|i| format!("<id-{i}@example.test>"))
        .collect::<Vec<_>>()
        .join("\r\n ");
    let raw = format!(
        "Subject: Thread\r\nReferences: {history}\r\nIn-Reply-To: <id-34@example.test>\r\n\r\nHi"
    );
    let msg = one(raw.as_bytes());
    assert_eq!(msg["references"].as_array().unwrap().len(), 32);
    assert_eq!(msg["references"][0], "id-3@example.test");
    assert_eq!(msg["in_reply_to"], "id-34@example.test");
    let ambiguous = one(b"Subject: Thread\r\nIn-Reply-To: <one@test> <two@test>\r\nReferences: <bad> <a @test> <ok@example.test>\r\n\r\nHello");
    assert!(ambiguous.get("in_reply_to").is_none());
    assert_eq!(
        ambiguous["references"],
        serde_json::json!(["ok@example.test"])
    );
}

#[test]
fn rich_annotations_follow_unicode_boundaries_and_keep_nested_text() {
    let msg = one(
        "Subject: Notes\r\nContent-Type: text/html; charset=utf-8\r\n\r\n \
        <h1>Grön 🌿</h1><p>Here <b>bold</b> <i>slanted</i></p><blockquote>quote</blockquote>\
        <pre>code</pre><table><tr><th>Title</th><td>Cell</td></tr></table>\
        <a href='https://actual.example.test/path'>https://label.example.test</a>\
        <a href='https://name:secret@example.test/'>credentials</a>\
        <a href='file:///system'>file</a>"
            .as_bytes(),
    );
    let body = msg["body"].as_str().unwrap();
    assert!(!body.contains("secret"));
    let mut previous = 0;
    let mut styles = Vec::new();
    for run in msg["blocks"].as_array().unwrap() {
        let start = run["start"].as_u64().unwrap() as usize;
        let end = run["end"].as_u64().unwrap() as usize;
        assert!(start >= previous && start < end);
        styles.push((run["style"].as_str().unwrap(), body[start..end].trim()));
        previous = end;
    }
    for pair in [
        ("heading", "Grön 🌿"),
        ("strong", "bold"),
        ("emphasis", "slanted"),
        ("quote", "quote"),
        ("code", "code"),
        ("cell", "Cell"),
        ("destination", "https://actual.example.test/path"),
    ] {
        assert!(styles.contains(&pair), "{styles:?}");
    }
    let links = msg["links"].as_array().unwrap();
    assert_eq!(links.len(), 3);
    for (link, wanted) in links.iter().zip([
        "https://actual.example.test/path",
        "link omitted",
        "link omitted",
    ]) {
        let start = link["start"].as_u64().unwrap() as usize;
        let end = link["end"].as_u64().unwrap() as usize;
        assert_eq!(&body[start..end], wanted);
    }
}

#[test]
fn annotation_limits_preserve_the_readable_text() {
    let raw = format!(
        "Subject: Many\nContent-Type: text/html\n\n{}Finally",
        "<b>A</b><a href='https://example.test/'>B</a>".repeat(600)
    );
    let msg = one(raw.as_bytes());
    assert_eq!(msg["blocks"].as_array().unwrap().len(), 1024);
    assert_eq!(msg["links"].as_array().unwrap().len(), 64);
    assert!(msg["body"].as_str().unwrap().ends_with("Finally"));
}

#[test]
fn only_small_plain_text_parts_provide_inert_previews() {
    let mut raw = String::from(
        "Subject: Files\r\nContent-Type: multipart/mixed; boundary=x\r\n\r\n--x\r\nContent-Type: text/plain\r\n\r\nBody",
    );
    let large = "L".repeat(12 * 1024 + 1);
    for (mime, data) in [
        ("text/html", "<a href='https://example.test/'>HTML</a>"),
        ("text/plain", "Read\r\nthis\u{202e}!"),
        ("text/plain", large.as_str()),
        ("application/octet-stream", "BINARY"),
    ] {
        raw.push_str(&format!("\r\n--x\r\nContent-Type: {mime}; charset=utf-8\r\nContent-Disposition: attachment; filename=sample.txt\r\n\r\n{data}"));
    }
    raw.push_str("\r\n--x--\r\n");
    let msg = one(raw.as_bytes());
    assert_eq!(msg["attachments"].as_array().unwrap().len(), 4);
    assert_eq!(
        msg["previews"],
        serde_json::json!([{"part":1,"text":"Read\nthis!"}])
    );
    assert_eq!(msg["body"], "Body");
    assert!(!msg.to_string().contains("BINARY"));
}

#[test]
fn legacy_headers_and_body_keep_the_actual_sender_and_encoding() {
    let msg = one(b"From: =?utf-8?B?SsO2cmc=?= <j@example.test>\r\n\
        To: team@example.test, work@example.test\r\n\
        Subject: =?ISO-8859-1?Q?Caf=E9?=\r\n\
        \t=?utf-8?Q?_plans?=\r\n\
        Message-ID: <a@example.test>\r\n\
        Date: Fri, 21 Nov 1997 09:55:06 -0600\r\n\
        Content-Type: text/plain; charset=windows-1252\r\n\
        Content-Transfer-Encoding: quoted-printable\r\n\r\n\
        Price: =8010\r\nVisit this =\r\nweek.\r\n");
    assert_eq!(msg["from"], "Jörg <j@example.test>");
    assert_eq!(msg["subject"], "Café plans");
    assert_eq!(msg["to"], "team@example.test, work@example.test");
    assert_eq!(msg["id"], "a@example.test");
    assert_eq!(msg["date"], "1997-11-21T09:55:06-06:00");
    assert_eq!(msg["body"], "Price: €10\nVisit this week.");
    assert_eq!(msg["html"], false);
}

#[test]
fn display_fields_are_separate_from_single_reply_candidates() {
    let msg = one(b"From: \"Doe, Jane\" <jane@example.test>\r\n\
        Reply-To: Help Desk\r\n\t<support+case@example.test>\r\n\
        Cc: Tim <tim@example.test>, sam@example.test\r\n\r\nHello");
    assert_eq!(msg["from_addr"], "jane@example.test");
    assert_eq!(msg["reply_to"], "support+case@example.test");
    assert_eq!(msg["cc"], "Tim <tim@example.test>, sam@example.test");

    let absent = one(b"From: jane@example.test\n\nHi");
    assert!(absent["reply_to"].is_null());
    assert_eq!(absent["from_addr"], "jane@example.test");
    assert_eq!(one(b"Subject: hi\n\nHello")["from_addr"], "");
    let list = (0..35)
        .map(|i| format!("cc{i}@example.test"))
        .collect::<Vec<_>>()
        .join(", ");
    let msg = one(format!("Cc: {list}\n\nHi").as_bytes());
    assert_eq!(msg["cc"].as_str().unwrap().split(", ").count(), 32);
}

#[test]
fn ambiguous_or_changed_headers_require_manual_address_entry() {
    let overlong = format!("{}@example.test", "x".repeat(321));
    for name in ["From", "Reply-To"] {
        let key = if name == "From" {
            "from_addr"
        } else {
            "reply_to"
        };
        for value in [
            "",
            "unknown",
            "a..b@example.test",
            "a@bad-.example",
            "a@b@example.test",
            "a@example..test",
            "a@example.test, broken",
            "team: jane@example.test;",
            "a@example.test, b@example.test",
            "a@example.test,",
            "a@example.test <b@example.test>",
            "A <a@example.test> more",
            "A <a@example.test> <b@example.test>",
            "ab\u{200b}c@example.test",
            "ab\u{202e}c@example.test",
            "ab\u{2060}c@example.test",
            &overlong,
            &format!("jane@example.test\r\n{name}: jane@example.test"),
        ] {
            let raw = format!("Subject: Hello\r\n{name}: {value}\r\n\r\nMessage");
            let msg = one(raw.as_bytes());
            assert_eq!(msg[key], "", "unexpected candidate for {name} {value:?}");
        }
    }
}

#[test]
fn html_is_inert_readable_text_with_both_label_and_true_target() {
    let msg = one(br#"Subject: Safety
Content-Type: text/html; charset=UTF-8

<!doctype html><html><head><title>hidden title</title><style>body{display:none}</style></head>
<body><h1>Read &amp; review</h1><p>Hello <em>Ada</em>!</p>
<script>fetch("https://pixel.example.test")</script>
<img width="1" height="1" src="https://pixel.example.test" alt="tracking">
<span hidden><b>bait</b></span><i style="DISPLAY: none !important">hidden words</i>
<a href="https://actual.example.test/path?a=1&amp;b=2">https://label.example.test</a>
<a href="javascript:alert(1)">pay</a>
<ul><li>One<li>Two</ul>
<img src="file:///ignored.png" alt="Quarterly chart">
<svg><script>alert()</script></svg>
<form action="https://pixel.example.test"><input type=password><button>Send</button></form>
</body></html>"#);
    assert_eq!(msg["html"], true);
    let s = msg["body"].as_str().unwrap();
    for good in [
        "Read & review",
        "Hello Ada!",
        "• One\n• Two",
        "https://label.example.test [https://actual.example.test/path?a=1&b=2]",
        "pay [link omitted]",
        "[Image: Quarterly chart]",
    ] {
        assert!(s.contains(good), "{s:?} is missing {good}");
    }
    for bad in [
        "title",
        "bait",
        "hidden words",
        "pixel",
        "fetch",
        "script",
        "alert",
        "tracking",
        "file:",
        "password",
        "Send",
        "display:none",
    ] {
        assert!(!s.contains(bad), "{s:?} contains {bad}");
    }
}

#[test]
fn mixed_parts_prefer_plain_and_return_only_inert_file_metadata() {
    let msg = one(br#"Subject: Mixed
Content-Type: multipart/mixed; boundary=outer

--outer
Content-Type: multipart/alternative; boundary=inner

--inner
Content-Type: text/plain
Content-Transfer-Encoding: base64

SGVsbG8=
--inner
Content-Type: text/html

<div>Other version</div>
--inner--
--outer
Content-Type: application/octet-stream
Content-Disposition: attachment; filename*=UTF-8''caf%C3%A9.pdf
Content-Transfer-Encoding: base64

U0VDUkVU
--outer
Content-Type: message/rfc822
Content-Disposition: attachment; filename="forwarded.eml"

Subject: Inner

Hidden contents
--outer--
"#);
    assert_eq!(msg["body"], "Hello");
    assert_eq!(msg["html"], false);
    assert_eq!(
        msg["attachments"][0],
        serde_json::json!({"name":"café.pdf","mime":"application/octet-stream","size":6})
    );
    assert_eq!(msg["attachments"][1]["name"], "forwarded.eml");
    let json = msg.to_string();
    for secret in [
        "SECRET",
        "U0VDUkVU",
        "Inner",
        "Hidden contents",
        "Other version",
    ] {
        assert!(!json.contains(secret));
    }
}

#[test]
fn calendar_is_data_only_and_nested_invitations_are_skipped() {
    let raw = "Subject: Meeting\r\nContent-Type: multipart/mixed; boundary=x\r\n\r\n\
        --x\r\nContent-Type: text/plain\r\n\r\nInvitation\r\n\
        --x\r\nContent-Type: message/rfc822\r\n\r\nSubject: Attached\r\n\
        Content-Type: text/calendar\r\n\r\nBEGIN:VCALENDAR\r\nSUMMARY:Nested\r\nEND:VCALENDAR\r\n\
        --x\r\nContent-Type: text/calendar; method=REQUEST\r\n\
        Content-Transfer-Encoding: quoted-printable\r\n\r\n\
        BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nSUMMARY:Meeting=21\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n--x--\r\n";
    let msg = one(raw.as_bytes());
    assert_eq!(msg["body"], "Invitation");
    assert_eq!(
        msg["calendar"],
        "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nSUMMARY:Meeting!\r\nEND:VEVENT\r\nEND:VCALENDAR"
    );
}

#[test]
fn qmail_mbox_preserves_escaped_lines() {
    let msgs = read(
        b"From test@example.test Sun Apr 25 01:00:00 2021\n\
        Subject: One\n\n>From the start\n>>From the next\n\
        From test@example.test Sun Apr 25 02:00:00 2021\n\
        Subject: Two\n\nFinal",
    );
    assert_eq!(msgs.as_array().unwrap().len(), 2);
    assert_eq!(msgs[0]["body"], "From the start\n>From the next");
    assert_eq!(msgs[1]["subject"], "Two");
}

#[test]
fn direction_overrides_and_controls_cannot_reverse_extensions_or_forge_header_lines() {
    let msg=one("Subject: World\u{202e}!txt\r\nContent-Type: text/plain; charset=utf-8\r\n\r\nA\u{0}B\u{2066}C\u{2069}\r\nこんにちは 😊".as_bytes());
    assert_eq!(msg["subject"], "World!txt");
    assert_eq!(msg["body"], "ABC\nこんにちは 😊");
}

#[test]
fn limit_errors_are_json_strings_and_mailbox_imports_are_atomic() {
    for case in [
        vec![],
        b"\0\0".to_vec(),
        b"broken".to_vec(),
        vec![b'X'; 4 * 1024 * 1024 + 1],
        b"From a@example.test Sun Apr 25 01:00:00 2021\nSubject: X\n\nA\n".repeat(257),
        format!(
            "Subject: x\nContent-Type: text/html\n\n{}",
            "<div hidden>".repeat(97)
        )
        .into_bytes(),
        format!(
            "Subject: x\nContent-Type: text/plain\n\nX{}",
            "\t".repeat(3 * 1024 * 1024)
        )
        .into_bytes(),
    ] {
        let v = read(&case);
        assert!(
            v.is_string(),
            "Expected an isolated error for {} bytes",
            case.len()
        );
    }
}

#[test]
fn apple_mail_takes_the_exact_byte_count_and_never_opens_metadata() {
    let eml = "Subject: Apple\r\nContent-Type: text/plain; charset=UTF-8\r\n\r\nCafé 🦀";
    for separator in ["\r\n", "\n"] {
        let wrapped = format!(
            "{:010}  {separator}{eml}\n<?xml version=\"1.0\"?><plist><string>hidden</string></plist>",
            eml.len()
        );
        let msg = one(wrapped.as_bytes());
        assert_eq!(msg["body"], "Café 🦀");
        assert_eq!(msg["subject"], "Apple");
    }
}

#[test]
fn rejects_container_formats_bad_headers_and_truncated_apple_messages() {
    for raw in [
        b"1234\nSubject: short\n\nSome text".as_slice(),
        b"0\nSubject: x\n\nzero",
        b"999999999999999999999999999999\nSubject: large\n\nX",
        b"42a\nSubject: x\n\nX",
        b"!BDN\0\0\0\0\0Subject: false positive\n\nX",
        b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1\0Subject: test\n\nX",
        b"Subject: hidden\0binary\n\nX",
        b"spoof: invalid\n\nX",
        b"Bad field: header\nSubject: x\n\nX",
        b"unrecognized\nFrom: test@example.test\n\nX",
    ] {
        assert!(read(raw).is_string(), "{raw:?}");
    }
}

#[test]
fn hidden_non_void_elements_stay_hidden_with_trailing_slashes() {
    let msg = one(b"Subject: Hidden\nContent-Type: text/html\n\n\
        <div hidden/>bait<img src='hidden'><span/>secret</span></div>\
        <script/>unwanted()</script><p>Visible</p>");
    assert_eq!(msg["body"], "Visible");
}

#[test]
fn calendar_limit_covers_utf8_expansion() {
    let mut raw = b"Subject: Meeting\nContent-Type: application/ics\n\nBEGIN:VCALENDAR\n".to_vec();
    raw.extend(vec![0xff; 90_000]);
    assert_eq!(read(&raw), "Calendar data exceeds 256 KiB.");
}
