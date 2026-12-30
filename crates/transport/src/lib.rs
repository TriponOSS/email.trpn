pub mod caldav;
pub mod carddav;
pub mod ics;
pub mod jmap;
pub mod oauth;
pub mod proton_sidecar;
pub mod vcard;

use std::path::Path;

use mail_parser::MimeHeaders;
use serde::{Deserialize, Serialize};

use trpn_core::{
    Account, AccountKind, CalendarEventInput, CalendarSource, ContactInput, FolderRole,
};
use trpn_store::{NewAttachment, NewMessage, Store, StoreError};

/// How an account authenticates: a password (or app password), or an OAuth2 access token.
#[derive(Debug, Clone, Copy)]
pub enum Credential<'a> {
    Password(&'a str),
    OAuthToken(&'a str),
}

/// SASL XOAUTH2 response: `user=<address>^Aauth=Bearer <token>^A^A`.
struct XOAuth2<'a> {
    user: &'a str,
    token: &'a str,
}

impl imap::Authenticator for XOAuth2<'_> {
    type Response = String;

    fn process(&self, _challenge: &[u8]) -> Self::Response {
        format!(
            "user={}\u{1}auth=Bearer {}\u{1}\u{1}",
            self.user, self.token
        )
    }
}

/// Log in a freshly connected client, by password or by OAuth2 token.
///
/// Both `login` and `authenticate` consume the client, so it comes in by value.
fn login_session(
    client: imap::Client<native_tls::TlsStream<std::net::TcpStream>>,
    login: &str,
    credential: Credential<'_>,
) -> Result<Session, MailError> {
    match credential {
        Credential::Password(password) => client
            .login(login, password)
            .map_err(|error| imap_err(error.0)),
        Credential::OAuthToken(token) => client
            .authenticate("XOAUTH2", &XOAuth2 { user: login, token })
            .map_err(|error| imap_err(error.0)),
    }
}

#[derive(Debug, thiserror::Error)]
pub enum MailError {
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("tls error: {0}")]
    Tls(#[from] native_tls::Error),
    #[error("imap error: {0}")]
    Imap(String),
    /// Proton answered a sign-in with a check a person has to pass; the app shows the page.
    #[error("Proton asked for a human check")]
    HumanVerification {
        token: String,
        url: String,
        methods: Vec<String>,
    },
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

/// One attachment part discovered while parsing a message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedAttachment {
    pub filename: String,
    pub mime: String,
    pub size: i64,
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
    pub attachments: Vec<ParsedAttachment>,
    /// Raw `text/calendar` part, kept so the reader can offer to add the invite to a calendar.
    pub invite: Option<String>,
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
        attachments: attachment_parts(&parsed),
        invite: invite_part(&parsed),
    })
}

/// The `text/calendar` payload of a message, when it carries a meeting invitation.
fn invite_part(parsed: &mail_parser::Message<'_>) -> Option<String> {
    parsed
        .attachments()
        .find(|part| mime_for_part(part) == "text/calendar")
        .map(|part| String::from_utf8_lossy(part.contents()).to_string())
        .filter(|payload| payload.contains("BEGIN:VEVENT"))
}

/// Attachment metadata for every attachment part in a parsed message.
pub fn attachment_parts(parsed: &mail_parser::Message<'_>) -> Vec<ParsedAttachment> {
    parsed
        .attachments()
        .enumerate()
        .map(|(index, part)| {
            let filename = part
                .attachment_name()
                .map(str::to_string)
                .unwrap_or_else(|| format!("attachment-{}", index + 1));
            ParsedAttachment {
                filename,
                mime: mime_for_part(part),
                size: part.contents().len() as i64,
            }
        })
        .collect()
}

fn mime_for_part(part: &mail_parser::MessagePart<'_>) -> String {
    match part.content_type() {
        Some(content_type) => match content_type.subtype() {
            Some(subtype) => format!("{}/{}", content_type.ctype(), subtype),
            None => content_type.ctype().to_string(),
        },
        None => "application/octet-stream".to_string(),
    }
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
    let text = err.to_string();
    let lower = text.to_lowercase();
    let refused = lower.contains("authenticationfailed")
        || lower.contains("authentication failed")
        || lower.contains("invalid credentials")
        || lower.contains("login failed");
    if refused {
        // Servers answer a rejected login with the same words whatever the cause, so name the
        // usual ones.
        return MailError::Imap(format!(
            "{text} — with two-factor sign-in on, most providers (Zoho, Gmail, iCloud, Yahoo, Fastmail) \
             reject the account password and need an app-specific password; some also need IMAP turned \
             on in their web settings, and a custom-domain account may need the host of its data centre \
             (for example imap.zoho.eu)."
        ));
    }
    MailError::Imap(text)
}

type Session = imap::Session<native_tls::TlsStream<std::net::TcpStream>>;

/// A session over any stream: TLS in the app, a plain socket in the backend tests.
type AnySession<'a, T> = &'a mut imap::Session<T>;

/// Open a TLS IMAP session for an account, logging in with the credential given.
fn open_session(account: &Account, credential: Credential<'_>) -> Result<Session, MailError> {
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
    login_session(client, &login, credential)
}

fn uid_set(uid: u32) -> String {
    uid.to_string()
}

/// Newest messages per folder in one sync pass, so a first run on a huge mailbox stays bounded.
const SYNC_BATCH: usize = 200;

/// What one step towards older mail brought in.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct BackfillReport {
    /// Messages added to the store by this step.
    pub added: usize,
    /// True once the server has nothing older left for the folder.
    pub done: bool,
}

/// Recently cached messages whose server flags are re-read on every pass.
const FLAG_REFRESH: i64 = 40;

/// Fetch new mail from IMAP into the local store. Runs synchronously; call it off the UI thread.
pub fn sync_account(
    store: &Store,
    account: &Account,
    credential: Credential<'_>,
) -> Result<SyncReport, MailError> {
    let mut session = open_session(account, credential)?;
    let report = sync_session(&mut session, store, account)?;
    session.logout().map_err(imap_err)?;
    Ok(report)
}

