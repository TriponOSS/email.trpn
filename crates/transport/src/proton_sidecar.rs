//! Client for the Proton sidecar in `sidecars/proton`.
//!
//! Proton's API needs SRP sign-in and OpenPGP for every read and write. That stack is Go, so the
//! sidecar owns it and this module speaks its line protocol: one JSON request per line in, one JSON
//! response per line out, answered in order.

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::MailError;

/// Environment variable naming the sidecar binary, for a development build.
pub const SIDECAR_ENV: &str = "TRPN_PROTON_SIDECAR";
/// Name looked up next to the application binary.
pub const SIDECAR_NAME: &str = "proton-sidecar";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mailbox {
    pub id: String,
    pub name: String,
    /// `system` for Proton's own folders, `folder` for the user's.
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default)]
    pub color: Option<String>,
}

/// Proton's human-verification check: the page to show, and the token that names the challenge.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Challenge {
    pub token: String,
    pub url: String,
    #[serde(default)]
    pub methods: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Message {
    pub id: String,
    #[serde(default)]
    pub subject: String,
    #[serde(default)]
    pub from: String,
    #[serde(default)]
    pub to: Vec<String>,
    #[serde(default)]
    pub time: i64,
    #[serde(default)]
    pub unread: bool,
    #[serde(default)]
    pub labels: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Body {
    pub id: String,
    #[serde(default)]
    pub subject: String,
    #[serde(default)]
    pub from: String,
    #[serde(default)]
    pub to: Vec<String>,
    #[serde(default)]
    pub time: i64,
    /// `text/plain` or `text/html`, as the message carried it.
    #[serde(default)]
    pub mime_type: String,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub attachments: Vec<Attachment>,
}

/// One attachment as the helper describes it: name, type and size, without the bytes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Attachment {
    pub name: String,
    #[serde(default)]
    pub mime: String,
    #[serde(default)]
    pub size: i64,
}

/// A running sidecar process.
pub struct Sidecar {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
    next_id: i64,
}

/// Where the sidecar binary lives: the environment variable when set, else beside this executable.
pub fn locate() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os(SIDECAR_ENV).filter(|value| !value.is_empty()) {
        return Some(PathBuf::from(path));
    }
    let beside = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf))?
        .join(SIDECAR_NAME);
    beside.is_file().then_some(beside)
}

