//! JMAP client (RFC 8620 session, RFC 8621 mail) for servers that speak it directly.
//!
//! Only the calls a desktop client needs are implemented: session discovery, mailboxes, the
//! newest messages in a mailbox, keyword and mailbox changes, and submission. There is no push
//! channel yet, so new mail is found by polling like an IMAP account without IDLE.

use serde::Serialize;
use serde_json::{json, Value};

use crate::{Credential, MailError};

const USER_AGENT: &str = "trpn.mail";
/// The mail capability every request needs.
const MAIL_CAPABILITY: &str = "urn:ietf:params:jmap:mail";
const SUBMISSION_CAPABILITY: &str = "urn:ietf:params:jmap:submission";
const CORE_CAPABILITY: &str = "urn:ietf:params:jmap:core";

/// One authenticated JMAP session: where to send calls, and which account to address.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Session {
    pub api_url: String,
    pub account_id: String,
    pub username: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mailbox {
    pub id: String,
    pub name: String,
    /// The server's own role name (`inbox`, `sent`, `drafts`, `archive`, `trash`, `junk`).
    pub role: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Email {
    pub id: String,
    pub subject: String,
    pub from_name: Option<String>,
    pub from_email: Option<String>,
    pub to: Vec<String>,
    pub cc: Vec<String>,
    /// Unix seconds.
    pub received_at: i64,
    pub preview: String,
    pub body_text: String,
    pub body_html: Option<String>,
    /// JMAP keywords such as `$seen` and `$flagged`.
    pub keywords: Vec<String>,
    pub mailbox_ids: Vec<String>,
    pub has_attachment: bool,
}

impl Email {
    pub fn is_read(&self) -> bool {
        self.keywords.iter().any(|keyword| keyword == "$seen")
    }

    pub fn is_starred(&self) -> bool {
        self.keywords.iter().any(|keyword| keyword == "$flagged")
    }
}

fn authorization(login: &str, credential: Credential<'_>) -> String {
    match credential {
        Credential::Password(password) => format!(
            "Basic {}",
            base64::Engine::encode(
                &base64::engine::general_purpose::STANDARD,
                format!("{login}:{password}")
            )
        ),
        Credential::OAuthToken(token) => format!("Bearer {token}"),
    }
}

fn status_error(action: &str, status: u16) -> MailError {
    let hint = match status {
        401 | 403 => "; check the password or app password",
        404 => "; check the server address",
        _ => "",
    };
    MailError::Config(format!("{action} failed with HTTP {status}{hint}"))
}

/// Read a JSON body out of a response, without ureq's optional json feature.
fn response_json(response: ureq::Response) -> Result<Value, MailError> {
    let text = response.into_string().map_err(|error| {
        MailError::Config(format!("the JMAP response could not be read: {error}"))
    })?;
    serde_json::from_str(&text).map_err(|error| {
        MailError::Config(format!("the JMAP server sent unreadable JSON: {error}"))
    })
}

fn get_json(url: &str, authorization: &str) -> Result<Value, MailError> {
    match ureq::get(url)
        .set("Authorization", authorization)
        .set("Accept", "application/json")
        .set("User-Agent", USER_AGENT)
        .call()
    {
        Ok(response) => response_json(response),
        Err(ureq::Error::Status(status, _)) => Err(status_error("the JMAP request", status)),
        Err(error) => Err(MailError::Config(format!(
            "the JMAP request failed: {error}"
        ))),
    }
}

fn post_json(url: &str, authorization: &str, body: &Value) -> Result<Value, MailError> {
    match ureq::post(url)
        .set("Authorization", authorization)
        .set("Accept", "application/json")
        .set("Content-Type", "application/json")
        .set("User-Agent", USER_AGENT)
        .send_string(&body.to_string())
    {
        Ok(response) => response_json(response),
        Err(ureq::Error::Status(status, _)) => Err(status_error("the JMAP request", status)),
        Err(error) => Err(MailError::Config(format!(
            "the JMAP request failed: {error}"
        ))),
    }
}

/// Send one method call and hand back its arguments.
fn call(
    session: &Session,
    authorization: &str,
    using: &[&str],
    method: &str,
    args: Value,
) -> Result<Value, MailError> {
    let body = json!({
        "using": using,
        "methodCalls": [[method, args, "c0"]],
    });
    let response = post_json(&session.api_url, authorization, &body)?;
    let replies = response
        .get("methodResponses")
        .and_then(Value::as_array)
        .ok_or_else(|| MailError::Config("the JMAP server sent no method responses".to_string()))?;
    let reply = replies
        .first()
        .ok_or_else(|| MailError::Config(format!("the JMAP server did not answer {method}")))?;
    let name = reply.get(0).and_then(Value::as_str).unwrap_or_default();
    if name == "error" {
        let detail = reply
            .get(1)
            .and_then(|value| value.get("description"))
            .and_then(Value::as_str)
            .unwrap_or("no description");
        return Err(MailError::Config(format!("JMAP {method} failed: {detail}")));
    }
    Ok(reply.get(1).cloned().unwrap_or(Value::Null))
}

fn string_list(value: Option<&Value>) -> Vec<String> {
    value
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// Pull the session document apart: the API endpoint, the mail account, and the login name.
pub fn parse_session(document: &Value, login: &str) -> Result<Session, MailError> {
    let api_url = document
        .get("apiUrl")
        .and_then(Value::as_str)
        .ok_or_else(|| MailError::Config("the JMAP session has no apiUrl".to_string()))?
        .to_string();
    let accounts = document
        .get("accounts")
        .and_then(Value::as_object)
        .ok_or_else(|| MailError::Config("the JMAP session has no accounts".to_string()))?;
    let primary = document
        .get("primaryAccounts")
        .and_then(|value| value.get(MAIL_CAPABILITY))
        .and_then(Value::as_str)
        .map(str::to_string);
    let account_id = primary
        .filter(|id| accounts.contains_key(id))
        .or_else(|| accounts.keys().next().cloned())
        .ok_or_else(|| MailError::Config("the JMAP session exposes no account".to_string()))?;
    let username = document
        .get("username")
        .and_then(Value::as_str)
        .unwrap_or(login)
        .to_string();
    Ok(Session {
        api_url,
        account_id,
        username,
    })
}

/// Discover a JMAP session from the account's server address.
///
/// The address may be the session URL itself or the server root, in which case `/.well-known/jmap`
/// is tried.
pub fn discover(base: &str, login: &str, credential: Credential<'_>) -> Result<Session, MailError> {
    let base = base.trim().trim_end_matches('/');
    if base.is_empty() {
        return Err(MailError::Config(
            "no JMAP address for this account".to_string(),
        ));
    }
    let authorization = authorization(login, credential);
    let looks_like_session = base.ends_with("jmap") || base.ends_with(".json");
    let mut candidates = Vec::new();
    if looks_like_session {
        candidates.push(base.to_string());
    }
    candidates.push(format!("{base}/.well-known/jmap"));
    if !looks_like_session {
        candidates.push(base.to_string());
    }
    let mut last_error = None;
    for candidate in candidates {
        match get_json(&candidate, &authorization) {
            Ok(document) => return parse_session(&document, login),
            Err(error) => last_error = Some(error),
        }
    }
    Err(last_error
        .unwrap_or_else(|| MailError::Config("no JMAP session could be discovered".to_string())))
}

fn parse_mailbox(value: &Value) -> Option<Mailbox> {
    Some(Mailbox {
        id: value.get("id")?.as_str()?.to_string(),
        name: value
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("Mailbox")
            .to_string(),
        role: value
            .get("role")
            .and_then(Value::as_str)
            .map(str::to_string),
    })
}

pub fn parse_mailboxes(response: &Value) -> Vec<Mailbox> {
    response
        .get("list")
        .and_then(Value::as_array)
        .map(|items| items.iter().filter_map(parse_mailbox).collect())
        .unwrap_or_default()
}

/// Every mailbox in the account.
pub fn mailboxes(session: &Session, credential: Credential<'_>) -> Result<Vec<Mailbox>, MailError> {
    let authorization = authorization(&session.username, credential);
    let response = call(
        session,
        &authorization,
        &[MAIL_CAPABILITY],
        "Mailbox/get",
        json!({ "accountId": session.account_id, "ids": Value::Null }),
    )?;
    Ok(parse_mailboxes(&response))
}

fn parse_address_list(value: Option<&Value>) -> Vec<String> {
    value
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    item.get("email")
                        .and_then(Value::as_str)
                        .map(str::to_string)
                })
                .collect()
        })
        .unwrap_or_default()
}