/// One sync pass over a session that is already logged in.
pub fn sync_session<T: std::io::Read + std::io::Write>(
    session: AnySession<'_, T>,
    store: &Store,
    account: &Account,
) -> Result<SyncReport, MailError> {
    let mut report = SyncReport::default();

    let mailboxes = session.list(None, Some("*")).map_err(imap_err)?;
    let names: Vec<String> = mailboxes
        .iter()
        .map(|name| name.name().to_string())
        .collect();

    for raw_name in names {
        let role = role_for_mailbox(&raw_name);
        let mailbox = match session.select(raw_name.as_str()) {
            Ok(mailbox) => mailbox,
            Err(_) => continue,
        };
        let folder = store.ensure_folder(account.id, &folder_name_for_mailbox(&raw_name), &role)?;
        store.set_folder_imap_name(folder.id, &raw_name)?;
        let uidvalidity = mailbox.uid_validity.unwrap_or(0) as i64;
        let uidnext = mailbox.uid_next.unwrap_or(0) as i64;
        report.folders += 1;

        let (cached_validity, cached_next) = store.folder_state(folder.id)?;
        if cached_validity != 0 && cached_validity != uidvalidity {
            // UIDVALIDITY changed, so the cached UIDs no longer name the same messages.
            store.clear_folder_messages(folder.id)?;
        }
        let since = if cached_validity == uidvalidity && cached_next > 0 {
            cached_next
        } else {
            1
        };
        let mut wanted: Vec<u32> = Vec::new();
        match session.uid_search(format!("{since}:*")) {
            Ok(searched) => {
                for uid in searched {
                    if store.message_uid(folder.id, i64::from(uid))?.is_some() {
                        report.skipped += 1;
                    } else {
                        wanted.push(uid);
                    }
                }
            }
            // Some servers reject UID SEARCH outright. Their mailbox still syncs: the uids come
            // from a fetch of the folder's flags instead, and the cutoff is applied here.
            Err(_) => {
                let Ok(fetches) = session.uid_fetch("1:*", "(UID FLAGS)") else {
                    store.set_folder_state(folder.id, uidvalidity, uidnext)?;
                    continue;
                };
                for fetch in fetches.iter() {
                    let Some(uid) = fetch.uid else { continue };
                    if i64::from(uid) < since {
                        continue;
                    }
                    if store.message_uid(folder.id, i64::from(uid))?.is_some() {
                        report.skipped += 1;
                    } else {
                        wanted.push(uid);
                    }
                }
            }
        }
        // Newest first, capped so a first sync on a huge mailbox stays bounded.
        wanted.sort_unstable_by(|a, b| b.cmp(a));
        wanted.dedup();
        wanted.truncate(SYNC_BATCH);

        if !wanted.is_empty() {
            report.fetched += fetch_into_store(session, store, account, folder.id, &wanted)?;
        }

        refresh_flags(session, store, folder.id)?;
        store.set_folder_state(folder.id, uidvalidity, uidnext)?;
    }

    // One folder per pass walks towards older mail. A failure here is not worth failing the pass
    // over: the new mail above is already cached, and the UI can ask again on demand.
    let pending = store.folders_to_backfill(account.id)?;
    if let Some(folder) = pending.first() {
        let _ = backfill_on(session, store, account, folder.id);
    }

    Ok(report)
}

