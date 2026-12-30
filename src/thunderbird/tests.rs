use super::*;
use std::fs;

const PROFILE: &str = r#"
// Synthetic Thunderbird IMAP and Local Folders.
user_pref("mail.accountmanager.accounts", "account2,account1,account1");
user_pref("mail.account.account2.server", "server2");
user_pref("mail.server.server2.type", "none");
user_pref("mail.account.account1.server", "server3");
user_pref("mail.account.account1.identities", "id4");
user_pref("mail.identity.id4.useremail", "test\u0040example.org");
user_pref("mail.server.server3.type", "imap");
user_pref("mail.server.server3.hostname", "IMAP.example.org");
user_pref("mail.server.server3.userName", "test\x40example.org");
user_pref("mail.server.server3.socketType", 3);
user_pref("mail.server.server3.port", 993);
user_pref("mail.smtp.defaultserver", "smtp2");
user_pref("mail.smtpservers", "smtp1,smtp2");
user_pref("mail.smtpserver.smtp2.hostname", "smtp.example.org");
user_pref("mail.smtpserver.smtp2.username", "test@example.org");
user_pref("mail.smtpserver.smtp2.port", 465);
user_pref("mail.smtpserver.smtp2.try_ssl", 3);
user_pref("mail.smtpserver.smtp2.authMethod", 3);
"#;

fn parse(text: &str) -> Vec<Candidate> {
    candidates(&Prefs::parse(text).unwrap()).unwrap()
}
fn one(text: &str) -> Result<Account, String> {
    let mut rows = parse(text);
    assert_eq!(rows.len(), 1);
    rows.pop().unwrap().account
}

#[test]
fn normal_imap_with_omitted_incoming_auth_and_empty_second_profile() {
    assert!(parse("// Empty profile").is_empty());
    let account = one(PROFILE).unwrap();
    assert_eq!(account.email, "test@example.org");
    assert_eq!(account.imap_host, "imap.example.org");
    assert_eq!(account.smtp_host, "smtp.example.org");
    assert_eq!((account.imap_port, account.smtp_port), (993, 465));
    assert!(account.username.is_empty() && !account.oauth);
    assert!(one(&PROFILE.replace("port\", 993", "port\", -1")).is_ok());
    assert!(one(&PROFILE.replace("port\", 993", "port\", 1993")).is_ok());
}

#[test]
fn linked_smtp_overrides_default_and_each_identity_is_resolved() {
    let linked = PROFILE.replace("\"id4\"", "\"id4,id6\"")
        + r#"
user_pref("mail.identity.id6.useremail", "alias@example.org");
user_pref("mail.identity.id6.smtpServer", "smtp1");
user_pref("mail.smtpserver.smtp1.hostname", "relay.example.org");
user_pref("mail.smtpserver.smtp1.username", "test@example.org");
user_pref("mail.smtpserver.smtp1.port", 587);
user_pref("mail.smtpserver.smtp1.try_ssl", 2);
"#;
    let rows = parse(&linked);
    assert_eq!(rows.len(), 2);
    let account = rows[1].account.as_ref().unwrap();
    assert_eq!(account.smtp_host, "relay.example.org");
    assert_eq!(account.smtp_port, 587);
    assert_eq!(account.username, "test@example.org");
    assert!(one(&linked.replace("alias@example.org", "test@example.org")).is_err());
    let absent = linked.replace("\"smtp1\"", "\"smtp9\"");
    assert!(parse(&absent)[1].account.is_err());
}

#[test]
fn oauth_requires_two_exact_endpoints() {
    let google = PROFILE
        .replace("example.org", "gmail.com")
        .replace("IMAP.", "imap.")
        .replace("authMethod\", 3", "authMethod\", 10")
        + "user_pref(\"mail.server.server3.authMethod\", 10);\n";
    assert_eq!(
        one(&google).unwrap(),
        Account::browser(false, "test@gmail.com")
    );
    let ms = google
        .replace("@gmail.com", "@outlook.com")
        .replace("0040gmail.com", "0040outlook.com")
        .replace("x40gmail.com", "x40outlook.com")
        .replace("imap.gmail.com", "outlook.office365.com")
        .replace("smtp.gmail.com", "smtp-mail.outlook.com")
        .replace("465", "587")
        .replace("try_ssl\", 3", "try_ssl\", 2");
    assert_eq!(
        one(&ms).unwrap(),
        Account::browser(true, "test@outlook.com")
    );
    for input in [
        google.replace("smtp.gmail.com", "smtp.gmail.com.example.org"),
        google.replace("smtp2.authMethod\", 10", "smtp2.authMethod\", 3"),
        google.replace("993", "1993"),
    ] {
        assert!(one(&input).unwrap_err().contains("OAuth2"));
    }
}

#[test]
fn refuses_insecure_inconsistent_or_unsupported_settings() {
    for (a, b) in [
        ("socketType\", 3", "socketType\", 2"),
        ("try_ssl\", 3", "try_ssl\", 1"),
        ("465", "587"),
        ("imap\"", "pop3\""),
        ("authMethod\", 3", "authMethod\", 6"),
        ("993", "65536"),
        ("smtp.example.org", "https://example.org"),
        ("mail.smtp.defaultserver", "unused"),
        ("test@example.org", "other@example.org"),
    ] {
        let text = PROFILE.replace(a, b);
        let rows = parse(&text);
        assert!(rows[0].account.is_err(), "{a}");
        assert_eq!(rows[0].label, "test@example.org");
    }
}

