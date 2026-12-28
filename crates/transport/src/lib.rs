use serde::{Deserialize, Serialize};

use trpn_core::{Account, FolderRole};
use trpn_store::{NewMessage, Store, StoreError};

#[derive(Debug, thiserror::Error)]
pub enum MailError {
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("tls error: {0}")]
    Tls(#[from] native_tls::Error),
    #[error("imap error: {0}")]
    Imap(String),
    #[error("store error: {0}")]
    Store(#[from] StoreError),
    #[error("{0}")]
    Config(String),
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct SyncReport {
    pub folders: usize,
    pub fetched: usize,
    pub skipped: usize,
}

/// Map an IMAP mailbox name onto the folder roles the UI understands.
pub fn role_for_mailbox(name: &str) -> FolderRole {
    let lower = name.to_lowercase();
    let leaf = lower.rsplit(['/', '.']).next().unwrap_or(&lower);
    match leaf {
        "inbox" => FolderRole::Inbox,
        "sent" | "sent items" | "sent mail" | "sent messages" => FolderRole::Sent,
        "drafts" | "draft" => FolderRole::Drafts,
        "archive" | "archives" | "all mail" | "all" => FolderRole::Archive,
        "trash" | "deleted" | "deleted items" | "deleted messages" | "bin" => FolderRole::Trash,
        "junk" | "spam" | "junk e-mail" | "junk mail" => FolderRole::Spam,
        _ => FolderRole::Custom,
    }
}

/// Folder display name: the leaf of the IMAP hierarchy.
pub fn folder_name_for_mailbox(name: &str) -> String {
    let leaf = name.rsplit(['/', '.']).next().unwrap_or(name);
    if leaf.eq_ignore_ascii_case("inbox") {
        "Inbox".to_string()
    } else {
        leaf.to_string()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedMessage {
    pub subject: String,
    pub from_name: Option<String>,
    pub from_email: Option<String>,
    pub to: Vec<String>,
    pub cc: Vec<String>,
    pub date: i64,
    pub body_text: String,
    /// Raw HTML part as received; sanitise before it leaves the process.
    pub body_html: Option<String>,
    pub is_read: bool,
    pub is_starred: bool,
}

/// Strip scripts, frames, form controls, and remote images from a mail HTML part.
pub fn sanitize_html(html: &str) -> String {
    ammonia::Builder::default()
        .rm_tags([
            "img", "picture", "source", "iframe", "frame", "form", "input", "button", "select",
            "textarea", "svg", "math", "video", "audio", "object", "embed",
        ])
        .clean_content_tags(["script", "style"].into())
        .link_rel(Some("noopener noreferrer"))
        .clean(html)
        .to_string()
}

fn address_list(addresses: Option<&mail_parser::Address<'_>>) -> Vec<String> {
    addresses
        .map(|list| {
            list.iter()
                .filter_map(|addr| addr.address().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

///Parse a raw RFC822 message into the fields the store keeps.
pub fn parse_message(raw: &[u8], flags: &[String]) -> Option<ParsedMessage> {
    let parsed = mail_parser::MessageParser::default().parse(raw)?;
    let from = parsed.from().and_then(|addresses| addresses.first());
    let from_name = from
        .and_then(|addr| addr.name())
        .map(str::to_string)
        .filter(|name| !name.is_empty());
    let from_email = from.and_then(|addr| addr.address()).map(str::to_string);
    let body_text = parsed
        .body_text(0)
        .map(|body| body.to_string())
        .unwrap_or_default();
    let body_html = parsed.body_html(0).map(|body| body.to_string());
    let date = parsed
        .date()
        .map(|date| date.to_timestamp())
        .unwrap_or_else(now_ts);
    let read = flags.iter().any(|flag| flag.eq_ignore_ascii_case("\\Seen"));
    let starred = flags
        .iter()
        .any(|flag| flag.eq_ignore_ascii_case("\\Flagged"));
    Some(ParsedMessage {
        subject: parsed.subject().unwrap_or_default().to_string(),
        from_name,
        from_email,
        to: address_list(parsed.to()),
        cc: address_list(parsed.cc()),
        date,
        body_text,
        body_html,
        is_read: read,
        is_starred: starred,
    })
}

fn now_ts() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn snippet_of(body: &str) -> String {
    let collapsed = body.split_whitespace().collect::<Vec<_>>().join(" ");
    collapsed.chars().take(160).collect()
}

fn imap_err<E: std::fmt::Display>(err: E) -> MailError {
    MailError::Imap(err.to_string())
}

/// Fetch new mail from IMAP into the local store. Runs synchronously; call it off the UI thread.
pub fn sync_account(
    store: &Store,
    account: &Account,
    password: &str,
) -> Result<SyncReport, MailError> {
    let host = account
        .imap_host
        .clone()
        .ok_or_else(|| MailError::Config("no IMAP host for this account".to_string()))?;
    let port = account.imap_port.unwrap_or(993).clamp(1, u16::MAX as i64) as u16;
    let login = account
        .username
        .clone()
        .unwrap_or_else(|| account.email.clone());

    let tls = native_tls::TlsConnector::builder().build()?;
    let client = imap::connect((host.as_str(), port), host.as_str(), &tls).map_err(imap_err)?;
    let mut session = client
        .login(login.as_str(), password)
        .map_err(|e| imap_err(e.0))?;
    let mut report = SyncReport::default();

    let mailboxes = session.list(None, Some("*")).map_err(imap_err)?;
    let names: Vec<String> = mailboxes
        .iter()
        .map(|name| name.name().to_string())
        .collect();

    for raw_name in names {
        let role = role_for_mailbox(&raw_name);
        if matches!(role, FolderRole::Spam | FolderRole::Custom) {
            continue;
        }
        let mailbox = match session.select(raw_name.as_str()) {
            Ok(mailbox) => mailbox,
            Err(_) => continue,
        };
        let folder = store.ensure_folder(account.id, &folder_name_for_mailbox(&raw_name), &role)?;
        store.set_folder_imap_name(folder.id, &raw_name)?;
        let uidvalidity = mailbox.uid_validity.unwrap_or(0) as i64;
        let uidnext = mailbox.uid_next.unwrap_or(0) as i64;
        report.folders += 1;

        let uids = match session.uid_search("1:*") {
            Ok(uids) => uids,
            Err(_) => {
                store.set_folder_state(folder.id, uidvalidity, uidnext)?;
                continue;
            }
        };
        let mut wanted: Vec<u32> = Vec::new();
        for uid in uids {
            if store.message_uid(folder.id, i64::from(uid))?.is_none() {
                wanted.push(uid);
            } else {
                report.skipped += 1;
            }
        }
        // Newest first, capped so a first sync on a huge mailbox stays bounded.
        wanted.sort_unstable_by(|a, b| b.cmp(a));
        wanted.truncate(200);
        if wanted.is_empty() {
            store.set_folder_state(folder.id, uidvalidity, uidnext)?;
            continue;
        }

        let sequence = wanted
            .iter()
            .map(u32::to_string)
            .collect::<Vec<_>>()
            .join(",");
        let fetches = match session.uid_fetch(sequence, "(UID FLAGS RFC822)") {
            Ok(fetches) => fetches,
            Err(_) => {
                store.set_folder_state(folder.id, uidvalidity, uidnext)?;
                continue;
            }
        };

        for fetch in fetches.iter() {
            let Some(uid) = fetch.uid else { continue };
            if store.message_uid(folder.id, i64::from(uid))?.is_some() {
                continue;
            }
            let flags: Vec<String> = fetch.flags().iter().map(|flag| flag.to_string()).collect();
            let Some(body) = fetch.body().or_else(|| fetch.text()) else {
                continue;
            };
            let Some(parsed) = parse_message(body, &flags) else {
                continue;
            };
            let to_refs: Vec<&str> = parsed.to.iter().map(String::as_str).collect();
            let snippet = snippet_of(&parsed.body_text);
            let cleaned_html = parsed.body_html.as_deref().map(sanitize_html);
            store.insert_message(&NewMessage {
                account_id: account.id,
                folder_id: folder.id,
                thread_id: None,
                uid: Some(i64::from(uid)),
                from_name: parsed.from_name.as_deref(),
                from_email: parsed.from_email.as_deref(),
                to: &to_refs,
                subject: &parsed.subject,
                snippet: &snippet,
                body_text: Some(&parsed.body_text),
                body_html: cleaned_html.as_deref(),
                date: parsed.date,
                is_read: parsed.is_read,
                is_starred: parsed.is_starred,
                has_attachments: false,
            })?;
            report.fetched += 1;
        }

        store.set_folder_state(folder.id, uidvalidity, uidnext)?;
    }

    session.logout().map_err(imap_err)?;
    Ok(report)
}

/// Connect to IMAP and log in, returning how many mailboxes the account exposes.
/// Used by the add-account wizard to verify credentials before anything is saved.
pub fn check_login(
    host: &str,
    port: u16,
    username: &str,
    password: &str,
) -> Result<usize, MailError> {
    let tls = native_tls::TlsConnector::builder().build()?;
    let client = imap::connect((host, port), host, &tls).map_err(imap_err)?;
    let mut session = client
        .login(username, password)
        .map_err(|e| imap_err(e.0))?;
    let mailboxes = session.list(None, Some("*")).map_err(imap_err)?;
    let count = mailboxes.len();
    session.logout().map_err(imap_err)?;
    Ok(count)
}

/// Push local flag changes for one message back to the server (best effort).
pub fn set_flags(
    account: &Account,
    password: &str,
    mailbox: &str,
    uid: u32,
    seen: bool,
    flagged: bool,
) -> Result<(), MailError> {
    let host = account
        .imap_host
        .clone()
        .ok_or_else(|| MailError::Config("no IMAP host for this account".to_string()))?;
    let port = account.imap_port.unwrap_or(993).clamp(1, u16::MAX as i64) as u16;
    let login = account
        .username
        .clone()
        .unwrap_or_else(|| account.email.clone());

    let tls = native_tls::TlsConnector::builder().build()?;
    let client = imap::connect((host.as_str(), port), host.as_str(), &tls).map_err(imap_err)?;
    let mut session = client
        .login(login.as_str(), password)
        .map_err(|e| imap_err(e.0))?;
    session.select(mailbox).map_err(imap_err)?;

    let uid_set = uid.to_string();
    let seen_query = if seen {
        "+FLAGS (\\Seen)"
    } else {
        "-FLAGS (\\Seen)"
    };
    session.uid_store(&uid_set, seen_query).map_err(imap_err)?;
    let flagged_query = if flagged {
        "+FLAGS (\\Flagged)"
    } else {
        "-FLAGS (\\Flagged)"
    };
    session
        .uid_store(&uid_set, flagged_query)
        .map_err(imap_err)?;

    session.logout().map_err(imap_err)?;
    Ok(())
}

/// Everything needed to hand one message to SMTP.
pub struct OutgoingMessage<'a> {
    pub from_name: &'a str,
    pub to: &'a [String],
    pub cc: &'a [String],
    pub subject: &'a str,
    pub body: &'a str,
}

fn parse_mailbox(name: &str, address: &str) -> Result<lettre::message::Mailbox, MailError> {
    let parsed = address
        .parse()
        .map_err(|err| MailError::Config(format!("invalid address {address}: {err}")))?;
    let name = name.trim();
    let name = if name.is_empty() {
        None
    } else {
        Some(name.to_string())
    };
    Ok(lettre::message::Mailbox::new(name, parsed))
}

/// Send one message over SMTP submission, using implicit TLS on 465 and STARTTLS elsewhere.
pub fn send_message(
    account: &Account,
    password: &str,
    message: &OutgoingMessage<'_>,
) -> Result<(), MailError> {
    use lettre::transport::smtp::authentication::Credentials;
    use lettre::transport::smtp::client::{Tls, TlsParameters};
    use lettre::transport::smtp::SmtpTransport;
    use lettre::{Message, Transport};

    let host = account
        .smtp_host
        .clone()
        .ok_or_else(|| MailError::Config("no SMTP host for this account".to_string()))?;
    let port = account.smtp_port.unwrap_or(465).clamp(1, u16::MAX as i64) as u16;
    let login = account
        .username
        .clone()
        .unwrap_or_else(|| account.email.clone());

    let from = parse_mailbox(&account.display_name, &account.email)?;
    let mut builder = Message::builder()
        .from(from)
        .subject(message.subject.to_string());
    let mut recipients = 0;
    for address in message.to {
        builder = builder.to(parse_mailbox("", address)?);
        recipients += 1;
    }
    for address in message.cc {
        builder = builder.cc(parse_mailbox("", address)?);
        recipients += 1;
    }
    if recipients == 0 {
        return Err(MailError::Config("add at least one recipient".to_string()));
    }
    let email = builder
        .body(message.body.to_string())
        .map_err(|err| MailError::Config(err.to_string()))?;

    let tls_parameters =
        TlsParameters::new(host.clone()).map_err(|err| MailError::Config(err.to_string()))?;
    let tls = if port == 465 {
        Tls::Wrapper(tls_parameters)
    } else {
        Tls::Required(tls_parameters)
    };
    let mailer = SmtpTransport::builder_dangerous(host)
        .port(port)
        .tls(tls)
        .credentials(Credentials::new(login, password.to_string()))
        .build();
    mailer
        .send(&email)
        .map_err(|err| MailError::Config(err.to_string()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn html_parts_are_sanitised() {
        let dirty = r#"<div><b>Invoice</b><script>steal()</script>
<img src="https://tracker.example/pixel.gif">
<a href="https://example.com/invoice">open</a>
<form action="/x"><input name="q"></form></div>"#;
        let clean = sanitize_html(dirty);
        assert!(clean.contains("<b>Invoice</b>"));
        assert!(clean.contains("https://example.com/invoice"));
        assert!(!clean.contains("<script"));
        assert!(!clean.contains("steal()"));
        assert!(!clean.contains("<img"));
        assert!(!clean.contains("tracker.example"));
        assert!(!clean.contains("<form"));
        assert!(!clean.contains("<input"));
    }

    #[test]
    fn html_message_keeps_both_parts() {
        let raw = b"From: Aria <aria@example.com>\r\n\
To: mara@example.com\r\n\
Subject: Rich text\r\n\
MIME-Version: 1.0\r\n\
Content-Type: multipart/alternative; boundary=\"b1\"\r\n\
\r\n\
--b1\r\n\
Content-Type: text/plain; charset=utf-8\r\n\
\r\n\
Plain fallback.\r\n\
--b1\r\n\
Content-Type: text/html; charset=utf-8\r\n\
\r\n\
<p>Hello <b>Mara</b><script>x()</script></p>\r\n\
--b1--\r\n";
        let parsed = parse_message(raw, &[]).expect("parsed");
        assert!(parsed.body_text.contains("Plain fallback"));
        let html = parsed.body_html.expect("html part");
        let clean = sanitize_html(&html);
        assert!(clean.contains("<b>Mara</b>"));
        assert!(!clean.contains("<script"));
    }

    #[test]
    fn addresses_parse_and_reject_nonsense() {
        let good = parse_mailbox("Aria Chen", "aria@example.com").expect("mailbox");
        assert_eq!(good.email.to_string(), "aria@example.com");
        assert!(good.name.is_some());
        let bare = parse_mailbox("  ", "nadia@example.com").expect("mailbox");
        assert!(bare.name.is_none());
        assert!(parse_mailbox("", "not-an-address").is_err());
    }

    #[test]
    fn mailbox_names_map_onto_roles() {
        assert_eq!(role_for_mailbox("INBOX"), FolderRole::Inbox);
        assert_eq!(role_for_mailbox("Sent"), FolderRole::Sent);
        assert_eq!(role_for_mailbox("INBOX/Drafts"), FolderRole::Drafts);
        assert_eq!(role_for_mailbox("Folders/Archive"), FolderRole::Archive);
        assert_eq!(role_for_mailbox("[Gmail]/All Mail"), FolderRole::Archive);
        assert_eq!(role_for_mailbox("Junk E-mail"), FolderRole::Spam);
        assert_eq!(role_for_mailbox("Projects"), FolderRole::Custom);
        assert_eq!(folder_name_for_mailbox("INBOX"), "Inbox");
        assert_eq!(folder_name_for_mailbox("INBOX/Receipts"), "Receipts");
    }

    #[test]
    fn raw_message_parses_into_store_fields() {
        let raw = b"From: Aria Chen <aria@studio-north.example>\r\n\
To: Mara <mara@example.com>, Nadia <nadia@example.com>\r\n\
Cc: Team <team@example.com>\r\n\
Subject: Quarterly invoice review\r\n\
Date: Tue, 28 Dec 2026 15:04:00 +0100\r\n\
Message-ID: <abc@example.com>\r\n\
\r\n\
Please review the attached invoice before Friday.\r\n\
\r\n\
Thanks,\r\nAria\r\n";
        let parsed = parse_message(raw, &["\\Seen".to_string()]).expect("parsed");
        assert_eq!(parsed.subject, "Quarterly invoice review");
        assert_eq!(parsed.from_name.as_deref(), Some("Aria Chen"));
        assert_eq!(
            parsed.from_email.as_deref(),
            Some("aria@studio-north.example")
        );
        assert_eq!(parsed.to.len(), 2);
        assert_eq!(parsed.cc.len(), 1);
        assert!(parsed.is_read);
        assert!(!parsed.is_starred);
        assert!(parsed.body_text.contains("review the attached invoice"));
        assert!(parsed.date > 1_700_000_000);

        let unread = parse_message(raw, &[]).expect("parsed");
        assert!(!unread.is_read);
        assert!(snippet_of(&unread.body_text).len() <= 160);
    }
}