/// Fetch the messages behind these uids and write them into the store, newest first.
fn fetch_into_store<T: std::io::Read + std::io::Write>(
    session: AnySession<'_, T>,
    store: &Store,
    account: &Account,
    folder_id: i64,
    uids: &[u32],
) -> Result<usize, MailError> {
    if uids.is_empty() {
        return Ok(0);
    }
    let sequence = uids
        .iter()
        .map(u32::to_string)
        .collect::<Vec<_>>()
        .join(",");
    let fetches = session
        .uid_fetch(sequence, "(UID FLAGS RFC822)")
        .map_err(imap_err)?;
    let mut added = 0;
    for fetch in fetches.iter() {
        let Some(uid) = fetch.uid else { continue };
        if store.message_uid(folder_id, i64::from(uid))?.is_some() {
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
        let thread_id = store.assign_thread(account.id, &parsed.subject, parsed.date)?;
        let message_id = store.insert_message(&NewMessage {
            account_id: account.id,
            folder_id,
            thread_id: Some(thread_id),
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
            has_attachments: !parsed.attachments.is_empty(),
            calendar_invite: parsed.invite.as_deref(),
        })?;
        for part in &parsed.attachments {
            store.insert_attachment(&NewAttachment {
                message_id,
                filename: &part.filename,
                mime: &part.mime,
                size: part.size,
            })?;
        }
        store.apply_rules(message_id)?;
        added += 1;
    }
    Ok(added)
}

/// Pull the next batch of older mail for one folder.
///
/// A first sync only caches the newest messages, so the rest of the mailbox is walked backwards a
/// batch at a time: the app does one step per sync pass, and the UI can ask for another on demand.
pub fn backfill_folder(
    store: &Store,
    account: &Account,
    credential: Credential<'_>,
    folder_id: i64,
) -> Result<BackfillReport, MailError> {
    let mut session = open_session(account, credential)?;
    let report = backfill_on(&mut session, store, account, folder_id)?;
    session.logout().map_err(imap_err)?;
    Ok(report)
}

/// One step towards older mail, on a session that is already open.
pub fn backfill_on<T: std::io::Read + std::io::Write>(
    session: AnySession<'_, T>,
    store: &Store,
    account: &Account,
    folder_id: i64,
) -> Result<BackfillReport, MailError> {
    let done_report = BackfillReport {
        added: 0,
        done: true,
    };
    let Some(mailbox) = store.folder_imap_name(folder_id)? else {
        return Ok(done_report);
    };
    let (recorded, finished) = store.folder_backfill(folder_id)?;
    if finished {
        return Ok(done_report);
    }

    // Resume below the lowest uid already cached, or below where the last step stopped.
    let lowest = match (store.lowest_uid(folder_id)?, recorded) {
        (Some(cached), 0) => cached,
        (Some(cached), recorded) => cached.min(recorded),
        (None, recorded) => recorded,
    };
    if lowest <= 1 {
        // Uids start at 1, so there is nothing older to fetch.
        store.set_folder_backfill(folder_id, 0, true)?;
        return Ok(done_report);
    }

    session.select(mailbox.as_str()).map_err(imap_err)?;
    let range = format!("1:{}", lowest - 1);
    let mut candidates: Vec<u32> = match session.uid_search(range.as_str()) {
        Ok(found) => found.into_iter().collect(),
        // Servers that reject UID SEARCH still give their uids up in a fetch.
        Err(_) => session
            .uid_fetch(range.as_str(), "(UID)")
            .map_err(imap_err)?
            .iter()
            .filter_map(|fetch| fetch.uid)
            .collect(),
    };
    candidates.retain(|uid| i64::from(*uid) < lowest);
    candidates.sort_unstable_by(|a, b| b.cmp(a));
    candidates.dedup();
    let remaining = candidates.len();
    candidates.truncate(SYNC_BATCH);
    if candidates.is_empty() {
        store.set_folder_backfill(folder_id, 0, true)?;
        return Ok(done_report);
    }

    let added = fetch_into_store(session, store, account, folder_id, &candidates)?;
    let next = candidates
        .iter()
        .copied()
        .min()
        .map(i64::from)
        .unwrap_or(lowest);
    // A short batch means the walk reached the start of the mailbox.
    let done = remaining <= SYNC_BATCH;
    store.set_folder_backfill(folder_id, next, done)?;
    Ok(BackfillReport { added, done })
}

/// Newest messages one JMAP sync pass caches per mailbox.
const JMAP_BATCH: usize = 100;

/// Open a JMAP session for an account, from its stored session address.
fn jmap_session(account: &Account, credential: Credential<'_>) -> Result<jmap::Session, MailError> {
    let base = account
        .jmap_url
        .clone()
        .ok_or_else(|| MailError::Config("no JMAP address for this account".to_string()))?;
    let login = account
        .username
        .clone()
        .unwrap_or_else(|| account.email.clone());
    jmap::discover(&base, &login, credential)
}

/// Fetch new mail from a JMAP server into the local store. Runs synchronously.
pub fn sync_jmap_account(
    store: &Store,
    account: &Account,
    credential: Credential<'_>,
) -> Result<SyncReport, MailError> {
    let session = jmap_session(account, credential)?;
    let mut report = SyncReport::default();

    for mailbox in jmap::mailboxes(&session, credential)? {
        let role = match mailbox.role.as_deref() {
            Some(role) => role_for_mailbox(role),
            None => role_for_mailbox(&mailbox.name),
        };
        let folder =
            store.ensure_folder(account.id, &folder_name_for_mailbox(&mailbox.name), &role)?;
        store.set_folder_imap_name(folder.id, &mailbox.id)?;
        report.folders += 1;

        let (added, skipped) = insert_jmap_emails(
            store,
            account,
            folder.id,
            jmap::emails(&session, credential, &mailbox.id, JMAP_BATCH)?,
        )?;
        report.fetched += added;
        report.skipped += skipped;
    }

    Ok(report)
}

/// Write JMAP messages into the store, skipping the ones already cached.
fn insert_jmap_emails(
    store: &Store,
    account: &Account,
    folder_id: i64,
    emails: Vec<jmap::Email>,
) -> Result<(usize, usize), MailError> {
    let mut added = 0;
    let mut skipped = 0;
    for email in emails {
        if store
            .server_message_id_in_folder(folder_id, &email.id)?
            .is_some()
        {
            skipped += 1;
            continue;
        }
        let to_refs: Vec<&str> = email.to.iter().map(String::as_str).collect();
        let snippet = snippet_of(&email.body_text);
        let cleaned_html = email.body_html.as_deref().map(sanitize_html);
        let thread_id = store.assign_thread(account.id, &email.subject, email.received_at)?;
        let message_id = store.insert_message(&NewMessage {
            account_id: account.id,
            folder_id,
            thread_id: Some(thread_id),
            uid: None,
            from_name: email.from_name.as_deref(),
            from_email: email.from_email.as_deref(),
            to: &to_refs,
            subject: &email.subject,
            snippet: &snippet,
            body_text: Some(&email.body_text),
            body_html: cleaned_html.as_deref(),
            date: email.received_at,
            is_read: email.is_read(),
            is_starred: email.is_starred(),
            has_attachments: email.has_attachment,
            calendar_invite: None,
        })?;
        store.set_message_server_id(message_id, &email.id)?;
        store.apply_rules(message_id)?;
        added += 1;
    }
    Ok((added, skipped))
}

/// Pull the next batch of older mail for one JMAP mailbox.
///
/// The walk goes backwards in time from the oldest message already cached, so new mail arriving
/// meanwhile cannot push older messages out of reach.
pub fn backfill_jmap_folder(
    store: &Store,
    account: &Account,
    credential: Credential<'_>,
    folder_id: i64,
) -> Result<BackfillReport, MailError> {
    let done_report = BackfillReport {
        added: 0,
        done: true,
    };
    let Some(mailbox_id) = store.folder_imap_name(folder_id)? else {
        return Ok(done_report);
    };
    if store.folder_backfill(folder_id)?.1 {
        return Ok(done_report);
    }
    let Some(before) = store.oldest_date(folder_id)? else {
        store.set_folder_backfill(folder_id, 0, true)?;
        return Ok(done_report);
    };

    let session = jmap_session(account, credential)?;
    let emails = jmap::emails_before(&session, credential, &mailbox_id, JMAP_BATCH, before)?;
    let short_page = emails.len() < JMAP_BATCH;
    let (added, _) = insert_jmap_emails(store, account, folder_id, emails)?;
    // A short page, or a page that brought nothing new, ends the walk.
    let done = short_page || added == 0;
    store.set_folder_backfill(folder_id, 0, done)?;
    Ok(BackfillReport { added, done })
}

/// Read and star flags for one JMAP message.
pub fn jmap_set_flags(
    account: &Account,
    credential: Credential<'_>,
    email_id: &str,
    seen: Option<bool>,
    flagged: Option<bool>,
) -> Result<(), MailError> {
    let session = jmap_session(account, credential)?;
    let mut keywords: Vec<(&str, bool)> = Vec::new();
    if let Some(seen) = seen {
        keywords.push(("$seen", seen));
    }
    if let Some(flagged) = flagged {
        keywords.push(("$flagged", flagged));
    }
    if keywords.is_empty() {
        return Ok(());
    }
    jmap::set_keywords(&session, credential, email_id, &keywords)
}

/// The server mailbox id for one of an account's folder roles.
pub fn jmap_mailbox_id(
    session: &jmap::Session,
    credential: Credential<'_>,
    role: &FolderRole,
) -> Result<Option<String>, MailError> {
    let wanted = role.as_str();
    Ok(jmap::mailboxes(session, credential)?
        .into_iter()
        .find(|mailbox| mailbox.role.as_deref() == Some(wanted))
        .map(|mailbox| mailbox.id))
}

/// Move one JMAP message into the folder with the given role.
pub fn jmap_move(
    account: &Account,
    credential: Credential<'_>,
    email_id: &str,
    role: &FolderRole,
) -> Result<(), MailError> {
    let session = jmap_session(account, credential)?;
    let Some(mailbox_id) = jmap_mailbox_id(&session, credential, role)? else {
        return Err(MailError::Config(format!(
            "this account has no {} mailbox",
            role.as_str()
        )));
    };
    jmap::move_email(&session, credential, email_id, &mailbox_id)
}

/// Destroy one JMAP message.
pub fn jmap_delete(
    account: &Account,
    credential: Credential<'_>,
    email_id: &str,
) -> Result<(), MailError> {
    let session = jmap_session(account, credential)?;
    jmap::destroy_email(&session, credential, email_id)
}

/// Send one message through JMAP submission.
pub fn jmap_send(
    account: &Account,
    credential: Credential<'_>,
    message: &OutgoingMessage<'_>,
) -> Result<(), MailError> {
    let session = jmap_session(account, credential)?;
    jmap::send(
        &session,
        credential,
        &jmap::Outgoing {
            from_name: message.from_name,
            to: message.to,
            cc: message.cc,
            subject: message.subject,
            body: message.body,
        },
    )?;
    Ok(())
}

/// Verify JMAP credentials, returning how many mailboxes the account exposes.
pub fn check_jmap_login(account: &Account, credential: Credential<'_>) -> Result<usize, MailError> {
    let session = jmap_session(account, credential)?;
    Ok(jmap::mailboxes(&session, credential)?.len())
}
/// Newest messages one Proton sync pass caches per mailbox.
const PROTON_BATCH: usize = 50;

/// How to reach a Proton account: the helper, its session file, and the password when one is known.
#[derive(Debug, Clone, Copy)]
pub struct ProtonConnection<'a> {
    pub program: &'a Path,
    pub state: &'a Path,
    pub password: Option<&'a str>,
    /// Unlocks the keys when the account keeps that password separate from the login one.
    pub mailbox_password: Option<&'a str>,
}