fn parse_first_address(value: Option<&Value>) -> (Option<String>, Option<String>) {
    let first = value
        .and_then(Value::as_array)
        .and_then(|items| items.first())
        .cloned()
        .unwrap_or(Value::Null);
    let name = first
        .get("name")
        .and_then(Value::as_str)
        .map(str::to_string)
        .filter(|name| !name.trim().is_empty());
    let email = first
        .get("email")
        .and_then(Value::as_str)
        .map(str::to_string);
    (name, email)
}

/// A JMAP `receivedAt` timestamp as Unix seconds.
pub fn parse_received_at(value: Option<&Value>) -> i64 {
    let Some(raw) = value.and_then(Value::as_str) else {
        return 0;
    };
    chrono::DateTime::parse_from_rfc3339(raw)
        .map(|moment| moment.timestamp())
        .or_else(|_| {
            chrono::NaiveDateTime::parse_from_str(raw, "%Y-%m-%dT%H:%M:%SZ")
                .map(|naive| naive.and_utc().timestamp())
        })
        .unwrap_or(0)
}

/// Body text and HTML out of an `Email/get` response's `bodyValues`, following the part ids the
/// message names in `textBody` and `htmlBody`.
fn body_parts(value: &Value) -> (String, Option<String>) {
    let values = value.get("bodyValues").and_then(Value::as_object);
    let read = |key: &str| -> Option<String> {
        let part_ids = value
            .get(key)
            .and_then(Value::as_array)?
            .iter()
            .filter_map(|part| part.get("partId").and_then(Value::as_str))
            .collect::<Vec<_>>();
        let values = values?;
        let mut out = String::new();
        for part_id in part_ids {
            if let Some(text) = values
                .get(part_id)
                .and_then(|entry| entry.get("value"))
                .and_then(Value::as_str)
            {
                if !out.is_empty() {
                    out.push('\n');
                }
                out.push_str(text);
            }
        }
        Some(out)
    };
    let text = read("textBody").unwrap_or_default();
    let html = read("htmlBody").filter(|html| !html.trim().is_empty());
    (text, html)
}