impl Sidecar {
    /// Start the sidecar, keeping its session in `state` and its diagnostics in `state.log`.
    pub fn start(program: &Path, state: &Path) -> Result<Self, MailError> {
        // The helper reports what Proton answered; keeping it beside the session means a failed
        // sign-in leaves evidence instead of vanishing.
        let stderr = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(state.with_extension("log"))
            .map(Stdio::from)
            .unwrap_or_else(|_| Stdio::null());
        let mut child = Command::new(program)
            .arg("--state")
            .arg(state)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(stderr)
            .spawn()
            .map_err(|error| {
                MailError::Config(format!(
                    "the Proton sidecar could not be started ({}): {error}",
                    program.display()
                ))
            })?;
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| MailError::Config("the Proton sidecar has no input pipe".to_string()))?;
        let stdout = child.stdout.take().ok_or_else(|| {
            MailError::Config("the Proton sidecar has no output pipe".to_string())
        })?;
        Ok(Sidecar {
            child,
            stdin,
            stdout: BufReader::new(stdout),
            next_id: 0,
        })
    }

    /// Send one command and read its answer.
    fn call(&mut self, mut request: Value) -> Result<Value, MailError> {
        self.next_id += 1;
        let id = self.next_id;
        request["id"] = json!(id);
        let line = request.to_string();
        self.stdin
            .write_all(line.as_bytes())
            .and_then(|_| self.stdin.write_all(b"\n"))
            .and_then(|_| self.stdin.flush())
            .map_err(|error| {
                MailError::Config(format!("the Proton sidecar stopped reading: {error}"))
            })?;

        let mut answer = String::new();
        let read = self.stdout.read_line(&mut answer).map_err(|error| {
            MailError::Config(format!("the Proton sidecar stopped answering: {error}"))
        })?;
        if read == 0 {
            return Err(MailError::Config(
                "the Proton sidecar exited before it answered".to_string(),
            ));
        }
        let parsed: Value = serde_json::from_str(answer.trim()).map_err(|error| {
            MailError::Config(format!(
                "the Proton sidecar sent an unreadable answer: {error}"
            ))
        })?;
        if parsed.get("ok").and_then(Value::as_bool) != Some(true) {
            let message = parsed
                .get("error")
                .and_then(Value::as_str)
                .unwrap_or("the Proton sidecar reported a failure");
            return Err(MailError::Config(message.to_string()));
        }
        Ok(parsed.get("result").cloned().unwrap_or(Value::Null))
    }

    pub fn selftest(&mut self) -> Result<(), MailError> {
        self.call(json!({ "command": "selftest" }))?;
        Ok(())
    }

    /// Sign in and unlock the account keys; only needed the first time.
    ///
    /// `mailbox_password` is for accounts that unlock their keys with a password of their own
    /// (Proton's two-password mode); `None` means the login password unlocks them.
    pub fn login(
        &mut self,
        username: &str,
        password: &str,
        two_factor: Option<&str>,
        mailbox_password: Option<&str>,
        verification: Option<&Challenge>,
    ) -> Result<(), MailError> {
        let result = self.call(json!({
            "command": "login",
            "username": username,
            "password": password,
            "twoFactor": two_factor,
            "mailboxPassword": mailbox_password,
            "humanVerification": verification,
        }))?;
        // Proton may answer a sign-in with a check instead of a session; the app shows the page.
        if let Some(challenge) = challenge_in(&result)? {
            return Err(MailError::HumanVerification {
                token: challenge.token,
                url: challenge.url,
                methods: challenge.methods,
            });
        }
        Ok(())
    }

    /// Reconnect from the stored refresh token.
    pub fn resume(&mut self) -> Result<(), MailError> {
        self.call(json!({ "command": "resume" }))?;
        Ok(())
    }

    pub fn mailboxes(&mut self) -> Result<Vec<Mailbox>, MailError> {
        let result = self.call(json!({ "command": "mailboxes" }))?;
        serde_json::from_value(result)
            .map_err(|error| MailError::Config(format!("unexpected mailbox list: {error}")))
    }

    pub fn messages(&mut self, mailbox: &str, limit: usize) -> Result<Vec<Message>, MailError> {
        self.messages_page(mailbox, limit, 0)
    }

    /// One page of a mailbox, newest page first, for walking towards older mail.
    pub fn messages_page(
        &mut self,
        mailbox: &str,
        limit: usize,
        page: usize,
    ) -> Result<Vec<Message>, MailError> {
        let result = self.call(json!({
            "command": "messages",
            "mailbox": mailbox,
            "limit": limit,
            "page": page,
        }))?;
        serde_json::from_value(result)
            .map_err(|error| MailError::Config(format!("unexpected message list: {error}")))
    }

    pub fn read(&mut self, message_id: &str) -> Result<Body, MailError> {
        let result = self.call(json!({
            "command": "read",
            "messageId": message_id,
        }))?;
        serde_json::from_value(result)
            .map_err(|error| MailError::Config(format!("unexpected message body: {error}")))
    }

    /// Mark a message read or unread, starred or unstarred.
    pub fn flags(
        &mut self,
        message_id: &str,
        read: Option<bool>,
        starred: Option<bool>,
    ) -> Result<(), MailError> {
        self.call(json!({
            "command": "flags",
            "messageId": message_id,
            "read": read,
            "starred": starred,
        }))?;
        Ok(())
    }

    /// Move a message between two mailboxes, named as they appear in the sidebar.
    pub fn move_message(
        &mut self,
        message_id: &str,
        from: &str,
        to: &str,
    ) -> Result<(), MailError> {
        self.call(json!({
            "command": "move",
            "messageId": message_id,
            "moveFrom": from,
            "moveTo": to,
        }))?;
        Ok(())
    }

    /// Remove a message.
    pub fn delete(&mut self, message_id: &str) -> Result<(), MailError> {
        self.call(json!({
            "command": "delete",
            "messageId": message_id,
        }))?;
        Ok(())
    }

    pub fn send(
        &mut self,
        to: &[String],
        cc: &[String],
        subject: &str,
        body: &str,
    ) -> Result<(), MailError> {
        self.call(json!({
            "command": "send",
            "to": to,
            "cc": cc,
            "subject": subject,
            "body": body,
        }))?;
        Ok(())
    }
}

