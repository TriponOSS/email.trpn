use std::path::Path;

use rusqlite::{params, Connection, OptionalExtension};
use trpn_core::{
    Account, AccountKind, AttachmentMeta, CalendarEvent, CalendarInfo, Folder, FolderRole,
    MessageBody, MessageSummary, Note, NoteInput, Wallet, WalletInput,
};

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("database error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
}

const SUMMARY_SELECT: &str = "SELECT m.id, m.account_id, m.folder_id, m.thread_id, m.from_name, m.from_email, m.subject, m.snippet, m.date, m.is_read, m.is_starred, m.has_attachments, a.email, f.name FROM messages m JOIN accounts a ON a.id = m.account_id JOIN folders f ON f.id = m.folder_id";

const MIGRATION_001: &str = r#"
CREATE TABLE accounts (
    id INTEGER PRIMARY KEY,
    email TEXT NOT NULL,
    display_name TEXT NOT NULL DEFAULT '',
    kind TEXT NOT NULL DEFAULT 'imap',
    provider TEXT NOT NULL DEFAULT 'custom',
    color TEXT,
    created_at INTEGER NOT NULL
);

CREATE TABLE folders (
    id INTEGER PRIMARY KEY,
    account_id INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    role TEXT NOT NULL DEFAULT 'custom',
    uidvalidity INTEGER,
    uidnext INTEGER,
    UNIQUE(account_id, name)
);