pub fn parse_emails(response: &Value) -> Vec<Email> {
    response
        .get("list")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    let id = item.get("id")?.as_str()?.to_string();
                    let (from_name, from_email) = parse_first_address(item.get("from"));
                    let (body_text, body_html) = body_parts(item);
                    let preview = item
                        .get("preview")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string();
                    let body_text = if body_text.trim().is_empty() {
                        preview.clone()
                    } else {
                        body_text
                    };
                    Some(Email {
                        id,
                        subject: item
                            .get("subject")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                        from_name,
                        from_email,
                        to: parse_address_list(item.get("to")),
                        cc: parse_address_list(item.get("cc")),
                        received_at: parse_received_at(item.get("receivedAt")),
                        preview,
                        body_text,
                        body_html,
                        keywords: item
                            .get("keywords")
                            .and_then(Value::as_object)
                            .map(|keywords| keywords.keys().cloned().collect())
                            .unwrap_or_default(),
                        mailbox_ids: item
                            .get("mailboxIds")
                            .and_then(Value::as_object)
                            .map(|ids| ids.keys().cloned().collect())
                            .unwrap_or_default(),
                        has_attachment: item
                            .get("hasAttachment")
                            .and_then(Value::as_bool)
                            .unwrap_or(false),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The newest messages in one mailbox, bodies included.
pub fn emails(
    session: &Session,
    credential: Credential<'_>,
    mailbox_id: &str,
    limit: usize,
) -> Result<Vec<Email>, MailError> {
    newest(session, credential, mailbox_id, limit, None)
}

/// Messages received before a moment in time, newest first: the walk towards older mail.
pub fn emails_before(
    session: &Session,
    credential: Credential<'_>,
    mailbox_id: &str,
    limit: usize,
    before: i64,
) -> Result<Vec<Email>, MailError> {
    newest(session, credential, mailbox_id, limit, Some(before))
}

fn newest(
    session: &Session,
    credential: Credential<'_>,
    mailbox_id: &str,
    limit: usize,
    before: Option<i64>,
) -> Result<Vec<Email>, MailError> {
    let authorization = authorization(&session.username, credential);
    // JMAP dates are UTCDate strings, so the cutoff is formatted the same way.
    let mut filter = json!({ "inMailbox": mailbox_id });
    if let Some(before) = before {
        let stamp = chrono::DateTime::from_timestamp(before, 0)
            .unwrap_or_default()
            .format("%Y-%m-%dT%H:%M:%SZ")
            .to_string();
        filter["before"] = Value::String(stamp);
    }
    let query = call(
        session,
        &authorization,
        &[MAIL_CAPABILITY],
        "Email/query",
        json!({
            "accountId": session.account_id,
            "filter": filter,
            "sort": [{ "property": "receivedAt", "isAscending": false }],
            "limit": limit,
            "collapseThreads": false,
        }),
    )?;
    let ids = string_list(query.get("ids"));
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let fetched = call(
        session,
        &authorization,
        &[MAIL_CAPABILITY],
        "Email/get",
        json!({
            "accountId": session.account_id,
            "ids": ids,
            "properties": [
                "id", "subject", "from", "to", "cc", "receivedAt", "preview", "keywords",
                "mailboxIds", "hasAttachment", "textBody", "htmlBody"
            ],
            "bodyProperties": ["partId", "type"],
            "fetchTextBodyValues": true,
            "fetchHTMLBodyValues": true,
        }),
    )?;
    Ok(parse_emails(&fetched))
}

/// Turn keywords on or off for one message (`$seen`, `$flagged`).
pub fn set_keywords(
    session: &Session,
    credential: Credential<'_>,
    email_id: &str,
    keywords: &[(&str, bool)],
) -> Result<(), MailError> {
    let authorization = authorization(&session.username, credential);
    let patch: serde_json::Map<String, Value> = keywords
        .iter()
        .map(|(name, on)| (format!("keywords/{name}"), Value::Bool(*on)))
        .collect();
    let mut update = serde_json::Map::new();
    update.insert(email_id.to_string(), Value::Object(patch));
    call(
        session,
        &authorization,
        &[MAIL_CAPABILITY],
        "Email/set",
        json!({
            "accountId": session.account_id,
            "update": Value::Object(update),
        }),
    )?;
    Ok(())
}

/// Move a message to another mailbox.
pub fn move_email(
    session: &Session,
    credential: Credential<'_>,
    email_id: &str,
    mailbox_id: &str,
) -> Result<(), MailError> {
    let authorization = authorization(&session.username, credential);
    let mut mailboxes = serde_json::Map::new();
    mailboxes.insert(mailbox_id.to_string(), Value::Bool(true));
    let mut update = serde_json::Map::new();
    update.insert(
        email_id.to_string(),
        json!({ "mailboxIds": Value::Object(mailboxes) }),
    );
    call(
        session,
        &authorization,
        &[MAIL_CAPABILITY],
        "Email/set",
        json!({
            "accountId": session.account_id,
            "update": Value::Object(update),
        }),
    )?;
    Ok(())
}

/// Create a mailbox, returning its id.
pub fn create_mailbox(
    session: &Session,
    credential: Credential<'_>,
    name: &str,
) -> Result<String, MailError> {
    let authorization = authorization(&session.username, credential);
    let created = call(
        session,
        &authorization,
        &[MAIL_CAPABILITY],
        "Mailbox/set",
        json!({
            "accountId": session.account_id,
            "create": { "mailbox": { "name": name } },
        }),
    )?;
    created
        .get("created")
        .and_then(|value| value.get("mailbox"))
        .and_then(|value| value.get("id"))
        .and_then(Value::as_str)
        .map(str::to_string)
        .ok_or_else(|| MailError::Config("the JMAP server did not create the mailbox".to_string()))
}

/// Rename a mailbox.
pub fn rename_mailbox(
    session: &Session,
    credential: Credential<'_>,
    id: &str,
    name: &str,
) -> Result<(), MailError> {
    let authorization = authorization(&session.username, credential);
    let mut update = serde_json::Map::new();
    update.insert(id.to_string(), json!({ "name": name }));
    call(
        session,
        &authorization,
        &[MAIL_CAPABILITY],
        "Mailbox/set",
        json!({
            "accountId": session.account_id,
            "update": Value::Object(update),
        }),
    )?;
    Ok(())
}

/// Destroy a mailbox.
pub fn destroy_mailbox(
    session: &Session,
    credential: Credential<'_>,
    id: &str,
) -> Result<(), MailError> {
    let authorization = authorization(&session.username, credential);
    call(
        session,
        &authorization,
        &[MAIL_CAPABILITY],
        "Mailbox/set",
        json!({
            "accountId": session.account_id,
            "destroy": [id],
        }),
    )?;
    Ok(())
}

/// Destroy a message.
pub fn destroy_email(
    session: &Session,
    credential: Credential<'_>,
    email_id: &str,
) -> Result<(), MailError> {
    let authorization = authorization(&session.username, credential);
    call(
        session,
        &authorization,
        &[MAIL_CAPABILITY],
        "Email/set",
        json!({
            "accountId": session.account_id,
            "destroy": [email_id],
        }),
    )?;
    Ok(())
}

/// One recipient, as an `EmailSubmission` envelope needs it.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct EnvelopeAddress {
    pub email: String,
}

/// What one outgoing message carries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outgoing<'a> {
    pub from_name: &'a str,
    pub to: &'a [String],
    pub cc: &'a [String],
    pub subject: &'a str,
    pub body: &'a str,
}

fn identities(session: &Session, authorization: &str) -> Result<(String, String), MailError> {
    let response = call(
        session,
        authorization,
        &[SUBMISSION_CAPABILITY],
        "Identity/get",
        json!({ "accountId": session.account_id }),
    )?;
    let identity = response
        .get("list")
        .and_then(Value::as_array)
        .and_then(|items| items.first())
        .ok_or_else(|| MailError::Config("the JMAP account has no sending identity".to_string()))?;
    let id = identity
        .get("id")
        .and_then(Value::as_str)
        .ok_or_else(|| MailError::Config("the JMAP identity has no id".to_string()))?
        .to_string();
    let address = identity
        .get("email")
        .and_then(Value::as_str)
        .unwrap_or(&session.username)
        .to_string();
    Ok((id, address))
}

/// Send a message: a draft in Drafts, submitted, then moved to Sent.
///
/// Returns the id of the stored copy, so a caller can move it later if the account has no Sent
/// mailbox.
pub fn send(
    session: &Session,
    credential: Credential<'_>,
    outgoing: &Outgoing<'_>,
) -> Result<String, MailError> {
    let authorization = authorization(&session.username, credential);
    let boxes = mailboxes(session, credential)?;
    let drafts = boxes
        .iter()
        .find(|mailbox| mailbox.role.as_deref() == Some("drafts"))
        .or_else(|| {
            boxes
                .iter()
                .find(|mailbox| mailbox.name.eq_ignore_ascii_case("drafts"))
        });
    let sent = boxes
        .iter()
        .find(|mailbox| mailbox.role.as_deref() == Some("sent"))
        .or_else(|| {
            boxes
                .iter()
                .find(|mailbox| mailbox.name.eq_ignore_ascii_case("sent"))
        });
    let draft_mailbox = drafts
        .ok_or_else(|| MailError::Config("the account has no Drafts mailbox".to_string()))?
        .id
        .clone();

    let mut recipients: Vec<EnvelopeAddress> = Vec::new();
    for address in outgoing.to.iter().chain(outgoing.cc.iter()) {
        recipients.push(EnvelopeAddress {
            email: address.clone(),
        });
    }
    if recipients.is_empty() {
        return Err(MailError::Config("add at least one recipient".to_string()));
    }
    let (identity_id, identity_address) = identities(session, &authorization)?;

    let created = call(
        session,
        &authorization,
        &[MAIL_CAPABILITY],
        "Email/set",
        json!({
            "accountId": session.account_id,
            "create": {
                "draft": {
                    "mailboxIds": { draft_mailbox.clone(): true },
                    "keywords": { "$draft": true, "$seen": true },
                    "from": [{ "name": outgoing.from_name, "email": identity_address }],
                    "to": outgoing.to.iter().map(|email| json!({ "email": email })).collect::<Vec<_>>(),
                    "cc": outgoing.cc.iter().map(|email| json!({ "email": email })).collect::<Vec<_>>(),
                    "subject": outgoing.subject,
                    "bodyValues": { "body": { "value": outgoing.body } },
                    "textBody": [{ "partId": "body", "type": "text/plain" }],
                },
            },
        }),
    )?;
    let email_id = created
        .get("created")
        .and_then(|value| value.get("draft"))
        .and_then(|value| value.get("id"))
        .and_then(Value::as_str)
        .ok_or_else(|| MailError::Config("the JMAP server did not create the draft".to_string()))?
        .to_string();

    call(
        session,
        &authorization,
        &[SUBMISSION_CAPABILITY, MAIL_CAPABILITY, CORE_CAPABILITY],
        "EmailSubmission/set",
        json!({
            "accountId": session.account_id,
            "create": {
                "submission": {
                    "identityId": identity_id,
                    "emailId": email_id,
                    "envelope": {
                        "mailFrom": { "email": identity_address },
                        "rcptTo": recipients,
                    },
                },
            },
        }),
    )?;

    if let Some(sent) = sent {
        move_email(session, credential, &email_id, &sent.id)?;
    }
    Ok(email_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SESSION: &str = r#"{
        "username": "me@example.com",
        "apiUrl": "https://mail.example.com/jmap/api",
        "primaryAccounts": { "urn:ietf:params:jmap:mail": "u1" },
        "accounts": { "u1": { "name": "me@example.com" } }
    }"#;

    const MAILBOXES: &str = r#"{
        "accountId": "u1",
        "list": [
            { "id": "mb-inbox", "name": "Inbox", "role": "inbox" },
            { "id": "mb-sent", "name": "Sent", "role": "sent" },
            { "id": "mb-misc", "name": "Receipts" }
        ]
    }"#;

    const EMAILS: &str = r#"{
        "accountId": "u1",
        "list": [
            {
                "id": "e1",
                "subject": "Quarterly planning",
                "from": [{ "name": "Ada", "email": "ada@example.com" }],
                "to": [{ "email": "me@example.com" }],
                "receivedAt": "2026-12-28T09:30:00Z",
                "preview": "Line one",
                "keywords": { "$seen": true },
                "mailboxIds": { "mb-inbox": true },
                "hasAttachment": true,
                "textBody": [{ "partId": "t1" }],
                "htmlBody": [{ "partId": "h1" }],
                "bodyValues": {
                    "t1": { "value": "Line one\nLine two" },
                    "h1": { "value": "<p>Line one</p>" }
                }
            }
        ]
    }"#;

    #[test]
    fn session_uses_the_primary_mail_account() {
        let document: Value = serde_json::from_str(SESSION).unwrap();
        let session = parse_session(&document, "login@example.com").unwrap();
        assert_eq!(session.api_url, "https://mail.example.com/jmap/api");
        assert_eq!(session.account_id, "u1");
        assert_eq!(session.username, "me@example.com");
    }

    #[test]
    fn session_without_a_primary_account_falls_back_to_the_first() {
        let document: Value =
            serde_json::from_str(r#"{"apiUrl":"https://x/jmap","accounts":{"a1":{},"a2":{}}}"#)
                .unwrap();
        assert_eq!(parse_session(&document, "me").unwrap().account_id, "a1");
    }

    #[test]
    fn session_without_an_api_url_is_an_error() {
        let document: Value = serde_json::from_str(r#"{"accounts":{"a1":{}}}"#).unwrap();
        assert!(parse_session(&document, "me").is_err());
    }

    #[test]
    fn mailboxes_keep_their_roles() {
        let response: Value = serde_json::from_str(MAILBOXES).unwrap();
        let boxes = parse_mailboxes(&response);
        assert_eq!(boxes.len(), 3);
        assert_eq!(boxes[0].role.as_deref(), Some("inbox"));
        assert_eq!(boxes[2].role, None);
    }

    #[test]
    fn emails_carry_bodies_keywords_and_dates() {
        let response: Value = serde_json::from_str(EMAILS).unwrap();
        let emails = parse_emails(&response);
        assert_eq!(emails.len(), 1);
        let email = &emails[0];
        assert_eq!(email.subject, "Quarterly planning");
        assert_eq!(email.from_name.as_deref(), Some("Ada"));
        assert_eq!(email.from_email.as_deref(), Some("ada@example.com"));
        assert_eq!(email.body_text, "Line one\nLine two");
        assert_eq!(email.body_html.as_deref(), Some("<p>Line one</p>"));
        assert!(email.is_read());
        assert!(!email.is_starred());
        assert!(email.has_attachment);
        assert_eq!(email.mailbox_ids, vec!["mb-inbox".to_string()]);
        // 2026-12-28T09:30:00Z
        assert_eq!(email.received_at, 1_798_450_200);
    }

    #[test]
    fn emails_without_a_body_fall_back_to_the_preview() {
        let response: Value = serde_json::from_str(
            r#"{"list":[{"id":"e2","preview":"Hello","receivedAt":"2026-12-28T09:30:00Z"}]}"#,
        )
        .unwrap();
        let emails = parse_emails(&response);
        assert_eq!(emails[0].body_text, "Hello");
        assert_eq!(emails[0].body_html, None);
    }

    #[test]
    fn received_at_survives_a_missing_timestamp() {
        assert_eq!(parse_received_at(None), 0);
        assert_eq!(parse_received_at(Some(&json!("not a date"))), 0);
    }
}