/// Open the Proton sidecar, signing in with the password when one is given and resuming the stored
/// session otherwise.
fn proton_session(
    connection: &ProtonConnection<'_>,
    account: &Account,
) -> Result<proton_sidecar::Sidecar, MailError> {
    let mut sidecar = proton_sidecar::Sidecar::start(connection.program, connection.state)?;
    // A stored session is enough for mail, and signing in again would ask Proton for a fresh check
    // every time; the password is only used when there is no usable session.
    if sidecar.resume().is_ok() {
        return Ok(sidecar);
    }
    match connection.password {
        Some(password) => sidecar.login(
            &account.email,
            password,
            None,
            connection.mailbox_password,
            None,
        )?,
        None => sidecar.resume()?,
    }
    Ok(sidecar)
}

/// Verify Proton credentials, returning how many mailboxes the account exposes.
pub fn check_proton_login(
    program: &Path,
    state: &Path,
    username: &str,
    password: &str,
    mailbox_password: Option<&str>,
    verification: Option<&proton_sidecar::Challenge>,
) -> Result<usize, MailError> {
    let mut sidecar = proton_sidecar::Sidecar::start(program, state)?;
    sidecar.login(username, password, None, mailbox_password, verification)?;
    Ok(sidecar.mailboxes()?.len())
}

/// Fetch new mail from a Proton account into the local store, decrypting through the sidecar.
pub fn sync_proton_account(
    store: &Store,
    account: &Account,
    connection: &ProtonConnection<'_>,
) -> Result<SyncReport, MailError> {
    let mut sidecar = proton_session(connection, account)?;
    let mut report = SyncReport::default();

    for mailbox in sidecar.mailboxes()? {
        let role = role_for_mailbox(&mailbox.name);
        let folder =
            store.ensure_folder(account.id, &folder_name_for_mailbox(&mailbox.name), &role)?;
        store.set_folder_imap_name(folder.id, &mailbox.name)?;
        report.folders += 1;

        let page = sidecar.messages(&mailbox.name, PROTON_BATCH)?;
        let (added, skipped) =
            insert_proton_messages(store, account, folder.id, &mut sidecar, page)?;
        report.fetched += added;
        report.skipped += skipped;
    }

    Ok(report)
}

/// Write Proton messages into the store, decrypting each body, and skip the ones already cached.
fn insert_proton_messages(
    store: &Store,
    account: &Account,
    folder_id: i64,
    sidecar: &mut proton_sidecar::Sidecar,
    summaries: Vec<proton_sidecar::Message>,
) -> Result<(usize, usize), MailError> {
    let mut added = 0;
    let mut skipped = 0;
    for summary in summaries {
        if store
            .server_message_id_in_folder(folder_id, &summary.id)?
            .is_some()
        {
            skipped += 1;
            continue;
        }
        let body = sidecar.read(&summary.id)?;
        let is_html = body.mime_type.contains("html");
        let text = if is_html {
            String::new()
        } else {
            body.body.clone()
        };
        let html = if is_html {
            Some(sanitize_html(&body.body))
        } else {
            None
        };
        let plain = if text.is_empty() { &body.body } else { &text };
        let snippet = snippet_of(plain);
        let thread_id = store.assign_thread(account.id, &body.subject, body.time)?;
        let to_refs: Vec<&str> = body.to.iter().map(String::as_str).collect();
        let message_id = store.insert_message(&NewMessage {
            account_id: account.id,
            folder_id,
            thread_id: Some(thread_id),
            uid: None,
            from_name: None,
            from_email: Some(&body.from),
            to: &to_refs,
            subject: &body.subject,
            snippet: &snippet,
            body_text: Some(plain),
            body_html: html.as_deref(),
            date: body.time,
            is_read: !summary.unread,
            is_starred: false,
            has_attachments: !body.attachments.is_empty(),
            calendar_invite: None,
        })?;
        store.set_message_server_id(message_id, &summary.id)?;
        store.apply_rules(message_id)?;
        added += 1;
    }
    Ok((added, skipped))
}

/// Pull the next page of older mail for one Proton mailbox.
///
/// Proton's API pages a mailbox rather than filtering it by date, so the page number is the
/// cursor. A page that brings nothing new ends the walk.
pub fn backfill_proton_folder(
    store: &Store,
    account: &Account,
    connection: &ProtonConnection<'_>,
    folder_id: i64,
) -> Result<BackfillReport, MailError> {
    let done_report = BackfillReport {
        added: 0,
        done: true,
    };
    let Some(mailbox) = store.folder_imap_name(folder_id)? else {
        return Ok(done_report);
    };
    let (cursor, finished) = store.folder_backfill(folder_id)?;
    if finished {
        return Ok(done_report);
    }
    // The first page is the newest mail, which the sync pass already cached.
    let page = cursor.max(1) as usize;
    let mut sidecar = proton_session(connection, account)?;
    let summaries = sidecar.messages_page(&mailbox, PROTON_BATCH, page)?;
    let short_page = summaries.len() < PROTON_BATCH;
    let (added, _) = insert_proton_messages(store, account, folder_id, &mut sidecar, summaries)?;
    let done = short_page || added == 0;
    store.set_folder_backfill(folder_id, (page + 1) as i64, done)?;
    Ok(BackfillReport { added, done })
}

/// Send one message through a Proton account, encrypting through the sidecar.
pub fn proton_send(
    account: &Account,
    connection: &ProtonConnection<'_>,
    message: &OutgoingMessage<'_>,
) -> Result<(), MailError> {
    let mut sidecar = proton_session(connection, account)?;
    sidecar.send(message.to, message.cc, message.subject, message.body)
}

/// Push read and star flags for one Proton message.
pub fn proton_set_flags(
    connection: &ProtonConnection<'_>,
    account: &Account,
    message_id: &str,
    read: Option<bool>,
    starred: Option<bool>,
) -> Result<(), MailError> {
    let mut sidecar = proton_session(connection, account)?;
    sidecar.flags(message_id, read, starred)
}

/// Move one Proton message between mailboxes, named as the sidebar shows them.
pub fn proton_move(
    connection: &ProtonConnection<'_>,
    account: &Account,
    message_id: &str,
    from: &str,
    to: &str,
) -> Result<(), MailError> {
    let mut sidecar = proton_session(connection, account)?;
    sidecar.move_message(message_id, from, to)
}