CREATE TABLE threads (
    id INTEGER PRIMARY KEY,
    account_id INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    subject_norm TEXT NOT NULL,
    last_date INTEGER NOT NULL DEFAULT 0,
    unread_count INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE messages (
    id INTEGER PRIMARY KEY,
    account_id INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    folder_id INTEGER NOT NULL REFERENCES folders(id) ON DELETE CASCADE,
    thread_id INTEGER REFERENCES threads(id) ON DELETE SET NULL,
    uid INTEGER,
    message_id TEXT,
    from_name TEXT,
    from_email TEXT,
    to_addrs TEXT NOT NULL DEFAULT '[]',
    cc_addrs TEXT NOT NULL DEFAULT '[]',
    subject TEXT NOT NULL DEFAULT '',
    snippet TEXT NOT NULL DEFAULT '',
    body_text TEXT,
    body_html TEXT,
    date INTEGER NOT NULL DEFAULT 0,
    size INTEGER NOT NULL DEFAULT 0,
    is_read INTEGER NOT NULL DEFAULT 0,
    is_starred INTEGER NOT NULL DEFAULT 0,
    has_attachments INTEGER NOT NULL DEFAULT 0,
    UNIQUE(account_id, folder_id, uid)
);

CREATE INDEX idx_messages_folder_date ON messages(folder_id, date DESC);
CREATE INDEX idx_messages_thread ON messages(thread_id);

CREATE VIRTUAL TABLE messages_fts USING fts5(
    subject, snippet, body_text,
    content='messages', content_rowid='id',
    tokenize='unicode61'
);

CREATE TRIGGER messages_ai AFTER INSERT ON messages BEGIN
    INSERT INTO messages_fts(rowid, subject, snippet, body_text)
    VALUES (new.id, new.subject, new.snippet, new.body_text);
END;

CREATE TRIGGER messages_ad AFTER DELETE ON messages BEGIN
    INSERT INTO messages_fts(messages_fts, rowid, subject, snippet, body_text)
    VALUES ('delete', old.id, old.subject, old.snippet, old.body_text);
END;

CREATE TRIGGER messages_au AFTER UPDATE ON messages BEGIN
    INSERT INTO messages_fts(messages_fts, rowid, subject, snippet, body_text)
    VALUES ('delete', old.id, old.subject, old.snippet, old.body_text);
    INSERT INTO messages_fts(rowid, subject, snippet, body_text)
    VALUES (new.id, new.subject, new.snippet, new.body_text);
END;

CREATE TABLE attachments (
    id INTEGER PRIMARY KEY,
    message_id INTEGER NOT NULL REFERENCES messages(id) ON DELETE CASCADE,
    filename TEXT NOT NULL,
    mime TEXT NOT NULL DEFAULT 'application/octet-stream',
    size INTEGER NOT NULL DEFAULT 0,
    blob_path TEXT
);

CREATE TABLE outbox (
    id INTEGER PRIMARY KEY,
    account_id INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    raw_mime BLOB NOT NULL,
    status TEXT NOT NULL DEFAULT 'queued',
    scheduled_at INTEGER,
    error TEXT,
    created_at INTEGER NOT NULL
);

CREATE TABLE calendars (
    id INTEGER PRIMARY KEY,
    name TEXT NOT NULL,
    color TEXT NOT NULL DEFAULT '#6b7280',
    source TEXT NOT NULL DEFAULT 'local'
);

CREATE TABLE events (
    id INTEGER PRIMARY KEY,
    calendar_id INTEGER NOT NULL REFERENCES calendars(id) ON DELETE CASCADE,
    uid TEXT,
    summary TEXT NOT NULL DEFAULT '',
    starts_at INTEGER NOT NULL,
    ends_at INTEGER NOT NULL,
    all_day INTEGER NOT NULL DEFAULT 0,
    location TEXT,
    rrule TEXT,
    raw_ics TEXT
);

CREATE INDEX idx_events_start ON events(starts_at);

CREATE TABLE notes (
    id INTEGER PRIMARY KEY,
    title TEXT NOT NULL DEFAULT '',
    body_md TEXT NOT NULL DEFAULT '',
    pinned INTEGER NOT NULL DEFAULT 0,
    updated_at INTEGER NOT NULL
);

CREATE VIRTUAL TABLE notes_fts USING fts5(
    title, body_md,
    content='notes', content_rowid='id',
    tokenize='unicode61'
);

CREATE TRIGGER notes_ai AFTER INSERT ON notes BEGIN
    INSERT INTO notes_fts(rowid, title, body_md) VALUES (new.id, new.title, new.body_md);
END;

CREATE TRIGGER notes_ad AFTER DELETE ON notes BEGIN
    INSERT INTO notes_fts(notes_fts, rowid, title, body_md)
    VALUES ('delete', old.id, old.title, old.body_md);
END;

CREATE TRIGGER notes_au AFTER UPDATE ON notes BEGIN
    INSERT INTO notes_fts(notes_fts, rowid, title, body_md)
    VALUES ('delete', old.id, old.title, old.body_md);
    INSERT INTO notes_fts(rowid, title, body_md) VALUES (new.id, new.title, new.body_md);
END;

CREATE TABLE wallets (
    id INTEGER PRIMARY KEY,
    chain TEXT NOT NULL,
    address TEXT NOT NULL,
    label TEXT NOT NULL DEFAULT '',
    notes TEXT NOT NULL DEFAULT '',
    created_at INTEGER NOT NULL,
    UNIQUE(chain, address)
);
"#;

/// Row payload for inserting a cached message. Watch-only: no secrets involved.
pub struct NewMessage<'a> {
    pub account_id: i64,
    pub folder_id: i64,
    pub thread_id: Option<i64>,
    pub uid: Option<i64>,
    pub from_name: Option<&'a str>,
    pub from_email: Option<&'a str>,
    pub to: &'a [&'a str],
    pub subject: &'a str,
    pub snippet: &'a str,
    pub body_text: Option<&'a str>,
    pub body_html: Option<&'a str>,
    pub date: i64,
    pub is_read: bool,
    pub is_starred: bool,
    pub has_attachments: bool,
}

pub struct Store {
    conn: Connection,
}

impl Store {
    pub fn open(path: impl AsRef<Path>) -> Result<Self, StoreError> {
        let conn = Connection::open(path)?;
        Self::init(conn)
    }