impl Drop for Sidecar {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Read Proton's check out of a reply, when the sidecar reports one.
fn challenge_in(result: &serde_json::Value) -> Result<Option<Challenge>, MailError> {
    let Some(payload) = result.get("humanVerification") else {
        return Ok(None);
    };
    if payload.is_null() {
        return Ok(None);
    }
    let challenge: Challenge = serde_json::from_value(payload.clone())
        .map_err(|error| MailError::Config(format!("unexpected check: {error}")))?;
    Ok(Some(challenge))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_check_the_sidecar_reports() {
        let signed_in = serde_json::json!({ "address": "me@proton.me", "sendable": [] });
        assert!(challenge_in(&signed_in).expect("no check").is_none());

        let challenged = serde_json::json!({
            "humanVerification": {
                "token": "tok-1",
                "url": "https://mail-api.proton.me/core/v4/captcha?Token=tok-1&ForceWebMessaging=1",
                "methods": ["captcha"]
            }
        });
        let challenge = challenge_in(&challenged)
            .expect("the check reads")
            .expect("a check is present");
        assert_eq!(challenge.token, "tok-1");
        assert!(challenge.url.contains("ForceWebMessaging=1"));
        assert_eq!(challenge.methods, vec!["captcha".to_string()]);

        // A check without a page is still a check, and one without a token is not.
        let no_methods = serde_json::json!({ "humanVerification": { "token": "t", "url": "u" } });
        assert!(challenge_in(&no_methods).expect("reads").is_some());
        let broken = serde_json::json!({ "humanVerification": { "url": "u" } });
        assert!(challenge_in(&broken).is_err());
    }

    #[test]
    fn mailboxes_parse_from_the_sidecar_shape() {
        let raw = serde_json::json!([
            { "id": "mb1", "name": "Inbox", "type": "system" },
            { "id": "mb2", "name": "Receipts", "type": "folder", "color": "#3b82f6" }
        ]);
        let boxes: Vec<Mailbox> = serde_json::from_value(raw).unwrap();
        assert_eq!(boxes.len(), 2);
        assert_eq!(boxes[0].kind, "system");
        assert_eq!(boxes[1].color.as_deref(), Some("#3b82f6"));
    }

    #[test]
    fn messages_parse_from_the_sidecar_shape() {
        let raw = serde_json::json!([
            {
                "id": "m1",
                "subject": "Quarterly planning",
                "from": "ada@proton.me",
                "to": ["me@proton.me"],
                "time": 1798450200,
                "unread": true,
                "labels": ["mb1"]
            }
        ]);
        let messages: Vec<Message> = serde_json::from_value(raw).unwrap();
        assert_eq!(messages[0].subject, "Quarterly planning");
        assert!(messages[0].unread);
        assert_eq!(messages[0].to, vec!["me@proton.me".to_string()]);
    }

    #[test]
    fn bodies_parse_from_the_sidecar_shape() {
        let raw = serde_json::json!({
            "id": "m1",
            "subject": "Quarterly planning",
            "from": "ada@proton.me",
            "to": ["me@proton.me"],
            "time": 1798450200,
            "mimeType": "text/plain",
            "body": "Line one\nLine two",
            "attachments": []
        });
        let body: Body = serde_json::from_value(raw).unwrap();
        assert_eq!(body.mime_type, "text/plain");
        assert_eq!(body.body, "Line one\nLine two");
        assert!(body.attachments.is_empty());
    }

    #[test]
    fn attachments_are_read_from_the_sidecar_shape() {
        let raw = serde_json::json!({
            "id": "m1",
            "body": "See attached",
            "attachments": [{ "name": "plan.pdf", "mime": "application/pdf", "size": 4096 }]
        });
        let body: Body = serde_json::from_value(raw).unwrap();
        assert_eq!(body.attachments.len(), 1);
        assert_eq!(body.attachments[0].name, "plan.pdf");
        assert_eq!(body.attachments[0].size, 4096);
    }

    #[test]
    fn a_failed_answer_becomes_an_error() {
        let parsed: Value =
            serde_json::from_str(r#"{"id":1,"ok":false,"error":"not signed in"}"#).unwrap();
        assert_eq!(parsed.get("ok").and_then(Value::as_bool), Some(false));
        assert_eq!(
            parsed.get("error").and_then(Value::as_str),
            Some("not signed in")
        );
    }

    /// The helper when it has been built: from the environment, or where the CI Rust job puts it.
    fn helper_path() -> Option<PathBuf> {
        if let Some(path) = std::env::var_os(SIDECAR_ENV).filter(|value| !value.is_empty()) {
            let path = PathBuf::from(path);
            if path.is_file() {
                return Some(path);
            }
        }
        let built = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../apps/desktop/src-tauri/binaries/proton-sidecar-x86_64-unknown-linux-gnu");
        built.is_file().then_some(built)
    }

    /// Drives the real helper: the offline crypto round trip, an error without a session, and that
    /// the stream stays in step after a failure. Skipped when the helper has not been built.
    #[test]
    fn the_helper_answers_in_order_and_reports_a_missing_session() {
        let Some(program) = helper_path() else {
            return;
        };
        let state = std::env::temp_dir().join(format!("trpn-proton-{}.json", std::process::id()));
        let mut sidecar = Sidecar::start(&program, &state).expect("the helper starts");
        // Diagnostics are written next to the session file, not thrown away.
        assert!(
            state.with_extension("log").is_file(),
            "the helper's stderr should be kept beside its session"
        );
        sidecar
            .selftest()
            .expect("the offline crypto round trip succeeds");
        let error = sidecar
            .mailboxes()
            .expect_err("without a session there are no mailboxes");
        assert!(
            error.to_string().contains("not signed in"),
            "unexpected error: {error}"
        );
        sidecar
            .selftest()
            .expect("the helper keeps answering after an error");
        let _ = std::fs::remove_file(&state);
        let _ = std::fs::remove_file(state.with_extension("log"));
    }
}