/// Remove one Proton message.
pub fn proton_delete(
    connection: &ProtonConnection<'_>,
    account: &Account,
    message_id: &str,
) -> Result<(), MailError> {
    let mut sidecar = proton_session(connection, account)?;
    sidecar.delete(message_id)
}

/// Create a mailbox on the server: IMAP `CREATE`, or a JMAP `Mailbox/set`.
pub fn create_mailbox(
    account: &Account,
    credential: Credential<'_>,
    name: &str,
) -> Result<(), MailError> {
    if account.kind == AccountKind::Jmap {
        let session = jmap_session(account, credential)?;
        jmap::create_mailbox(&session, credential, name)?;
        return Ok(());
    }
    let mut session = open_session(account, credential)?;
    session.create(name).map_err(imap_err)?;
    session.logout().map_err(imap_err)?;
    Ok(())
}

/// Rename a mailbox on the server. For JMAP the `from` value is the mailbox id.
pub fn rename_mailbox(
    account: &Account,
    credential: Credential<'_>,
    from: &str,
    to: &str,
) -> Result<(), MailError> {
    if account.kind == AccountKind::Jmap {
        let session = jmap_session(account, credential)?;
        jmap::rename_mailbox(&session, credential, from, to)?;
        return Ok(());
    }
    let mut session = open_session(account, credential)?;
    session.rename(from, to).map_err(imap_err)?;
    session.logout().map_err(imap_err)?;
    Ok(())
}

/// Delete a mailbox on the server. For JMAP the `name` value is the mailbox id.
pub fn delete_mailbox(
    account: &Account,
    credential: Credential<'_>,
    name: &str,
) -> Result<(), MailError> {
    if account.kind == AccountKind::Jmap {
        let session = jmap_session(account, credential)?;
        jmap::destroy_mailbox(&session, credential, name)?;
        return Ok(());
    }
    let mut session = open_session(account, credential)?;
    session.delete(name).map_err(imap_err)?;
    session.logout().map_err(imap_err)?;
    Ok(())
}

/// Push one tag to a JMAP server as a custom keyword. IMAP servers keep tags local.
pub fn jmap_set_tag_keyword(
    account: &Account,
    credential: Credential<'_>,
    email_id: &str,
    keyword: &str,
    on: bool,
) -> Result<(), MailError> {
    let session = jmap_session(account, credential)?;
    jmap::set_keywords(&session, credential, email_id, &[(keyword, on)])
}

/// The keyword a tag is pushed as, lowercased so every server accepts it.
pub fn tag_keyword(name: &str) -> String {
    let slug: String = name
        .trim()
        .to_lowercase()
        .chars()
        .map(|character| {
            if character.is_alphanumeric() {
                character
            } else {
                '-'
            }
        })
        .collect();
    let slug = slug.trim_matches('-').to_string();
    if slug.is_empty() {
        "tag".to_string()
    } else {
        format!("trpn-tag-{slug}")
    }
}

/// What one calendar sync pass changed.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct CalendarSyncReport {
    pub calendars: usize,
    pub events: usize,
    pub removed: usize,
}

/// How far either side of today a calendar sync asks for events.
const CALENDAR_PAST_DAYS: i64 = 365;
const CALENDAR_FUTURE_DAYS: i64 = 730;

fn trailing_slash(value: &str) -> String {
    if value.ends_with('/') {
        value.to_string()
    } else {
        format!("{value}/")
    }
}

/// Pull every CalDAV collection reachable from an account's calendar URL into the store.
pub fn sync_calendars(
    store: &Store,
    account: &Account,
    url: &str,
    username: &str,
    password: &str,
) -> Result<CalendarSyncReport, MailError> {
    let mut report = CalendarSyncReport::default();
    let now = now_ts();
    let start = now - CALENDAR_PAST_DAYS * 86_400;
    let end = now + CALENDAR_FUTURE_DAYS * 86_400;

    for calendar in caldav::discover(url, username, password)? {
        let color = calendar
            .color
            .as_deref()
            .map(normalize_color)
            .unwrap_or_else(|| "#3b82f6".to_string());
        let stored = store.add_calendar_source(
            Some(account.id),
            &calendar.name,
            &color,
            &calendar.href,
            Some(username),
        )?;
        let resources = caldav::fetch_events(&calendar.href, username, password, start, end)?;
        let mut live: Vec<String> = Vec::new();
        for resource in &resources {
            live.push(resource.href.clone());
            for event in ics::parse_events(&resource.data) {
                store.upsert_dav_event(
                    stored.id,
                    &resource.href,
                    resource.etag.as_deref(),
                    &CalendarEventInput {
                        id: None,
                        calendar_id: stored.id,
                        uid: Some(event.uid),
                        summary: event.summary,
                        location: event.location,
                        description: event.description,
                        starts_at: event.starts_at,
                        ends_at: event.ends_at,
                        all_day: event.all_day,
                        rrule: event.rrule,
                        reminder_minutes: event.reminder_minutes,
                    },
                    Some(&resource.data),
                )?;
                report.events += 1;
            }
        }
        for id in store.stale_event_ids(stored.id, &live)? {
            store.delete_event(id)?;
            report.removed += 1;
        }
        report.calendars += 1;
    }
    Ok(report)
}

/// CalDAV servers return colours as `#RRGGBBAA`; the UI stores `#RRGGBB`.
fn normalize_color(value: &str) -> String {
    let trimmed = value.trim();
    if trimmed.len() == 9 && trimmed.starts_with('#') {
        return trimmed[..7].to_string();
    }
    if trimmed.starts_with('#') && (trimmed.len() == 4 || trimmed.len() == 7) {
        return trimmed.to_string();
    }
    "#3b82f6".to_string()
}

/// Upload one event to its collection, creating it or replacing the stored copy.
pub fn push_calendar_event(
    store: &Store,
    source: &CalendarSource,
    username: &str,
    password: &str,
    event_id: i64,
) -> Result<(), MailError> {
    let Some(collection) = source.url.as_deref() else {
        return Ok(());
    };
    let event = store
        .event(event_id)?
        .ok_or_else(|| MailError::Config(format!("unknown event {event_id}")))?;
    let stored = store.stored_event(event_id)?;
    let uid = stored
        .as_ref()
        .and_then(|stored| stored.uid.clone())
        .or_else(|| event.uid.clone())
        .unwrap_or_else(|| format!("trpn-{event_id}@trpn.mail"));
    let payload = ics::build_event(&ics::IcsEvent {
        uid: uid.clone(),
        summary: event.summary.clone(),
        description: event.description.clone(),
        location: event.location.clone(),
        starts_at: event.starts_at,
        ends_at: event.ends_at,
        all_day: event.all_day,
        rrule: event.rrule.clone(),
        reminder_minutes: event.reminder_minutes,
    });
    let href = stored
        .as_ref()
        .and_then(|stored| stored.href.clone())
        .unwrap_or_else(|| {
            format!(
                "{}{}.ics",
                trailing_slash(collection),
                uid.replace(['/', '\\', ' ', ':'], "-")
            )
        });
    let etag = stored.as_ref().and_then(|stored| stored.etag.clone());
    let new_etag = caldav::put_event(&href, username, password, &payload, etag.as_deref())?;
    store
        .set_event_href(event_id, &href, new_etag.as_deref())
        .map_err(|error| MailError::Config(error.to_string()))?;
    Ok(())
}