    pub fn open_in_memory() -> Result<Self, StoreError> {
        let conn = Connection::open_in_memory()?;
        Self::init(conn)
    }

    fn init(conn: Connection) -> Result<Self, StoreError> {
        conn.execute_batch(
            "PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL; PRAGMA foreign_keys = ON;",
        )?;
        let store = Store { conn };
        store.migrate()?;
        Ok(store)
    }

    fn migrate(&self) -> Result<(), StoreError> {
        let version: i64 = self
            .conn
            .query_row("PRAGMA user_version", [], |row| row.get(0))?;
        if version < 1 {
            self.conn.execute_batch(MIGRATION_001)?;
            self.conn.pragma_update(None, "user_version", 1)?;
        }
        Ok(())
    }

    // ---- accounts & folders ----

    pub fn add_account(
        &self,
        email: &str,
        display_name: &str,
        provider: &str,
        kind: &AccountKind,
        color: Option<&str>,
    ) -> Result<Account, StoreError> {
        self.conn.execute(
            "INSERT INTO accounts (email, display_name, kind, provider, color, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![email, display_name, kind.as_str(), provider, color, now_ts()],
        )?;
        Ok(Account {
            id: self.conn.last_insert_rowid(),
            email: email.to_string(),
            display_name: display_name.to_string(),
            kind: kind.clone(),
            provider: provider.to_string(),
            color: color.map(str::to_string),
        })
    }