#[test]
fn ignores_unrelated_values_and_never_evaluates_expressions() {
    let ignored = r#"
user_pref("mail.server.server3.password", "not-an-account-setting");
user_pref("mail.identity.id4.fullName", "not-an-account-setting");
user_pref("mail.server.server3.oauth2.scope", anything());
/*
user_pref("mail.server.server3.authMethod", 10);
*/
"#;
    let text = PROFILE.to_string() + ignored;
    let prefs = Prefs::parse(&text).unwrap();
    assert_eq!(prefs.get("mail.server.server3.password"), None);
    assert!(!format!("{:?}", parse(&text)).contains("not-an-account-setting"));
    for input in [
        PROFILE.repeat(2),
        PROFILE.replace("993", "eval(993)"),
        PROFILE.replace("993", "\"993\""),
        PROFILE.replace("993", "99.3"),
        PROFILE.replace("993", "0x3e1"),
        PROFILE.replace("IMAP.", r#"IMAP.\u202e"#),
    ] {
        assert!(Prefs::parse(&input).is_err());
    }
}

#[test]
fn local_discovery_and_manual_review_are_bounded_and_read_only() {
    let dir = std::env::temp_dir().join(format!(
        "mw-synthetic-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&dir).unwrap();
    #[cfg(target_os = "macos")]
    let dir = dir.canonicalize().unwrap(); // /var redirects to /private/var.
    let root = dir.join("Thunderbird");
    let profile = root.join("Profiles/synthetic");
    fs::create_dir_all(&profile).unwrap();
    let file = profile.join("prefs.js");
    fs::write(&file, PROFILE).unwrap();
    fs::write(dir.join("prefs.js"), PROFILE).unwrap();
    let ini = "\u{feff}[Profile0]\r\nName=sample\r\nIsRelative=1\r\nPath=Profiles/synthetic\r\n[Profile1]\nPath=../\nIsRelative=1\n[Profile2]\nPath=//fake.invalid/share\nIsRelative=1\n[Profile3]\nPath=\\\\fake.invalid\\share\nIsRelative=0\n";
    let mut profiles = Vec::new();
    files::add_profiles(&root, ini, &mut profiles).unwrap();
    assert_eq!(profiles.len(), 1);
    assert!(profiles[0].label.contains("sample"));
    assert_eq!(profiles[0].path, profile);
    assert_eq!(scan(&profile).unwrap().len(), 1);
    assert_eq!(scan(&file).unwrap()[0].label, "test@example.org");
    assert_eq!(fs::read_to_string(&file).unwrap(), PROFILE);
    assert!(scan(&profile.join("../synthetic")).is_err());
    assert!(scan(&profile.join("logins.json")).is_err());
    #[cfg(unix)]
    {
        let link = root.join("child");
        std::os::unix::fs::symlink(&dir, &link).unwrap();
        assert!(scan(&link).is_err());
        assert!(scan(&link.join("prefs.js")).is_err());
    }
    fs::write(&file, vec![0; 4 * 1024 * 1024 + 1]).unwrap();
    assert!(scan(&file).is_err());
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn explicit_auth_after_comments_and_ignored_preferences_is_never_lost() {
    for prefix in [
        "/* account */ ",
        "/* settings\n*/ /* account */ ",
        "// settings\r",
        r#"user_pref("other", "ignored; \"quoted\""); "#,
    ] {
        let input = format!("{PROFILE}{prefix}user_pref(\"mail.server.server3.authMethod\", 10);");
        assert!(
            one(&input).unwrap_err().contains("OAuth2"),
            "lost an explicit authentication preference after {prefix:?}"
        );
    }
    assert!(Prefs::parse(&format!("{PROFILE}/* unclosed")).is_err());
    assert!(Prefs::parse(&format!("{PROFILE}/*/")).is_err());
}

#[test]
fn no_auth_downgrade_and_only_a_single_smtp_fallback() {
    let absent = PROFILE.replace("mail.smtp.defaultserver", "unused");
    assert!(one(&absent).is_err());
    let single = absent.replace("smtp1,smtp2", "smtp2");
    assert_eq!(one(&single).unwrap(), one(PROFILE).unwrap());
    for line in [
        r#"user_pref("mail.server.default.authMethod", 10);"#,
        r#"user_pref("mail.smtpserver.smtp2.type", "ews");"#,
        r#"user_pref("mail.server.server3.authMethod", 1);"#,
    ] {
        assert!(one(&(PROFILE.to_owned() + line)).is_err());
    }
}

#[test]
fn fails_closed_on_device_names_network_paths_and_registry_ambiguity() {
    for name in [
        r"\\example.invalid\test\prefs.js",
        r"\\?\UNC\example.invalid\test",
        r"\\.\pipe\test",
        "prefs.js",
        "../prefs.js",
    ] {
        assert!(scan(Path::new(name)).is_err());
    }
    let root = Path::new("synthetic-root");
    let mut found = Vec::new();
    let section = "[Profile1]\nPath=Profiles/sample\nIsRelative=1\n";
    assert!(files::add_profiles(root, &section.repeat(2), &mut found).is_err());
    assert!(
        files::add_profiles(
            root,
            &(section.to_string() + "Path=Profiles/unexpected\n"),
            &mut found
        )
        .is_err()
    );
    assert!(found.is_empty());
    assert!(
        candidates(
            &Prefs::parse(&PROFILE.replace("account2,account1,account1", "server2,account1"))
                .unwrap()
        )
        .is_err()
    );
}