/// Remove one event from its collection.
pub fn delete_calendar_event(
    href: &str,
    etag: Option<&str>,
    username: &str,
    password: &str,
) -> Result<(), MailError> {
    caldav::delete_resource(href, username, password, etag)
}

/// What one contacts sync pass changed.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct ContactSyncReport {
    pub address_books: usize,
    pub contacts: usize,
    pub removed: usize,
}

/// Pull every CardDAV address book reachable from an account's contacts URL into the store.
pub fn sync_contacts(
    store: &Store,
    account: &Account,
    url: &str,
    username: &str,
    password: &str,
) -> Result<ContactSyncReport, MailError> {
    let mut report = ContactSyncReport::default();
    for book in carddav::discover(url, username, password)? {
        store.add_address_book(Some(account.id), &book.name, &book.href, Some(username))?;
        let resources = carddav::fetch_cards(&book.href, username, password)?;
        let mut live: Vec<String> = Vec::new();
        for resource in &resources {
            live.push(resource.href.clone());
            for card in vcard::parse_cards(&resource.data) {
                store.upsert_dav_contact(
                    account.id,
                    &resource.href,
                    resource.etag.as_deref(),
                    &ContactInput {
                        id: None,
                        uid: Some(card.uid),
                        name: card.name,
                        email: card.email,
                        organization: card.organization,
                        notes: card.notes,
                    },
                )?;
                report.contacts += 1;
            }
        }
        for id in store.stale_contact_ids(account.id, &live)? {
            store.delete_contact(id)?;
            report.removed += 1;
        }
        report.address_books += 1;
    }
    Ok(report)
}

/// Upload one contact to its address book, creating it or replacing the stored copy.
pub fn push_contact(
    store: &Store,
    href_url: &str,
    account_id: i64,
    username: &str,
    password: &str,
    contact_id: i64,
) -> Result<(), MailError> {
    let contact = store
        .contact(contact_id)?
        .ok_or_else(|| MailError::Config(format!("unknown contact {contact_id}")))?;
    let stored = store.stored_contact(contact_id)?;
    let uid = stored
        .as_ref()
        .and_then(|stored| stored.uid.clone())
        .unwrap_or_else(|| format!("trpn-{contact_id}@trpn.mail"));
    let payload = vcard::build_card(&vcard::VCard {
        uid: uid.clone(),
        name: contact.name.clone(),
        email: contact.email.clone(),
        organization: contact.organization.clone(),
        notes: contact.notes.clone(),
    });
    let href = stored
        .as_ref()
        .and_then(|stored| stored.href.clone())
        .unwrap_or_else(|| {
            format!(
                "{}{}.vcf",
                trailing_slash(href_url),
                uid.replace(['/', '\\', ' ', ':'], "-")
            )
        });
    let etag = stored.as_ref().and_then(|stored| stored.etag.clone());
    let new_etag = carddav::put_card(&href, username, password, &payload, etag.as_deref())?;
    store.set_contact_href(contact_id, &href, new_etag.as_deref())?;
    store.set_contact_account(contact_id, account_id, &uid)?;
    Ok(())
}

/// Remove one contact from its address book.
///
/// The store is taken for symmetry with the other writers; callers remove the row locally first,
/// so the contact is addressed by the href and validator read before that.
pub fn delete_dav_contact(
    href: &str,
    username: &str,
    password: &str,
    etag: Option<&str>,
) -> Result<(), MailError> {
    carddav::delete_resource(href, username, password, etag)
}

/// Read flags for the newest cached messages so reads and stars made elsewhere show up here.
fn refresh_flags<T: std::io::Read + std::io::Write>(
    session: AnySession<'_, T>,
    store: &Store,
    folder_id: i64,
) -> Result<(), MailError> {
    let recent = store.recent_uid_flags(folder_id, FLAG_REFRESH)?;
    if recent.is_empty() {
        return Ok(());
    }
    let sequence = recent
        .iter()
        .map(|entry| entry.uid.to_string())
        .collect::<Vec<_>>()
        .join(",");
    let Ok(fetches) = session.uid_fetch(sequence, "(UID FLAGS)") else {
        return Ok(());
    };
    for fetch in fetches.iter() {
        let Some(uid) = fetch.uid else { continue };
        let Some(entry) = recent.iter().find(|entry| entry.uid == i64::from(uid)) else {
            continue;
        };
        let flags: Vec<String> = fetch.flags().iter().map(|flag| flag.to_string()).collect();
        let read = flags.iter().any(|flag| flag.eq_ignore_ascii_case("\\Seen"));
        let starred = flags
            .iter()
            .any(|flag| flag.eq_ignore_ascii_case("\\Flagged"));
        if entry.is_read != read || entry.is_starred != starred {
            store.set_flags_from_server(entry.message_id, read, starred)?;
        }
    }
    Ok(())
}

/// Move one message into another mailbox on the server.
///
/// Uses IMAP MOVE (RFC 6851) where the server advertises it, and copy-then-expunge otherwise.
pub fn move_message(
    account: &Account,
    credential: Credential<'_>,
    mailbox: &str,
    uid: u32,
    target_mailbox: &str,
) -> Result<(), MailError> {
    let mut session = open_session(account, credential)?;
    move_on(&mut session, mailbox, uid, target_mailbox)?;
    session.logout().map_err(imap_err)?;
    Ok(())
}

/// Move one message of an open session into another mailbox.
pub fn move_on<T: std::io::Read + std::io::Write>(
    session: AnySession<'_, T>,
    mailbox: &str,
    uid: u32,
    target_mailbox: &str,
) -> Result<(), MailError> {
    session.select(mailbox).map_err(imap_err)?;
    if session.uid_mv(uid_set(uid), target_mailbox).is_ok() {
        return Ok(());
    }
    session
        .uid_copy(uid_set(uid), target_mailbox)
        .map_err(imap_err)?;
    session
        .uid_store(uid_set(uid), "+FLAGS (\\Deleted)")
        .map_err(imap_err)?;
    session.uid_expunge(uid_set(uid)).map_err(imap_err)?;
    Ok(())
}

