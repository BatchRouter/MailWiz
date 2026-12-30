//! Local settings review only. Never invoke JS, resolve a hostname or open a mail store.
use mailwiz_delivery::Account;
use std::path::{Path, PathBuf};

mod files;
mod prefs;
#[cfg(test)]
mod tests;

pub(crate) use files::discover;
use prefs::Prefs;

#[derive(Clone, Debug)]
pub(crate) struct ProfileSource {
    pub label: String,
    pub path: PathBuf,
}

#[derive(Clone, Debug)]
pub(crate) struct Candidate {
    pub label: String,
    pub account: Result<Account, String>,
}

const LIMIT: usize = 128;
const BAD: &str = "The Thunderbird settings are incomplete or ambiguous.";

pub(crate) fn scan(path: &Path) -> Result<Vec<Candidate>, String> {
    let source = files::settings(path)?;
    candidates(&Prefs::parse(&source)?)
}

fn keys<'a>(list: &'a str, prefix: &str) -> Result<Vec<&'a str>, String> {
    let mut keys = Vec::new();
    for key in list.split(',').map(str::trim) {
        if !prefs::valid_id(key, prefix) || keys.len() >= LIMIT {
            return Err(BAD.into());
        }
        if !keys.contains(&key) {
            keys.push(key);
        }
    }
    Ok(keys)
}

fn candidates(p: &Prefs) -> Result<Vec<Candidate>, String> {
    let mut rows: Vec<Candidate> = Vec::new();
    let Some(list) = p.get("mail.accountmanager.accounts") else {
        return Ok(rows);
    };
    if list.trim().is_empty() {
        return Ok(rows);
    }
    for key in keys(list, "account")? {
        let server = p.get(&format!("mail.account.{key}.server")).unwrap_or("");
        let incoming = format!("mail.server.{server}.");
        let kind = p.get(&format!("{incoming}type")).unwrap_or("");
        if kind == "none" {
            continue; // Local Folders has no sign-in.
        }
        let identities = p
            .get(&format!("mail.account.{key}.identities"))
            .unwrap_or("");
        let ids = if identities.is_empty() {
            vec![""]
        } else {
            keys(identities, "id")?
        };
        for id in ids {
            let identity = format!("mail.identity.{id}.");
            let email = p.get(&format!("{identity}useremail")).unwrap_or("");
            let named = mailwiz_delivery::validate_mailbox(email).is_ok();
            let account = if kind == "pop3" {
                Err("POP accounts need a separate IMAP setup in MailWiz.".into())
            } else if kind != "imap" || !prefs::valid_id(server, "server") {
                Err("This account has no supported IMAP server.".into())
            } else if !named {
                Err("Missing or invalid identity email address.".into())
            } else {
                resolve(p, &incoming, &identity, email)
            };
            // A single saved address cannot safely pick among different server pairs.
            if named
                && let Some(old) = rows
                    .iter_mut()
                    .find(|row| row.label.eq_ignore_ascii_case(email))
            {
                if old.account != account {
                    old.account =
                        Err("Multiple configurations use this address. Review it manually.".into());
                }
                continue;
            }
            if rows.len() == LIMIT {
                return Err("Too many Thunderbird identities to review.".into());
            }
            rows.push(Candidate {
                label: if named {
                    email.to_owned()
                } else {
                    format!("Account {}", rows.len() + 1)
                },
                account,
            });
        }
    }
    Ok(rows)
}

fn resolve(p: &Prefs, incoming: &str, identity: &str, email: &str) -> Result<Account, String> {
    let servers = p.get("mail.smtpservers");
    // When the default preference is absent Thunderbird uses the first server.
    // Infer it only for a single active entry. Never substitute a stale explicit link.
    let sole = servers.map(str::trim).filter(|s| !s.contains(','));
    let smtp = p
        .get(&format!("{identity}smtpServer"))
        .filter(|v| !v.is_empty())
        .or_else(|| p.get("mail.smtp.defaultserver").filter(|s| !s.is_empty()))
        .or(sole)
        .ok_or("No linked or default SMTP server.")?;
    if !prefs::valid_id(smtp, "smtp")
        || servers.is_some_and(|s| !s.split(',').any(|k| k.trim() == smtp))
    {
        return Err("The outgoing server link is invalid or inactive.".into());
    }
    let outgoing = format!("mail.smtpserver.{smtp}.");
    let imap = |field: &str| p.get(&format!("{incoming}{field}"));
    let send = |field: &str| p.get(&format!("{outgoing}{field}"));

    if send("type").is_some_and(|kind| kind != "smtp") {
        return Err("This outgoing server does not use SMTP.".into());
    }
    if imap("socketType").or_else(|| p.get("mail.server.default.socketType")) != Some("3") {
        return Err("IMAP requires TLS from the start of the connection.".into());
    }
    // Thunderbird uses -1/0 for the protocol's default incoming port.
    let imap_port = match imap("port") {
        None | Some("-1" | "0") => 993,
        Some(port) => port.parse::<u16>().map_err(|_| "Invalid IMAP port.")?,
    };
    let smtp_port = match (
        send("port"),
        send("try_ssl").or_else(|| p.get("mail.smtpserver.default.try_ssl")),
    ) {
        (Some("465"), Some("3")) => 465,
        (Some("587"), Some("2")) => 587,
        _ => return Err("SMTP needs TLS on 465 or required STARTTLS on 587.".into()),
    };

    // https://searchfox.org/comm-central/source/mailnews/mailnews.js
    // Thunderbird defaults both authMethod values to passwordCleartext
    // (3) and both socket modes to plain (0). Require explicit protected transports.
    let auth = imap("authMethod")
        .or_else(|| p.get("mail.server.default.authMethod"))
        .unwrap_or("3");
    let smtp_auth = send("authMethod")
        .or_else(|| p.get("mail.smtpserver.default.authMethod"))
        .unwrap_or("3");
    let oauth = match (auth, smtp_auth) {
        ("3", "3") => false,
        ("10", "10") => true,
        ("10", _) | (_, "10") => {
            return Err("IMAP and SMTP must both use OAuth2 for browser sign-in.".into());
        }
        _ => return Err("Unsupported authentication method. Review sign-in manually.".into()),
    };
    let login = imap("userName").ok_or("Missing IMAP username.")?;
    if login.is_empty()
        || login.len() > 512
        || login.chars().any(|c| c.is_control() || c.is_whitespace())
        || send("username") != Some(login)
    {
        return Err("MailWiz needs one matching IMAP and SMTP username.".into());
    }
    let account = Account {
        email: email.into(),
        username: if login == email {
            String::new()
        } else {
            login.into()
        },
        imap_host: imap("hostname")
            .ok_or("Missing IMAP host.")?
            .to_ascii_lowercase(),
        smtp_host: send("hostname")
            .ok_or("Missing SMTP host.")?
            .to_ascii_lowercase(),
        imap_port,
        smtp_port,
        oauth,
    };
    if oauth
        && ![false, true]
            .into_iter()
            .any(|ms| account == Account::browser(ms, email))
    {
        return Err(
            "OAuth2 needs the exact Gmail or Outlook servers, ports and email login.".into(),
        );
    }
    account.validate()?;
    Ok(account)
}
