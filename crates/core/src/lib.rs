use serde::{Deserialize, Serialize};

pub mod providers;
pub use providers::{provider_by_id, provider_presets, ProviderAuth, ProviderPreset};

/// How an account connects to its mail provider.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum AccountKind {
    Imap,
    ProtonBridge,
    ProtonApi,
}

impl AccountKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            AccountKind::Imap => "imap",
            AccountKind::ProtonBridge => "protonBridge",
            AccountKind::ProtonApi => "protonApi",
        }
    }

    pub fn from_db(value: &str) -> Self {
        match value {
            "protonBridge" => AccountKind::ProtonBridge,
            "protonApi" => AccountKind::ProtonApi,
            _ => AccountKind::Imap,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Account {
    pub id: i64,
    pub email: String,
    pub display_name: String,
    pub kind: AccountKind,
    /// Id from the built-in provider catalog (e.g. "google", "proton", "custom").
    pub provider: String,
    pub color: Option<String>,
    pub imap_host: Option<String>,
    pub imap_port: Option<i64>,
    pub smtp_host: Option<String>,
    pub smtp_port: Option<i64>,
    /// Login name when it differs from the address (e.g. Proton Bridge short address).
    pub username: Option<String>,
    /// True when a password or token is stored in the OS keyring for this account.
    pub has_password: bool,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum FolderRole {
    Inbox,
    Sent,
    Drafts,
    Archive,
    Trash,
    Spam,
    Custom,
}

impl FolderRole {
    pub fn as_str(&self) -> &'static str {
        match self {
            FolderRole::Inbox => "inbox",
            FolderRole::Sent => "sent",
            FolderRole::Drafts => "drafts",
            FolderRole::Archive => "archive",
            FolderRole::Trash => "trash",
            FolderRole::Spam => "spam",
            FolderRole::Custom => "custom",
        }
    }

    pub fn from_db(value: &str) -> Self {
        match value {
            "inbox" => FolderRole::Inbox,
            "sent" => FolderRole::Sent,
            "drafts" => FolderRole::Drafts,
            "archive" => FolderRole::Archive,
            "trash" => FolderRole::Trash,
            "spam" => FolderRole::Spam,
            _ => FolderRole::Custom,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Folder {
    pub id: i64,
    pub account_id: i64,
    pub name: String,
    pub role: FolderRole,
    pub unread: i64,
    pub total: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MessageSummary {
    pub id: i64,
    pub account_id: i64,
    pub folder_id: i64,
    pub thread_id: Option<i64>,
    pub from_name: Option<String>,
    pub from_email: Option<String>,
    pub subject: String,
    pub snippet: String,
    /// Unix seconds.
    pub date: i64,
    pub is_read: bool,
    pub is_starred: bool,
    pub has_attachments: bool,
    /// Owning account address, so a combined stream can show where mail came from.
    pub account_email: String,
    /// Folder the message sits in (useful in the combined stream).
    pub folder_name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AttachmentMeta {
    pub id: i64,
    pub filename: String,
    pub mime: String,
    pub size: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MessageBody {
    pub id: i64,
    pub account_id: i64,
    pub folder_id: i64,
    pub subject: String,
    pub from_name: Option<String>,
    pub from_email: Option<String>,
    pub to: Vec<String>,
    pub cc: Vec<String>,
    /// Unix seconds.
    pub date: i64,
    pub is_read: bool,
    pub is_starred: bool,
    pub body_text: Option<String>,
    pub body_html: Option<String>,
    pub attachments: Vec<AttachmentMeta>,
}

/// Payload for creating or updating a draft in the account's Drafts folder.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DraftInput {
    /// Existing message id when editing, `None` for a new draft.
    pub id: Option<i64>,
    pub account_id: i64,
    pub to: Vec<String>,
    pub cc: Vec<String>,
    pub subject: String,
    pub body: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Note {
    pub id: i64,
    pub title: String,
    pub body_md: String,
    pub pinned: bool,
    /// Unix seconds.
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct NoteInput {
    pub id: Option<i64>,
    pub title: String,
    pub body_md: String,
    pub pinned: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CalendarInfo {
    pub id: i64,
    pub name: String,
    pub color: String,
    pub source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CalendarEvent {
    pub id: i64,
    pub calendar_id: i64,
    pub summary: String,
    /// Unix seconds.
    pub starts_at: i64,
    /// Unix seconds.
    pub ends_at: i64,
    pub all_day: bool,
    pub location: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    pub name: String,
    pub version: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enums_roundtrip_through_db_strings() {
        assert_eq!(
            AccountKind::from_db(AccountKind::ProtonApi.as_str()),
            AccountKind::ProtonApi
        );
        assert_eq!(AccountKind::from_db("unknown"), AccountKind::Imap);
        assert_eq!(
            FolderRole::from_db(FolderRole::Drafts.as_str()),
            FolderRole::Drafts
        );
        assert_eq!(FolderRole::from_db("weird"), FolderRole::Custom);
    }

    #[test]
    fn json_uses_camel_case_contract() {
        let account = Account {
            id: 1,
            email: "a@example.com".into(),
            display_name: "A".into(),
            kind: AccountKind::ProtonBridge,
            provider: "proton-bridge".into(),
            color: None,
            imap_host: Some("127.0.0.1".into()),
            imap_port: Some(1143),
            smtp_host: Some("127.0.0.1".into()),
            smtp_port: Some(1025),
            username: None,
            has_password: false,
        };
        let json = serde_json::to_string(&account).unwrap();
        assert!(json.contains("\"displayName\":\"A\""));
        assert!(json.contains("\"kind\":\"protonBridge\""));
        assert!(json.contains("\"imapPort\":1143"));
        assert!(json.contains("\"hasPassword\":false"));
    }
}