/// Permanently remove one message from the server.
pub fn delete_message(
    account: &Account,
    credential: Credential<'_>,
    mailbox: &str,
    uid: u32,
) -> Result<(), MailError> {
    let mut session = open_session(account, credential)?;
    delete_on(&mut session, mailbox, uid)?;
    session.logout().map_err(imap_err)?;
    Ok(())
}

/// Permanently remove one message of an open session.
pub fn delete_on<T: std::io::Read + std::io::Write>(
    session: AnySession<'_, T>,
    mailbox: &str,
    uid: u32,
) -> Result<(), MailError> {
    session.select(mailbox).map_err(imap_err)?;
    session
        .uid_store(uid_set(uid), "+FLAGS (\\Deleted)")
        .map_err(imap_err)?;
    // UIDPLUS expunges only the message we just flagged, so a parallel client keeps its own.
    if session.uid_expunge(uid_set(uid)).is_err() {
        session.expunge().map_err(imap_err)?;
    }
    Ok(())
}

/// Append a raw RFC822 message to a mailbox, creating it when the server has no such folder.
///
/// The copy is appended `\Seen`, so a Sent copy does not surface as unread anywhere else.
pub fn append_message(
    account: &Account,
    credential: Credential<'_>,
    mailbox: &str,
    raw: &[u8],
) -> Result<(), MailError> {
    let mut session = open_session(account, credential)?;
    append_on(&mut session, mailbox, raw)?;
    session.logout().map_err(imap_err)?;
    Ok(())
}

/// Append a raw message to a mailbox of an open session, creating the mailbox when it is missing.
pub fn append_on<T: std::io::Read + std::io::Write>(
    session: AnySession<'_, T>,
    mailbox: &str,
    raw: &[u8],
) -> Result<(), MailError> {
    use imap::types::Flag;

    let flags = [Flag::Seen];
    if session.append_with_flags(mailbox, raw, &flags).is_err() {
        session.create(mailbox).map_err(imap_err)?;
        session
            .append_with_flags(mailbox, raw, &flags)
            .map_err(imap_err)?;
    }
    Ok(())
}

/// Download the complete RFC822 message behind one UID.
pub fn fetch_raw(
    account: &Account,
    credential: Credential<'_>,
    mailbox: &str,
    uid: u32,
) -> Result<Vec<u8>, MailError> {
    let mut session = open_session(account, credential)?;
    let body = fetch_raw_on(&mut session, mailbox, uid)?;
    session.logout().map_err(imap_err)?;
    Ok(body)
}

/// Download the complete RFC822 message behind one UID from an open session.
pub fn fetch_raw_on<T: std::io::Read + std::io::Write>(
    session: AnySession<'_, T>,
    mailbox: &str,
    uid: u32,
) -> Result<Vec<u8>, MailError> {
    session.select(mailbox).map_err(imap_err)?;
    let fetches = session
        .uid_fetch(uid_set(uid), "(UID RFC822)")
        .map_err(imap_err)?;
    let body = fetches
        .iter()
        .find_map(|fetch| fetch.body().map(<[u8]>::to_vec));
    body.ok_or_else(|| {
        MailError::Config(format!(
            "message {uid} is no longer available on the server"
        ))
    })
}

/// Hold an IMAP connection on IDLE and report whether the mailbox changed before the timeout.
///
/// RFC 2177 asks clients to re-issue IDLE before the server's inactivity timeout, so callers
/// pass a timeout well under 30 minutes and simply call this again.
pub fn wait_for_mail(
    account: &Account,
    credential: Credential<'_>,
    mailbox: &str,
    timeout: std::time::Duration,
) -> Result<bool, MailError> {
    use imap::extensions::idle::WaitOutcome;

    let mut session = open_session(account, credential)?;
    session.select(mailbox).map_err(imap_err)?;
    let outcome = session
        .idle()
        .map_err(imap_err)?
        .wait_with_timeout(timeout)
        .map_err(imap_err)?;
    let _ = session.logout();
    Ok(matches!(outcome, WaitOutcome::MailboxChanged))
}

/// What one import pass added.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct ImportReport {
    pub imported: usize,
    pub skipped: usize,
}

/// Split an mbox stream into its messages.
///
/// A message starts at a line beginning with `From ` and ends before the next one; the
/// `>From ` escaping mboxrd writers use is undone as each message is copied out.
pub fn split_mbox(input: &[u8]) -> Vec<Vec<u8>> {
    let mut messages: Vec<Vec<u8>> = Vec::new();
    let mut current: Vec<u8> = Vec::new();

    for line in input.split_inclusive(|byte| *byte == b'\n') {
        if line.starts_with(b"From ") {
            if !current.is_empty() {
                messages.push(std::mem::take(&mut current));
            }
            continue;
        }
        // A bare .eml file has no separator line, so the whole input becomes one message.
        let escaped = line.starts_with(b">From ");
        current.extend_from_slice(if escaped { &line[1..] } else { line });
    }
    if !current.is_empty() {
        messages.push(current);
    }
    messages
}

/// Import an mbox archive or a single `.eml` message into a folder already in the store.
///
/// Imported mail is cached locally like synced mail: threads, attachments, invitations, and
/// rules all apply. UIDs stay empty, so a later sync of the same folder cannot collide.
pub fn import_messages(
    store: &Store,
    account: &Account,
    folder_id: i64,
    data: &[u8],
) -> Result<ImportReport, MailError> {
    let mut report = ImportReport::default();
    for raw in split_mbox(data) {
        let flags: Vec<String> = Vec::new();
        let Some(parsed) = parse_message(&raw, &flags) else {
            report.skipped += 1;
            continue;
        };
        let to_refs: Vec<&str> = parsed.to.iter().map(String::as_str).collect();
        let snippet = snippet_of(&parsed.body_text);
        let cleaned_html = parsed.body_html.as_deref().map(sanitize_html);
        let thread_id = store.assign_thread(account.id, &parsed.subject, parsed.date)?;
        let message_id = store.insert_message(&NewMessage {
            account_id: account.id,
            folder_id,
            thread_id: Some(thread_id),
            uid: None,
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
            has_attachments: !parsed.attachments.is_empty(),
            calendar_invite: parsed.invite.as_deref(),
        })?;
        for part in &parsed.attachments {
            store.insert_attachment(&NewAttachment {
                message_id,
                filename: &part.filename,
                mime: &part.mime,
                size: part.size,
            })?;
        }
        store.apply_rules(message_id)?;
        report.imported += 1;
    }
    Ok(report)
}

/// Pull one attachment out of a raw message by filename.
pub fn extract_attachment(raw: &[u8], filename: &str) -> Option<(String, Vec<u8>)> {
    let parsed = mail_parser::MessageParser::default().parse(raw)?;
    let part = parsed
        .attachments()
        .into_iter()
        .find(|part| part.attachment_name() == Some(filename))?;
    Some((mime_for_part(part), part.contents().to_vec()))
}