    pub fn accounts(&self) -> Result<Vec<Account>, StoreError> {
        let mut stmt = self
            .conn
            .prepare("SELECT id, email, display_name, kind, provider, color FROM accounts ORDER BY id")?;
        let out = stmt
            .query_map([], |row| {
                Ok(Account {
                    id: row.get(0)?,
                    email: row.get(1)?,
                    display_name: row.get(2)?,
                    kind: AccountKind::from_db(&row.get::<_, String>(3)?),
                    provider: row.get(4)?,
                    color: row.get(5)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(out)
    }

    pub fn add_folder(
        &self,
        account_id: i64,
        name: &str,
        role: &FolderRole,
    ) -> Result<Folder, StoreError> {
        self.conn.execute(
            "INSERT INTO folders (account_id, name, role) VALUES (?1, ?2, ?3)",
            params![account_id, name, role.as_str()],
        )?;
        Ok(Folder {
            id: self.conn.last_insert_rowid(),
            account_id,
            name: name.to_string(),
            role: *role,
            unread: 0,
            total: 0,
        })
    }

    pub fn folders(&self, account_id: i64) -> Result<Vec<Folder>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT f.id, f.account_id, f.name, f.role,
                    (SELECT COUNT(*) FROM messages m WHERE m.folder_id = f.id AND m.is_read = 0),
                    (SELECT COUNT(*) FROM messages m WHERE m.folder_id = f.id)
             FROM folders f WHERE f.account_id = ?1 ORDER BY f.id",
        )?;
        let out = stmt
            .query_map(params![account_id], |row| {
                Ok(Folder {
                    id: row.get(0)?,
                    account_id: row.get(1)?,
                    name: row.get(2)?,
                    role: FolderRole::from_db(&row.get::<_, String>(3)?),
                    unread: row.get(4)?,
                    total: row.get(5)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(out)
    }

    // ---- messages ----

    pub fn insert_message(&self, msg: &NewMessage<'_>) -> Result<i64, StoreError> {
        let to_json = serde_json::to_string(msg.to)?;
        self.conn.execute(
            "INSERT INTO messages (account_id, folder_id, thread_id, uid, from_name, from_email,
                to_addrs, subject, snippet, body_text, body_html, date, is_read, is_starred, has_attachments)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
            params![
                msg.account_id,
                msg.folder_id,
                msg.thread_id,
                msg.uid,
                msg.from_name,
                msg.from_email,
                to_json,
                msg.subject,
                msg.snippet,
                msg.body_text,
                msg.body_html,
                msg.date,
                msg.is_read as i64,
                msg.is_starred as i64,
                msg.has_attachments as i64,
            ],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn messages(&self, folder_id: i64, sort: &str) -> Result<Vec<MessageSummary>, StoreError> {
        let order = order_clause(sort);
        let sql = format!("{SUMMARY_SELECT} WHERE m.folder_id = ?1 ORDER BY {order}");
        let mut stmt = self.conn.prepare(&sql)?;
        let out = stmt
            .query_map(params![folder_id], row_to_summary)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(out)
    }

    /// Cross-account stream: inbox and archive from every account, optionally one account.
    pub fn unified_messages(
        &self,
        account_id: Option<i64>,
        sort: &str,
        limit: i64,
    ) -> Result<Vec<MessageSummary>, StoreError> {
        let order = order_clause(sort);
        let (where_clause, sql) = match account_id {
            Some(_) => (
                "WHERE f.role IN ('inbox', 'archive') AND m.account_id = ?1",
                format!(
                    "{SUMMARY_SELECT} WHERE f.role IN ('inbox', 'archive') AND m.account_id = ?1 ORDER BY {order} LIMIT {limit}"
                ),
            ),
            None => (
                "WHERE f.role IN ('inbox', 'archive')",
                format!(
                    "{SUMMARY_SELECT} WHERE f.role IN ('inbox', 'archive') ORDER BY {order} LIMIT {limit}"
                ),
            ),
        };
        let _ = where_clause;
        let mut stmt = self.conn.prepare(&sql)?;
        let out = match account_id {
            Some(id) => stmt
                .query_map(params![id], row_to_summary)?
                .collect::<rusqlite::Result<Vec<_>>>()?,
            None => stmt
                .query_map([], row_to_summary)?
                .collect::<rusqlite::Result<Vec<_>>>()?,
        };
        Ok(out)
    }

    pub fn search_messages(&self, query: &str, sort: &str) -> Result<Vec<MessageSummary>, StoreError> {
        let match_expr = fts_query(query);
        if match_expr.is_empty() {
            return Ok(Vec::new());
        }
        let order = order_clause(sort);
        let sql = format!(
            "{SUMMARY_SELECT} WHERE m.id IN (SELECT rowid FROM messages_fts WHERE messages_fts MATCH ?1) ORDER BY {order}"
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let out = stmt
            .query_map(params![match_expr], row_to_summary)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(out)
    }

    pub fn message(&self, id: i64) -> Result<Option<MessageBody>, StoreError> {
        let row = self
            .conn
            .query_row(
                "SELECT id, account_id, folder_id, subject, from_name, from_email, to_addrs, cc_addrs,
                        date, is_read, is_starred, body_text, body_html
                 FROM messages WHERE id = ?1",
                params![id],
                |row| {
                    Ok((
                        row.get::<_, i64>(0)?,
                        row.get::<_, i64>(1)?,
                        row.get::<_, i64>(2)?,
                        row.get::<_, String>(3)?,
                        row.get::<_, Option<String>>(4)?,
                        row.get::<_, Option<String>>(5)?,
                        row.get::<_, String>(6)?,
                        row.get::<_, String>(7)?,
                        row.get::<_, i64>(8)?,
                        row.get::<_, i64>(9)? != 0,
                        row.get::<_, i64>(10)? != 0,
                        row.get::<_, Option<String>>(11)?,
                        row.get::<_, Option<String>>(12)?,
                    ))
                },
            )
            .optional()?;
        let Some((
            id,
            account_id,
            folder_id,
            subject,
            from_name,
            from_email,
            to_json,
            cc_json,
            date,
            is_read,
            is_starred,
            body_text,
            body_html,
        )) = row
        else {
            return Ok(None);
        };
        let to: Vec<String> = serde_json::from_str(&to_json).unwrap_or_default();
        let cc: Vec<String> = serde_json::from_str(&cc_json).unwrap_or_default();
        let mut stmt = self
            .conn
            .prepare("SELECT id, filename, mime, size FROM attachments WHERE message_id = ?1 ORDER BY id")?;
        let attachments = stmt
            .query_map(params![id], |row| {
                Ok(AttachmentMeta {
                    id: row.get(0)?,
                    filename: row.get(1)?,
                    mime: row.get(2)?,
                    size: row.get(3)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(Some(MessageBody {
            id,
            account_id,
            folder_id,
            subject,
            from_name,
            from_email,
            to,
            cc,
            date,
            is_read,
            is_starred,
            body_text,
            body_html,
            attachments,
        }))
    }

    pub fn set_read(&self, id: i64, read: bool) -> Result<(), StoreError> {
        self.conn.execute(
            "UPDATE messages SET is_read = ?1 WHERE id = ?2",
            params![read as i64, id],
        )?;
        Ok(())
    }

    pub fn set_starred(&self, id: i64, starred: bool) -> Result<(), StoreError> {
        self.conn.execute(
            "UPDATE messages SET is_starred = ?1 WHERE id = ?2",
            params![starred as i64, id],
        )?;
        Ok(())
    }

    // ---- notes ----

    pub fn notes(&self) -> Result<Vec<Note>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, title, body_md, pinned, updated_at FROM notes ORDER BY pinned DESC, updated_at DESC, id DESC",
        )?;
        let out = stmt
            .query_map([], row_to_note)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(out)
    }

    pub fn search_notes(&self, query: &str) -> Result<Vec<Note>, StoreError> {
        let match_expr = fts_query(query);
        if match_expr.is_empty() {
            return Ok(Vec::new());
        }
        let mut stmt = self.conn.prepare(
            "SELECT id, title, body_md, pinned, updated_at FROM notes
             WHERE id IN (SELECT rowid FROM notes_fts WHERE notes_fts MATCH ?1)
             ORDER BY pinned DESC, updated_at DESC, id DESC",
        )?;
        let out = stmt
            .query_map(params![match_expr], row_to_note)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(out)
    }

    pub fn save_note(&self, input: &NoteInput) -> Result<Note, StoreError> {
        let now = now_ts();
        let id = match input.id {
            Some(id) => {
                self.conn.execute(
                    "UPDATE notes SET title = ?1, body_md = ?2, pinned = ?3, updated_at = ?4 WHERE id = ?5",
                    params![input.title, input.body_md, input.pinned as i64, now, id],
                )?;
                id
            }
            None => {
                self.conn.execute(
                    "INSERT INTO notes (title, body_md, pinned, updated_at) VALUES (?1, ?2, ?3, ?4)",
                    params![input.title, input.body_md, input.pinned as i64, now],
                )?;
                self.conn.last_insert_rowid()
            }
        };
        Ok(Note {
            id,
            title: input.title.clone(),
            body_md: input.body_md.clone(),
            pinned: input.pinned,
            updated_at: now,
        })
    }

    pub fn delete_account(&self, id: i64) -> Result<(), StoreError> {
        self.conn
            .execute("DELETE FROM accounts WHERE id = ?1", params![id])?;
        Ok(())
    }

    pub fn delete_note(&self, id: i64) -> Result<(), StoreError> {
        self.conn
            .execute("DELETE FROM notes WHERE id = ?1", params![id])?;
        Ok(())
    }

    // ---- calendar ----

    pub fn calendars(&self) -> Result<Vec<CalendarInfo>, StoreError> {
        let mut stmt = self
            .conn
            .prepare("SELECT id, name, color, source FROM calendars ORDER BY id")?;
        let out = stmt
            .query_map([], |row| {
                Ok(CalendarInfo {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    color: row.get(2)?,
                    source: row.get(3)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(out)
    }

    pub fn add_calendar(
        &self,
        name: &str,
        color: &str,
        source: &str,
    ) -> Result<CalendarInfo, StoreError> {
        self.conn.execute(
            "INSERT INTO calendars (name, color, source) VALUES (?1, ?2, ?3)",
            params![name, color, source],
        )?;
        Ok(CalendarInfo {
            id: self.conn.last_insert_rowid(),
            name: name.to_string(),
            color: color.to_string(),
            source: source.to_string(),
        })
    }

    pub fn events(&self) -> Result<Vec<CalendarEvent>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, calendar_id, summary, starts_at, ends_at, all_day, location FROM events ORDER BY starts_at, id",
        )?;
        let out = stmt
            .query_map([], |row| {
                Ok(CalendarEvent {
                    id: row.get(0)?,
                    calendar_id: row.get(1)?,
                    summary: row.get(2)?,
                    starts_at: row.get(3)?,
                    ends_at: row.get(4)?,
                    all_day: row.get::<_, i64>(5)? != 0,
                    location: row.get(6)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(out)
    }

    pub fn add_event(
        &self,
        calendar_id: i64,
        summary: &str,
        starts_at: i64,
        ends_at: i64,
        all_day: bool,
        location: Option<&str>,
    ) -> Result<CalendarEvent, StoreError> {
        self.conn.execute(
            "INSERT INTO events (calendar_id, summary, starts_at, ends_at, all_day, location) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![calendar_id, summary, starts_at, ends_at, all_day as i64, location],
        )?;
        Ok(CalendarEvent {
            id: self.conn.last_insert_rowid(),
            calendar_id,
            summary: summary.to_string(),
            starts_at,
            ends_at,
            all_day,
            location: location.map(str::to_string),
        })
    }

    // ---- wallets (watch-only addresses; never stores keys or seed phrases) ----

    pub fn wallets(&self) -> Result<Vec<Wallet>, StoreError> {
        let mut stmt = self
            .conn
            .prepare("SELECT id, chain, address, label, notes FROM wallets ORDER BY id")?;
        let out = stmt
            .query_map([], |row| {
                Ok(Wallet {
                    id: row.get(0)?,
                    chain: row.get(1)?,
                    address: row.get(2)?,
                    label: row.get(3)?,
                    notes: row.get(4)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(out)
    }

    pub fn add_wallet(&self, input: &WalletInput) -> Result<Wallet, StoreError> {
        self.conn.execute(
            "INSERT INTO wallets (chain, address, label, notes, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![input.chain, input.address, input.label, input.notes, now_ts()],
        )?;
        Ok(Wallet {
            id: self.conn.last_insert_rowid(),
            chain: input.chain.clone(),
            address: input.address.clone(),
            label: input.label.clone(),
            notes: input.notes.clone(),
        })
    }

    pub fn delete_wallet(&self, id: i64) -> Result<(), StoreError> {
        self.conn
            .execute("DELETE FROM wallets WHERE id = ?1", params![id])?;
        Ok(())
    }
}

fn now_ts() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn row_to_summary(row: &rusqlite::Row<'_>) -> rusqlite::Result<MessageSummary> {
    Ok(MessageSummary {
        id: row.get(0)?,
        account_id: row.get(1)?,
        folder_id: row.get(2)?,
        thread_id: row.get(3)?,
        from_name: row.get(4)?,
        from_email: row.get(5)?,
        subject: row.get(6)?,
        snippet: row.get(7)?,
        date: row.get(8)?,
        is_read: row.get::<_, i64>(9)? != 0,
        is_starred: row.get::<_, i64>(10)? != 0,
        has_attachments: row.get::<_, i64>(11)? != 0,
        account_email: row.get(12)?,
        folder_name: row.get(13)?,
    })
}

fn order_clause(sort: &str) -> &'static str {
    match sort {
        "sender" => "m.from_name COLLATE NOCASE, m.date DESC",
        "account" => "a.email COLLATE NOCASE, m.date DESC",
        _ => "m.date DESC, m.id DESC",
    }
}

fn row_to_note(row: &rusqlite::Row<'_>) -> rusqlite::Result<Note> {
    Ok(Note {
        id: row.get(0)?,
        title: row.get(1)?,
        body_md: row.get(2)?,
        pinned: row.get::<_, i64>(3)? != 0,
        updated_at: row.get(4)?,
    })
}

/// Wrap each term in quotes so raw FTS operators from user input cannot break the query.
fn fts_query(query: &str) -> String {
    query
        .split_whitespace()
        .map(|t| t.replace('"', ""))
        .filter(|t| !t.is_empty())
        .map(|t| format!("\"{t}\""))
        .collect::<Vec<_>>()
        .join(" AND ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seed_message(store: &Store, folder_id: i64) -> i64 {
        store
            .insert_message(&NewMessage {
                account_id: 1,
                folder_id,
                thread_id: None,
                uid: Some(10),
                from_name: Some("Aria Chen"),
                from_email: Some("aria@example.com"),
                to: &["me@example.com"],
                subject: "Quarterly invoice review",
                snippet: "Please review the attached invoice before Friday",
                body_text: Some("Please review the attached invoice before Friday. Thanks, Aria"),
                body_html: None,
                date: 1_700_000_000,
                is_read: false,
                is_starred: true,
                has_attachments: true,
            })
            .unwrap()
    }

    #[test]
    fn accounts_folders_and_messages_roundtrip() {
        let store = Store::open_in_memory().unwrap();
        let account = store
            .add_account("mara@example.com", "Mara", "custom", &AccountKind::Imap, Some("#e07a3a"))
            .unwrap();
        assert_eq!(account.provider, "custom");
        let folder = store.add_folder(account.id, "Inbox", &FolderRole::Inbox).unwrap();
        let msg_id = seed_message(&store, folder.id);

        let folders = store.folders(account.id).unwrap();
        assert_eq!(folders.len(), 1);
        assert_eq!(folders[0].total, 1);
        assert_eq!(folders[0].unread, 1);

        store.set_read(msg_id, true).unwrap();
        let folders = store.folders(account.id).unwrap();
        assert_eq!(folders[0].unread, 0);

        let list = store.messages(folder.id, "date").unwrap();
        assert_eq!(list.len(), 1);
        assert!(list[0].is_read);
        assert!(list[0].is_starred);
        assert_eq!(list[0].account_email, "mara@example.com");
        assert_eq!(list[0].folder_name, "Inbox");

        let body = store.message(msg_id).unwrap().unwrap();
        assert_eq!(body.to, vec!["me@example.com".to_string()]);
        assert_eq!(body.subject, "Quarterly invoice review");
        assert!(store.message(9999).unwrap().is_none());
    }

    #[test]
    fn search_messages_uses_fts_and_survives_flag_updates() {
        let store = Store::open_in_memory().unwrap();
        let account = store
            .add_account("mara@example.com", "Mara", "custom", &AccountKind::Imap, None)
            .unwrap();
        let folder = store.add_folder(account.id, "Inbox", &FolderRole::Inbox).unwrap();
        let id = seed_message(&store, folder.id);
        store.set_starred(id, false).unwrap();

        let hits = store.search_messages("invoice", "date").unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].id, id);
        assert!(store.search_messages("nonexistentterm", "date").unwrap().is_empty());
        // Unbalanced quotes must not error.
        assert_eq!(store.search_messages("invoice\"", "date").unwrap().len(), 1);
    }

    #[test]
    fn unified_stream_merges_accounts_and_sorts() {
        let store = Store::open_in_memory().unwrap();
        let first = store
            .add_account("one@example.com", "One", "custom", &AccountKind::Imap, None)
            .unwrap();
        let second = store
            .add_account("two@proton.me", "Two", "proton", &AccountKind::ProtonApi, None)
            .unwrap();
        let first_inbox = store.add_folder(first.id, "Inbox", &FolderRole::Inbox).unwrap();
        let first_sent = store.add_folder(first.id, "Sent", &FolderRole::Sent).unwrap();
        let second_inbox = store.add_folder(second.id, "Inbox", &FolderRole::Inbox).unwrap();

        let mut older = NewMessage {
            account_id: first.id,
            folder_id: first_inbox.id,
            thread_id: None,
            uid: Some(1),
            from_name: Some("Zoe"),
            from_email: Some("zoe@example.com"),
            to: &["one@example.com"],
            subject: "Older message",
            snippet: "first",
            body_text: Some("first"),
            body_html: None,
            date: 1_600_000_000,
            is_read: true,
            is_starred: false,
            has_attachments: false,
        };
        store.insert_message(&older).unwrap();
        older.account_id = second.id;
        older.folder_id = second_inbox.id;
        older.uid = Some(7);
        older.from_name = Some("Ada");
        older.subject = "Newer message";
        older.date = 1_700_000_000;
        store.insert_message(&older).unwrap();
        // Sent mail stays out of the combined inbox stream.
        older.folder_id = first_sent.id;
        older.uid = Some(9);
        older.subject = "Sent only";
        store.insert_message(&older).unwrap();

        let all = store.unified_messages(None, "date", 50).unwrap();
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].subject, "Newer message");
        assert_eq!(all[0].account_email, "two@proton.me");
        assert_eq!(all[1].account_email, "one@example.com");

        let by_sender = store.unified_messages(None, "sender", 50).unwrap();
        assert_eq!(by_sender[0].from_name.as_deref(), Some("Ada"));

        let only_first = store.unified_messages(Some(first.id), "date", 50).unwrap();
        assert_eq!(only_first.len(), 1);
        assert_eq!(only_first[0].subject, "Older message");

        store.delete_account(second.id).unwrap();
        assert_eq!(store.unified_messages(None, "date", 50).unwrap().len(), 1);
        assert!(store.folders(second.id).unwrap().is_empty());
    }

    #[test]
    fn notes_crud_and_search() {
        let store = Store::open_in_memory().unwrap();
        let note = store
            .save_note(&NoteInput {
                id: None,
                title: "Groceries".into(),
                body_md: "milk and coffee beans".into(),
                pinned: false,
            })
            .unwrap();
        assert_eq!(store.notes().unwrap().len(), 1);

        let updated = store
            .save_note(&NoteInput {
                id: Some(note.id),
                title: "Groceries".into(),
                body_md: "milk".into(),
                pinned: true,
            })
            .unwrap();
        assert_eq!(updated.id, note.id);
        assert!(store.notes().unwrap()[0].pinned);
        assert!(store.search_notes("coffee").unwrap().is_empty());

        let hits = store.search_notes("milk").unwrap();
        assert_eq!(hits.len(), 1);

        store.delete_note(note.id).unwrap();
        assert!(store.notes().unwrap().is_empty());
    }

    #[test]
    fn wallets_and_calendar() {
        let store = Store::open_in_memory().unwrap();
        let wallet = store
            .add_wallet(&WalletInput {
                chain: "btc".into(),
                address: "bc1qexample".into(),
                label: "Cold".into(),
                notes: String::new(),
            })
            .unwrap();
        assert_eq!(store.wallets().unwrap().len(), 1);

        let duplicate = store.add_wallet(&WalletInput {
            chain: "btc".into(),
            address: "bc1qexample".into(),
            label: "Dup".into(),
            notes: String::new(),
        });
        assert!(duplicate.is_err());

        store.delete_wallet(wallet.id).unwrap();
        assert!(store.wallets().unwrap().is_empty());

        let calendar = store.add_calendar("Work", "#e07a3a", "local").unwrap();
        let event = store
            .add_event(calendar.id, "Design review", 1_700_000_000, 1_700_003_600, false, Some("Room 2"))
            .unwrap();
        let events = store.events().unwrap();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].id, event.id);
    }
}