/// Connect to IMAP and log in, returning how many mailboxes the account exposes.
/// Used by the add-account wizard to verify credentials before anything is saved.
pub fn check_login(
    host: &str,
    port: u16,
    username: &str,
    credential: Credential<'_>,
) -> Result<usize, MailError> {
    let tls = native_tls::TlsConnector::builder().build()?;
    let client = imap::connect((host, port), host, &tls).map_err(imap_err)?;
    let mut session = login_session(client, username, credential)?;
    let count = check_session(&mut session)?;
    session.logout().map_err(imap_err)?;
    Ok(count)
}

/// Mailbox count for a session that is already logged in.
pub fn check_session<T: std::io::Read + std::io::Write>(
    session: AnySession<'_, T>,
) -> Result<usize, MailError> {
    let mailboxes = session.list(None, Some("*")).map_err(imap_err)?;
    Ok(mailboxes.len())
}

/// Push local flag changes for one message back to the server (best effort).
pub fn set_flags(
    account: &Account,
    credential: Credential<'_>,
    mailbox: &str,
    uid: u32,
    seen: bool,
    flagged: bool,
) -> Result<(), MailError> {
    let mut session = open_session(account, credential)?;
    set_flags_on(&mut session, mailbox, uid, seen, flagged)?;
    session.logout().map_err(imap_err)?;
    Ok(())
}

/// Store read and starred flags on one message of an open session.
pub fn set_flags_on<T: std::io::Read + std::io::Write>(
    session: AnySession<'_, T>,
    mailbox: &str,
    uid: u32,
    seen: bool,
    flagged: bool,
) -> Result<(), MailError> {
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

/// Build the RFC822 message for an outgoing send.
///
/// The same bytes go to SMTP and to the account's Sent folder, so both copies match.
pub fn build_message(
    account: &Account,
    message: &OutgoingMessage<'_>,
) -> Result<lettre::Message, MailError> {
    use lettre::Message;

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
    builder
        .body(message.body.to_string())
        .map_err(|err| MailError::Config(err.to_string()))
}

/// Formatted RFC822 bytes of a built message, ready to APPEND to the Sent folder.
pub fn message_bytes(message: &lettre::Message) -> Vec<u8> {
    message.formatted()
}

/// SMTP submission transport for an account: implicit TLS on 465, STARTTLS everywhere else.
fn smtp_transport(
    account: &Account,
    credential: Credential<'_>,
) -> Result<lettre::transport::smtp::SmtpTransport, MailError> {
    use lettre::transport::smtp::authentication::{Credentials, Mechanism};
    use lettre::transport::smtp::client::{Tls, TlsParameters};
    use lettre::transport::smtp::SmtpTransport;

    let host = account
        .smtp_host
        .clone()
        .ok_or_else(|| MailError::Config("no SMTP host for this account".to_string()))?;
    let port = account.smtp_port.unwrap_or(465).clamp(1, u16::MAX as i64) as u16;
    let login = account
        .username
        .clone()
        .unwrap_or_else(|| account.email.clone());

    let tls_parameters =
        TlsParameters::new(host.clone()).map_err(|err| MailError::Config(err.to_string()))?;
    let tls = if port == 465 {
        Tls::Wrapper(tls_parameters)
    } else {
        Tls::Required(tls_parameters)
    };
    let builder = SmtpTransport::builder_dangerous(host).port(port).tls(tls);
    let builder = match credential {
        Credential::Password(password) => {
            builder.credentials(Credentials::new(login, password.to_string()))
        }
        // XOAUTH2 sends the access token as the password, so the mechanism must be named.
        Credential::OAuthToken(token) => builder
            .credentials(Credentials::new(login, token.to_string()))
            .authentication(vec![Mechanism::Xoauth2]),
    };
    Ok(builder.build())
}

/// Hand a built message to SMTP submission.
pub fn send_message(
    account: &Account,
    credential: Credential<'_>,
    message: &lettre::Message,
) -> Result<(), MailError> {
    send_via(&smtp_transport(account, credential)?, message)
}

/// Hand a message to an SMTP transport that is already built.
pub fn send_via(
    transport: &lettre::transport::smtp::SmtpTransport,
    message: &lettre::Message,
) -> Result<(), MailError> {
    use lettre::Transport;

    transport
        .send(message)
        .map_err(|err| MailError::Config(err.to_string()))?;
    Ok(())
}

/// Deliver a raw RFC822 message that was queued earlier, rebuilding its envelope from the headers.
pub fn send_raw_message(
    account: &Account,
    credential: Credential<'_>,
    raw: &[u8],
) -> Result<(), MailError> {
    use lettre::address::{Address, Envelope};
    use lettre::Transport;

    let parsed = mail_parser::MessageParser::default()
        .parse(raw)
        .ok_or_else(|| {
            MailError::Config("the queued message could not be read back".to_string())
        })?;
    let from = parsed
        .from()
        .and_then(|list| list.first())
        .and_then(|address| address.address())
        .ok_or_else(|| MailError::Config("the queued message has no sender".to_string()))?
        .parse::<Address>()
        .map_err(|err| MailError::Config(err.to_string()))?;

    let mut recipients: Vec<Address> = Vec::new();
    for list in [parsed.to(), parsed.cc(), parsed.bcc()]
        .into_iter()
        .flatten()
    {
        for address in list.iter() {
            if let Some(address) = address.address() {
                if let Ok(address) = address.parse::<Address>() {
                    recipients.push(address);
                }
            }
        }
    }
    let envelope =
        Envelope::new(Some(from), recipients).map_err(|err| MailError::Config(err.to_string()))?;
    smtp_transport(account, credential)?
        .send_raw(&envelope, raw)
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
    fn mbox_streams_split_into_messages() {
        let mbox = "From aria@example.com Tue Dec 28 15:04:00 2026\n\
From: Aria <aria@example.com>\n\
Subject: First\n\
\n\
Body one.\n\
From nadia@example.com Tue Dec 28 16:04:00 2026\n\
From: Nadia <nadia@example.com>\n\
Subject: Second\n\
\n\
>From the archive.\n";
        let messages = split_mbox(mbox.as_bytes());
        assert_eq!(messages.len(), 2);
        let first = parse_message(&messages[0], &[]).expect("first message");
        assert_eq!(first.subject, "First");
        let second = parse_message(&messages[1], &[]).expect("second message");
        assert_eq!(second.subject, "Second");
        assert!(second.body_text.contains("From the archive."));
        assert!(!second.body_text.contains(">From"));
    }

    #[test]
    fn a_single_eml_message_is_one_message() {
        let eml = b"From: Aria <aria@example.com>\r\nSubject: Solo\r\n\r\nOnly body.\r\n";
        let messages = split_mbox(eml);
        assert_eq!(messages.len(), 1);
        assert_eq!(
            parse_message(&messages[0], &[]).expect("parsed").subject,
            "Solo"
        );
        assert!(split_mbox(b"").is_empty());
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
