use std::path::Path;

use rusqlite::{params, Connection, OptionalExtension};
use trpn_core::{
    Account, AccountKind, AttachmentMeta, DraftInput, Folder, FolderRole, MessageBody,
    MessageSummary, Note, NoteInput,
};

mod calendar;
mod dav_contacts;
mod folders;
mod people;
mod rules;
mod settings;
mod tags;

pub use calendar::StoredEvent;
pub use dav_contacts::{AddressBookSource, StoredContact};

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("database error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("{0}")]
    Invalid(String),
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
    imap_host TEXT,
    imap_port INTEGER,
    smtp_host TEXT,
    smtp_port INTEGER,
    username TEXT,
    created_at INTEGER NOT NULL
);

CREATE TABLE folders (
    id INTEGER PRIMARY KEY,
    account_id INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    role TEXT NOT NULL DEFAULT 'custom',
    imap_name TEXT,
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

"#;

const MIGRATION_002: &str = r#"
ALTER TABLE outbox ADD COLUMN attempts INTEGER NOT NULL DEFAULT 0;
ALTER TABLE outbox ADD COLUMN last_attempt INTEGER;
ALTER TABLE calendars ADD COLUMN url TEXT;
ALTER TABLE calendars ADD COLUMN username TEXT;
ALTER TABLE calendars ADD COLUMN sync_token TEXT;
ALTER TABLE events ADD COLUMN description TEXT;
ALTER TABLE events ADD COLUMN reminder_minutes INTEGER;
ALTER TABLE folders ADD COLUMN last_sync INTEGER;

CREATE TABLE settings (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL,
    updated_at INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE rules (
    id INTEGER PRIMARY KEY,
    name TEXT NOT NULL DEFAULT '',
    enabled INTEGER NOT NULL DEFAULT 1,
    field TEXT NOT NULL DEFAULT 'from',
    operator TEXT NOT NULL DEFAULT 'contains',
    value TEXT NOT NULL DEFAULT '',
    action TEXT NOT NULL DEFAULT 'moveToRole',
    action_value TEXT,
    position INTEGER NOT NULL DEFAULT 0
);

CREATE INDEX idx_rules_position ON rules(position, id);

CREATE TABLE contacts (
    id INTEGER PRIMARY KEY,
    name TEXT NOT NULL DEFAULT '',
    email TEXT NOT NULL,
    organization TEXT,
    notes TEXT
);

CREATE UNIQUE INDEX idx_contacts_email ON contacts(email);

CREATE VIRTUAL TABLE contacts_fts USING fts5(
    name, email,
    content='contacts', content_rowid='id',
    tokenize='unicode61'
);

CREATE TRIGGER contacts_ai AFTER INSERT ON contacts BEGIN
    INSERT INTO contacts_fts(rowid, name, email) VALUES (new.id, new.name, new.email);
END;

CREATE TRIGGER contacts_ad AFTER DELETE ON contacts BEGIN
    INSERT INTO contacts_fts(contacts_fts, rowid, name, email)
    VALUES ('delete', old.id, old.name, old.email);
END;

CREATE TRIGGER contacts_au AFTER UPDATE ON contacts BEGIN
    INSERT INTO contacts_fts(contacts_fts, rowid, name, email)
    VALUES ('delete', old.id, old.name, old.email);
    INSERT INTO contacts_fts(rowid, name, email) VALUES (new.id, new.name, new.email);
END;

CREATE TABLE signatures (
    id INTEGER PRIMARY KEY,
    account_id INTEGER REFERENCES accounts(id) ON DELETE CASCADE,
    name TEXT NOT NULL DEFAULT '',
    body TEXT NOT NULL DEFAULT '',
    is_default INTEGER NOT NULL DEFAULT 0
);

CREATE INDEX idx_signatures_account ON signatures(account_id);
"#;

const MIGRATION_003: &str = r#"
ALTER TABLE calendars ADD COLUMN account_id INTEGER REFERENCES accounts(id) ON DELETE CASCADE;
ALTER TABLE events ADD COLUMN dav_href TEXT;
ALTER TABLE events ADD COLUMN dav_etag TEXT;
ALTER TABLE messages ADD COLUMN calendar_invite TEXT;

CREATE INDEX idx_events_calendar_start ON events(calendar_id, starts_at);
"#;

const MIGRATION_004: &str = r#"
ALTER TABLE contacts ADD COLUMN uid TEXT;
ALTER TABLE contacts ADD COLUMN account_id INTEGER REFERENCES accounts(id) ON DELETE CASCADE;
ALTER TABLE contacts ADD COLUMN dav_href TEXT;
ALTER TABLE contacts ADD COLUMN dav_etag TEXT;

CREATE INDEX idx_contacts_dav ON contacts(account_id, dav_href);

CREATE TABLE address_books (
    id INTEGER PRIMARY KEY,
    account_id INTEGER REFERENCES accounts(id) ON DELETE CASCADE,
    name TEXT NOT NULL DEFAULT '',
    url TEXT NOT NULL,
    username TEXT
);
"#;

const MIGRATION_005: &str = r#"
ALTER TABLE accounts ADD COLUMN jmap_url TEXT;
ALTER TABLE messages ADD COLUMN jmap_id TEXT;

CREATE INDEX idx_messages_jmap ON messages(folder_id, jmap_id);
"#;

/// Where the walk towards older mail has reached, per folder: a uid for IMAP, a page for Proton.
const MIGRATION_008: &str = r#"
ALTER TABLE folders ADD COLUMN backfill_cursor INTEGER NOT NULL DEFAULT 0;
ALTER TABLE folders ADD COLUMN backfill_done INTEGER NOT NULL DEFAULT 0;
"#;

const MIGRATION_007: &str = r#"
ALTER TABLE messages RENAME COLUMN jmap_id TO server_id;

DROP INDEX IF EXISTS idx_messages_jmap;
CREATE INDEX idx_messages_server ON messages(folder_id, server_id);
"#;

const MIGRATION_006: &str = r#"
CREATE TABLE tags (
    id INTEGER PRIMARY KEY,
    name TEXT NOT NULL UNIQUE,
    color TEXT NOT NULL DEFAULT '#3b82f6'
);

CREATE TABLE message_tags (
    message_id INTEGER NOT NULL REFERENCES messages(id) ON DELETE CASCADE,
    tag_id INTEGER NOT NULL REFERENCES tags(id) ON DELETE CASCADE,
    PRIMARY KEY (message_id, tag_id)
);

CREATE INDEX idx_message_tags_tag ON message_tags(tag_id, message_id);
"#;

pub use settings::OutboxItem;

/// Row payload for inserting attachment metadata discovered while parsing a message.
pub struct NewAttachment<'a> {
    pub message_id: i64,
    pub filename: &'a str,
    pub mime: &'a str,
    pub size: i64,
}

/// A cached message's UID together with the flags stored for it locally.
pub struct UidFlags {
    pub message_id: i64,
    pub uid: i64,
    pub is_read: bool,
    pub is_starred: bool,
}

/// Row payload for inserting a cached message.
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
    /// Raw `text/calendar` invitation carried by the message, when it has one.
    pub calendar_invite: Option<&'a str>,
}

pub struct Store {
    conn: Connection,
}

impl Store {
    pub fn open(path: impl AsRef<Path>) -> Result<Self, StoreError> {
        let conn = Connection::open(path)?;
        Self::init(conn)
    }

    /// Path of the database file, when it is on disk.
    pub fn path(&self) -> Option<String> {
        self.conn.path().map(str::to_string)
    }

    /// A second connection to the same database file, so long-running work never holds up
    /// callers of this one. An in-memory store has no file to share.
    pub fn reopen(&self) -> Result<Self, StoreError> {
        Self::open(self.conn.path().unwrap_or_default())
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
        if version < 2 {
            self.conn.execute_batch(MIGRATION_002)?;
            self.conn.pragma_update(None, "user_version", 2)?;
        }
        if version < 3 {
            self.conn.execute_batch(MIGRATION_003)?;
            self.conn.pragma_update(None, "user_version", 3)?;
        }
        if version < 4 {
            self.conn.execute_batch(MIGRATION_004)?;
            self.conn.pragma_update(None, "user_version", 4)?;
        }
        if version < 5 {
            self.conn.execute_batch(MIGRATION_005)?;
            self.conn.pragma_update(None, "user_version", 5)?;
        }
        if version < 6 {
            self.conn.execute_batch(MIGRATION_006)?;
            self.conn.pragma_update(None, "user_version", 6)?;
        }
        if version < 7 {
            self.conn.execute_batch(MIGRATION_007)?;
            self.conn.pragma_update(None, "user_version", 7)?;
        }
        if version < 8 {
            self.conn.execute_batch(MIGRATION_008)?;
            self.conn.pragma_update(None, "user_version", 8)?;
        }
        Ok(())
    }

    // ---- walking back through older mail ----

    /// Where the walk towards older mail stands: the lowest uid cached, and whether the server
    /// had nothing older left.
    pub fn folder_backfill(&self, folder_id: i64) -> Result<(i64, bool), StoreError> {
        let state = self
            .conn
            .query_row(
                "SELECT COALESCE(backfill_cursor, 0), COALESCE(backfill_done, 0)
                 FROM folders WHERE id = ?1",
                params![folder_id],
                |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)? != 0)),
            )
            .optional()?;
        Ok(state.unwrap_or((0, false)))
    }

    /// Record how far the walk towards older mail has reached.
    pub fn set_folder_backfill(
        &self,
        folder_id: i64,
        cursor: i64,
        done: bool,
    ) -> Result<(), StoreError> {
        self.conn.execute(
            "UPDATE folders SET backfill_cursor = ?1, backfill_done = ?2 WHERE id = ?3",
            params![cursor, i64::from(done), folder_id],
        )?;
        Ok(())
    }

    /// One folder by id.
    pub fn folder_by_id(&self, folder_id: i64) -> Result<Option<Folder>, StoreError> {
        let folder = self
            .conn
            .query_row(
                "SELECT id, account_id, name, role FROM folders WHERE id = ?1",
                params![folder_id],
                |row| {
                    Ok(Folder {
                        id: row.get(0)?,
                        account_id: row.get(1)?,
                        name: row.get(2)?,
                        role: FolderRole::from_db(&row.get::<_, String>(3)?),
                        unread: 0,
                        total: 0,
                    })
                },
            )
            .optional()?;
        Ok(folder)
    }

    /// The oldest message date cached for a folder, where the walk towards older mail resumes.
    pub fn oldest_date(&self, folder_id: i64) -> Result<Option<i64>, StoreError> {
        let oldest = self.conn.query_row(
            "SELECT MIN(date) FROM messages WHERE folder_id = ?1",
            params![folder_id],
            |row| row.get::<_, Option<i64>>(0),
        )?;
        Ok(oldest)
    }

    /// The lowest uid cached for a folder, which is where older mail resumes from.
    pub fn lowest_uid(&self, folder_id: i64) -> Result<Option<i64>, StoreError> {
        let lowest = self.conn.query_row(
            "SELECT MIN(uid) FROM messages WHERE folder_id = ?1 AND uid IS NOT NULL",
            params![folder_id],
            |row| row.get::<_, Option<i64>>(0),
        )?;
        Ok(lowest)
    }

    /// Folders that still have mail older than what is cached, for the account given.
    pub fn folders_to_backfill(&self, account_id: i64) -> Result<Vec<Folder>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT f.id, f.account_id, f.name, f.role, 0, 0
             FROM folders f
             WHERE f.account_id = ?1 AND COALESCE(f.backfill_done, 0) = 0 AND f.imap_name IS NOT NULL
             ORDER BY f.id",
        )?;
        let rows = stmt.query_map(params![account_id], |row| {
            Ok(Folder {
                id: row.get(0)?,
                account_id: row.get(1)?,
                name: row.get(2)?,
                role: FolderRole::from_db(&row.get::<_, String>(3)?),
                unread: row.get(4)?,
                total: row.get(5)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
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
            "INSERT INTO accounts (email, display_name, kind, provider, color, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                email,
                display_name,
                kind.as_str(),
                provider,
                color,
                now_ts()
            ],
        )?;
        let id = self.conn.last_insert_rowid();
        self.account(id)?
            .ok_or_else(|| StoreError::Sqlite(rusqlite::Error::QueryReturnedNoRows))
    }

    /// Point an account at specific servers (manual entry, or a provider the catalogue lacks).
    pub fn set_account_servers(
        &self,
        id: i64,
        imap_host: Option<&str>,
        imap_port: Option<i64>,
        smtp_host: Option<&str>,
        smtp_port: Option<i64>,
        username: Option<&str>,
    ) -> Result<(), StoreError> {
        self.conn.execute(
            "UPDATE accounts SET imap_host = ?1, imap_port = ?2, smtp_host = ?3, smtp_port = ?4,
                    username = ?5
             WHERE id = ?6",
            params![imap_host, imap_port, smtp_host, smtp_port, username, id],
        )?;
        Ok(())
    }

    /// Point a JMAP account at its session address.
    pub fn set_account_jmap_url(&self, id: i64, url: Option<&str>) -> Result<(), StoreError> {
        self.conn.execute(
            "UPDATE accounts SET jmap_url = ?1 WHERE id = ?2",
            params![url, id],
        )?;
        Ok(())
    }

    pub fn accounts(&self) -> Result<Vec<Account>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, email, display_name, kind, provider, color, imap_host, imap_port, smtp_host,
                    smtp_port, username, jmap_url
             FROM accounts ORDER BY id",
        )?;
        let out = stmt
            .query_map([], |row| {
                Ok(Account {
                    id: row.get(0)?,
                    email: row.get(1)?,
                    display_name: row.get(2)?,
                    kind: AccountKind::from_db(&row.get::<_, String>(3)?),
                    provider: row.get(4)?,
                    color: row.get(5)?,
                    imap_host: row.get(6)?,
                    imap_port: row.get(7)?,
                    smtp_host: row.get(8)?,
                    smtp_port: row.get(9)?,
                    username: row.get(10)?,
                    jmap_url: row.get(11)?,
                    has_password: false,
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
                to_addrs, subject, snippet, body_text, body_html, date, is_read, is_starred,
                has_attachments, calendar_invite)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)",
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
                msg.calendar_invite,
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

    /// Folders from every account collapsed by role, with synthetic negative ids.
    pub fn unified_folders(&self) -> Result<Vec<Folder>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT f.role,
                    COALESCE(SUM(CASE WHEN m.is_read = 0 THEN 1 ELSE 0 END), 0),
                    COUNT(m.id)
             FROM folders f
             LEFT JOIN messages m ON m.folder_id = f.id
             GROUP BY f.role
             ORDER BY CASE f.role
                 WHEN 'inbox' THEN 0
                 WHEN 'archive' THEN 1
                 WHEN 'sent' THEN 2
                 WHEN 'drafts' THEN 3
                 WHEN 'spam' THEN 4
                 WHEN 'trash' THEN 5
                 ELSE 6
             END",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, i64>(2)?,
            ))
        })?;
        let mut out = Vec::new();
        for (index, row) in rows.enumerate() {
            let (role, unread, total) = row?;
            let folder_role = FolderRole::from_db(&role);
            out.push(Folder {
                id: -((index as i64) + 1),
                account_id: 0,
                name: folder_role_label(&folder_role).to_string(),
                role: folder_role,
                unread,
                total,
            });
        }
        Ok(out)
    }

    /// Cross-account stream, optionally narrowed to one account and a set of folder roles.
    /// Roles outside the known set are ignored; no roles means inbox plus archive.
    pub fn unified_messages(
        &self,
        account_id: Option<i64>,
        roles: Option<Vec<String>>,
        sort: &str,
        limit: i64,
    ) -> Result<Vec<MessageSummary>, StoreError> {
        let order = order_clause(sort);
        let role_list = sanitize_roles(roles)
            .iter()
            .map(|role| format!("'{role}'"))
            .collect::<Vec<_>>()
            .join(", ");
        let sql = match account_id {
            Some(_) => format!(
                "{SUMMARY_SELECT} WHERE f.role IN ({role_list}) AND m.account_id = ?1 ORDER BY {order} LIMIT {limit}"
            ),
            None => format!(
                "{SUMMARY_SELECT} WHERE f.role IN ({role_list}) ORDER BY {order} LIMIT {limit}"
            ),
        };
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

    pub fn search_messages(
        &self,
        query: &str,
        sort: &str,
    ) -> Result<Vec<MessageSummary>, StoreError> {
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
        let mut stmt = self.conn.prepare(
            "SELECT id, filename, mime, size FROM attachments WHERE message_id = ?1 ORDER BY id",
        )?;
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

    /// Attach metadata for one parsed attachment part.
    pub fn insert_attachment(&self, attachment: &NewAttachment<'_>) -> Result<i64, StoreError> {
        self.conn.execute(
            "INSERT INTO attachments (message_id, filename, mime, size) VALUES (?1, ?2, ?3, ?4)",
            params![
                attachment.message_id,
                attachment.filename,
                attachment.mime,
                attachment.size
            ],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    /// Local file holding an attachment's bytes, once it has been saved to disk.
    pub fn attachment_blob(&self, id: i64) -> Result<Option<String>, StoreError> {
        let path = self
            .conn
            .query_row(
                "SELECT blob_path FROM attachments WHERE id = ?1",
                params![id],
                |row| row.get::<_, Option<String>>(0),
            )
            .optional()?;
        Ok(path.flatten())
    }

    /// Message an attachment belongs to.
    pub fn attachment_owner(&self, id: i64) -> Result<Option<i64>, StoreError> {
        let owner = self
            .conn
            .query_row(
                "SELECT message_id FROM attachments WHERE id = ?1",
                params![id],
                |row| row.get::<_, i64>(0),
            )
            .optional()?;
        Ok(owner)
    }

    pub fn set_attachment_blob(&self, id: i64, path: &str) -> Result<(), StoreError> {
        self.conn.execute(
            "UPDATE attachments SET blob_path = ?1 WHERE id = ?2",
            params![path, id],
        )?;
        Ok(())
    }

    /// Metadata for one stored attachment.
    pub fn attachment_meta(&self, id: i64) -> Result<Option<AttachmentMeta>, StoreError> {
        let meta = self
            .conn
            .query_row(
                "SELECT id, filename, mime, size FROM attachments WHERE id = ?1",
                params![id],
                |row| {
                    Ok(AttachmentMeta {
                        id: row.get(0)?,
                        filename: row.get(1)?,
                        mime: row.get(2)?,
                        size: row.get(3)?,
                    })
                },
            )
            .optional()?;
        Ok(meta)
    }

    /// Ids of every cached message, for whole-mailbox passes such as rules.
    pub fn all_message_ids(&self) -> Result<Vec<i64>, StoreError> {
        let mut stmt = self.conn.prepare("SELECT id FROM messages ORDER BY id")?;
        let out = stmt
            .query_map([], |row| row.get::<_, i64>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(out)
    }

    /// UID of an attachment's message, when the message still has one.
    pub fn attachment_uid(&self, id: i64) -> Result<Option<i64>, StoreError> {
        let uid = self
            .conn
            .query_row(
                "SELECT m.uid FROM attachments a JOIN messages m ON m.id = a.message_id WHERE a.id = ?1",
                params![id],
                |row| row.get::<_, Option<i64>>(0),
            )
            .optional()?;
        Ok(uid.flatten())
    }

    /// The newest cached messages of a folder with the flags held for them locally.
    pub fn recent_uid_flags(
        &self,
        folder_id: i64,
        limit: i64,
    ) -> Result<Vec<UidFlags>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, uid, is_read, is_starred FROM messages
             WHERE folder_id = ?1 AND uid IS NOT NULL
             ORDER BY date DESC, id DESC LIMIT ?2",
        )?;
        let out = stmt
            .query_map(params![folder_id, limit], |row| {
                Ok(UidFlags {
                    message_id: row.get(0)?,
                    uid: row.get::<_, Option<i64>>(1)?.unwrap_or(0),
                    is_read: row.get::<_, i64>(2)? != 0,
                    is_starred: row.get::<_, i64>(3)? != 0,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(out)
    }

    /// Record flags the server reports, without pushing anything back at it.
    pub fn set_flags_from_server(
        &self,
        message_id: i64,
        read: bool,
        starred: bool,
    ) -> Result<(), StoreError> {
        self.conn.execute(
            "UPDATE messages SET is_read = ?1, is_starred = ?2 WHERE id = ?3",
            params![read as i64, starred as i64, message_id],
        )?;
        Ok(())
    }

    /// Thread for a subject inside an account, created on first sight.
    pub fn assign_thread(
        &self,
        account_id: i64,
        subject: &str,
        date: i64,
    ) -> Result<i64, StoreError> {
        let normalized = normalize_subject(subject);
        let existing: Option<i64> = self
            .conn
            .query_row(
                "SELECT id FROM threads WHERE account_id = ?1 AND subject_norm = ?2",
                params![account_id, normalized],
                |row| row.get(0),
            )
            .optional()?;
        let id = match existing {
            Some(id) => {
                self.conn.execute(
                    "UPDATE threads SET last_date = MAX(last_date, ?1) WHERE id = ?2",
                    params![date, id],
                )?;
                id
            }
            None => {
                self.conn.execute(
                    "INSERT INTO threads (account_id, subject_norm, last_date) VALUES (?1, ?2, ?3)",
                    params![account_id, normalized, date],
                )?;
                self.conn.last_insert_rowid()
            }
        };
        Ok(id)
    }

    /// Every cached message of a conversation, newest first.
    pub fn thread_messages(
        &self,
        thread_id: i64,
        limit: i64,
    ) -> Result<Vec<MessageSummary>, StoreError> {
        let sql = format!(
            "{SUMMARY_SELECT} WHERE m.thread_id = ?1 ORDER BY m.date ASC, m.id ASC LIMIT ?2"
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let out = stmt
            .query_map(params![thread_id, limit], row_to_summary)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(out)
    }

    /// Existing message id for an IMAP UID inside a folder, if it is already cached.
    pub fn message_uid(&self, folder_id: i64, uid: i64) -> Result<Option<i64>, StoreError> {
        let id = self
            .conn
            .query_row(
                "SELECT id FROM messages WHERE folder_id = ?1 AND uid = ?2",
                params![folder_id, uid],
                |row| row.get::<_, i64>(0),
            )
            .optional()?;
        Ok(id)
    }

    /// IMAP UID of a cached message, when it has one.
    pub fn message_uid_value(&self, id: i64) -> Result<Option<i64>, StoreError> {
        let uid = self
            .conn
            .query_row(
                "SELECT uid FROM messages WHERE id = ?1",
                params![id],
                |row| row.get::<_, Option<i64>>(0),
            )
            .optional()?;
        Ok(uid.flatten())
    }

    /// Remember the id a server that has no UIDs uses for a cached row (JMAP, Proton).
    pub fn set_message_server_id(&self, id: i64, server_id: &str) -> Result<(), StoreError> {
        self.conn.execute(
            "UPDATE messages SET server_id = ?1 WHERE id = ?2",
            params![server_id, id],
        )?;
        Ok(())
    }

    /// Server id of a cached message, for servers that have no UIDs.
    pub fn message_server_id(&self, id: i64) -> Result<Option<String>, StoreError> {
        let server_id = self
            .conn
            .query_row(
                "SELECT server_id FROM messages WHERE id = ?1",
                params![id],
                |row| row.get::<_, Option<String>>(0),
            )
            .optional()?;
        Ok(server_id.flatten())
    }

    /// Existing message id for a server id inside a folder, if it is already cached.
    pub fn server_message_id_in_folder(
        &self,
        folder_id: i64,
        server_id: &str,
    ) -> Result<Option<i64>, StoreError> {
        let id = self
            .conn
            .query_row(
                "SELECT id FROM messages WHERE folder_id = ?1 AND server_id = ?2",
                params![folder_id, server_id],
                |row| row.get::<_, i64>(0),
            )
            .optional()?;
        Ok(id)
    }

    /// Remember the server-side mailbox name a folder maps onto.
    pub fn set_folder_imap_name(&self, folder_id: i64, imap_name: &str) -> Result<(), StoreError> {
        self.conn.execute(
            "UPDATE folders SET imap_name = ?1 WHERE id = ?2",
            params![imap_name, folder_id],
        )?;
        Ok(())
    }

    /// Server mailbox name for a folder, falling back to the display name plus its UIDVALIDITY.
    pub fn folder_imap_name(&self, folder_id: i64) -> Result<Option<String>, StoreError> {
        let name = self
            .conn
            .query_row(
                "SELECT COALESCE(imap_name, name) FROM folders WHERE id = ?1",
                params![folder_id],
                |row| row.get::<_, String>(0),
            )
            .optional()?;
        Ok(name)
    }

    /// Sync cursor for a folder: `(uidvalidity, uidnext)` as last written by a sync pass.
    pub fn folder_state(&self, folder_id: i64) -> Result<(i64, i64), StoreError> {
        let state = self
            .conn
            .query_row(
                "SELECT COALESCE(uidvalidity, 0), COALESCE(uidnext, 0) FROM folders WHERE id = ?1",
                params![folder_id],
                |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?)),
            )
            .optional()?
            .unwrap_or((0, 0));
        Ok(state)
    }

    /// Drop every cached message in a folder (used when UIDVALIDITY changes underneath us).
    pub fn clear_folder_messages(&self, folder_id: i64) -> Result<(), StoreError> {
        self.conn.execute(
            "DELETE FROM messages WHERE folder_id = ?1",
            params![folder_id],
        )?;
        Ok(())
    }

    /// The folder of an account that plays a given role, if the account has one.
    pub fn folder_by_role(
        &self,
        account_id: i64,
        role: &FolderRole,
    ) -> Result<Option<Folder>, StoreError> {
        Ok(self
            .folders(account_id)?
            .into_iter()
            .find(|folder| folder.role == *role))
    }

    /// Timestamp of the last completed sync pass for a folder.
    pub fn set_folder_last_sync(&self, folder_id: i64, at: i64) -> Result<(), StoreError> {
        self.conn.execute(
            "UPDATE folders SET last_sync = ?1 WHERE id = ?2",
            params![at, folder_id],
        )?;
        Ok(())
    }

    /// Remember the sync state of a folder after a successful SELECT.
    pub fn set_folder_state(
        &self,
        folder_id: i64,
        uidvalidity: i64,
        uidnext: i64,
    ) -> Result<(), StoreError> {
        self.conn.execute(
            "UPDATE folders SET uidvalidity = ?1, uidnext = ?2 WHERE id = ?3",
            params![uidvalidity, uidnext, folder_id],
        )?;
        Ok(())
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

    pub fn account(&self, id: i64) -> Result<Option<Account>, StoreError> {
        Ok(self
            .accounts()?
            .into_iter()
            .find(|account| account.id == id))
    }

    /// Create or update a draft message in the account's Drafts folder.
    pub fn save_draft(&self, input: &DraftInput) -> Result<MessageSummary, StoreError> {
        let drafts = self.ensure_folder(input.account_id, "Drafts", &FolderRole::Drafts)?;
        let owner = self.account(input.account_id)?;
        let from_name = owner
            .as_ref()
            .map(|account| account.display_name.clone())
            .filter(|name| !name.is_empty());
        let from_email = owner.as_ref().map(|account| account.email.clone());
        let now = now_ts();
        let snippet: String = input.body.split_whitespace().collect::<Vec<_>>().join(" ");
        let snippet = snippet.chars().take(160).collect::<String>();
        let to_json = serde_json::to_string(&input.to)?;
        let cc_json = serde_json::to_string(&input.cc)?;

        let id = match input.id {
            Some(id) => {
                self.conn.execute(
                    "UPDATE messages SET folder_id = ?1, to_addrs = ?2, cc_addrs = ?3, subject = ?4,
                            snippet = ?5, body_text = ?6, date = ?7, is_read = 1,
                            from_name = ?9, from_email = ?10
                     WHERE id = ?8",
                    params![
                        drafts.id,
                        to_json,
                        cc_json,
                        input.subject,
                        snippet,
                        input.body,
                        now,
                        id,
                        from_name,
                        from_email
                    ],
                )?;
                id
            }
            None => {
                self.conn.execute(
                    "INSERT INTO messages (account_id, folder_id, from_name, from_email, to_addrs,
                            cc_addrs, subject, snippet, body_text, date, is_read, is_starred,
                            has_attachments)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, 1, 0, 0)",
                    params![
                        input.account_id,
                        drafts.id,
                        from_name,
                        from_email,
                        to_json,
                        cc_json,
                        input.subject,
                        snippet,
                        input.body,
                        now
                    ],
                )?;
                self.conn.last_insert_rowid()
            }
        };
        self.message_summary(id)?
            .ok_or_else(|| StoreError::Sqlite(rusqlite::Error::QueryReturnedNoRows))
    }

    pub fn message_summary(&self, id: i64) -> Result<Option<MessageSummary>, StoreError> {
        let sql = format!("{SUMMARY_SELECT} WHERE m.id = ?1");
        let mut stmt = self.conn.prepare(&sql)?;
        let row = stmt
            .query_map(params![id], row_to_summary)?
            .next()
            .transpose()?;
        Ok(row)
    }

    pub fn delete_message(&self, id: i64) -> Result<(), StoreError> {
        self.conn
            .execute("DELETE FROM messages WHERE id = ?1", params![id])?;
        Ok(())
    }

    /// Move a message into the account folder with the given role, creating it when missing.
    pub fn move_message(&self, id: i64, role: &FolderRole) -> Result<(), StoreError> {
        if matches!(role, FolderRole::Custom) {
            return Ok(());
        }
        let summary = self
            .message_summary(id)?
            .ok_or_else(|| StoreError::Sqlite(rusqlite::Error::QueryReturnedNoRows))?;
        let folder = self.ensure_folder(summary.account_id, folder_role_label(role), role)?;
        self.conn.execute(
            "UPDATE messages SET folder_id = ?1 WHERE id = ?2",
            params![folder.id, id],
        )?;
        Ok(())
    }

    /// Find a folder by role, creating it when the account does not have one yet.
    pub fn ensure_folder(
        &self,
        account_id: i64,
        name: &str,
        role: &FolderRole,
    ) -> Result<Folder, StoreError> {
        if let Some(existing) = self
            .folders(account_id)?
            .into_iter()
            .find(|folder| folder.role == *role)
        {
            return Ok(existing);
        }
        self.add_folder(account_id, name, role)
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

fn folder_role_label(role: &FolderRole) -> &'static str {
    match role {
        FolderRole::Inbox => "Inbox",
        FolderRole::Sent => "Sent",
        FolderRole::Drafts => "Drafts",
        FolderRole::Archive => "Archive",
        FolderRole::Trash => "Trash",
        FolderRole::Spam => "Spam",
        FolderRole::Custom => "Other",
    }
}

fn sanitize_roles(roles: Option<Vec<String>>) -> Vec<String> {
    const KNOWN: [&str; 7] = [
        "inbox", "sent", "drafts", "archive", "trash", "spam", "custom",
    ];
    let mut out: Vec<String> = roles
        .unwrap_or_else(|| vec!["inbox".to_string(), "archive".to_string()])
        .into_iter()
        .filter(|role| KNOWN.contains(&role.as_str()))
        .collect();
    if out.is_empty() {
        out.push("inbox".to_string());
    }
    out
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

/// Thread key for a subject: reply and forward prefixes stripped, case folded.
fn normalize_subject(subject: &str) -> String {
    let mut rest = subject.trim();
    loop {
        let lower = rest.to_lowercase();
        let prefix = ["re:", "fwd:", "fw:", "aw:", "sv:", "antw:"]
            .iter()
            .find(|prefix| lower.starts_with(**prefix));
        match prefix {
            Some(prefix) => rest = rest[prefix.len()..].trim_start(),
            None => break,
        }
    }
    rest.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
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
    use trpn_core::{CalendarEventInput, ContactInput};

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
                calendar_invite: None,
            })
            .unwrap()
    }

    #[test]
    fn accounts_folders_and_messages_roundtrip() {
        let store = Store::open_in_memory().unwrap();
        let account = store
            .add_account(
                "mara@example.com",
                "Mara",
                "custom",
                &AccountKind::Imap,
                Some("#e07a3a"),
            )
            .unwrap();
        assert_eq!(account.provider, "custom");
        assert!(!account.has_password);
        store
            .set_account_servers(
                account.id,
                Some("imap.example.com"),
                Some(993),
                Some("smtp.example.com"),
                Some(465),
                Some("mara@example.com"),
            )
            .unwrap();
        let stored = store.account(account.id).unwrap().unwrap();
        assert_eq!(stored.imap_host.as_deref(), Some("imap.example.com"));
        assert_eq!(stored.imap_port, Some(993));
        assert_eq!(stored.smtp_port, Some(465));
        assert_eq!(stored.username.as_deref(), Some("mara@example.com"));
        let folder = store
            .add_folder(account.id, "Inbox", &FolderRole::Inbox)
            .unwrap();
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
            .add_account(
                "mara@example.com",
                "Mara",
                "custom",
                &AccountKind::Imap,
                None,
            )
            .unwrap();
        let folder = store
            .add_folder(account.id, "Inbox", &FolderRole::Inbox)
            .unwrap();
        let id = seed_message(&store, folder.id);
        store.set_starred(id, false).unwrap();

        let hits = store.search_messages("invoice", "date").unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].id, id);
        assert!(store
            .search_messages("nonexistentterm", "date")
            .unwrap()
            .is_empty());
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
            .add_account(
                "two@proton.me",
                "Two",
                "proton",
                &AccountKind::ProtonApi,
                None,
            )
            .unwrap();
        let first_inbox = store
            .add_folder(first.id, "Inbox", &FolderRole::Inbox)
            .unwrap();
        let first_sent = store
            .add_folder(first.id, "Sent", &FolderRole::Sent)
            .unwrap();
        let second_inbox = store
            .add_folder(second.id, "Inbox", &FolderRole::Inbox)
            .unwrap();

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
            calendar_invite: None,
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

        let all = store.unified_messages(None, None, "date", 50).unwrap();
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].subject, "Newer message");
        assert_eq!(all[0].account_email, "two@proton.me");
        assert_eq!(all[1].account_email, "one@example.com");

        let by_sender = store.unified_messages(None, None, "sender", 50).unwrap();
        assert_eq!(by_sender[0].from_name.as_deref(), Some("Ada"));

        let only_first = store
            .unified_messages(Some(first.id), None, "date", 50)
            .unwrap();
        assert_eq!(only_first.len(), 1);
        assert_eq!(only_first[0].subject, "Older message");

        store.delete_account(second.id).unwrap();
        assert_eq!(
            store
                .unified_messages(None, None, "date", 50)
                .unwrap()
                .len(),
            1
        );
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
    fn folder_imap_names_round_trip() {
        let store = Store::open_in_memory().unwrap();
        let account = store
            .add_account(
                "mara@example.com",
                "Mara",
                "custom",
                &AccountKind::Imap,
                None,
            )
            .unwrap();
        let folder = store
            .add_folder(account.id, "Archive", &FolderRole::Archive)
            .unwrap();
        assert_eq!(
            store.folder_imap_name(folder.id).unwrap().as_deref(),
            Some("Archive")
        );
        store
            .set_folder_imap_name(folder.id, "[Gmail]/All Mail")
            .unwrap();
        assert_eq!(
            store.folder_imap_name(folder.id).unwrap().as_deref(),
            Some("[Gmail]/All Mail")
        );
    }

    #[test]
    fn messages_move_between_role_folders() {
        let store = Store::open_in_memory().unwrap();
        let account = store
            .add_account(
                "mara@example.com",
                "Mara",
                "custom",
                &AccountKind::Imap,
                None,
            )
            .unwrap();
        let inbox = store
            .add_folder(account.id, "Inbox", &FolderRole::Inbox)
            .unwrap();
        let id = seed_message(&store, inbox.id);

        store.move_message(id, &FolderRole::Archive).unwrap();
        let archived = store.message_summary(id).unwrap().unwrap();
        assert_eq!(archived.folder_name, "Archive");
        assert!(store.messages(inbox.id, "date").unwrap().is_empty());

        store.move_message(id, &FolderRole::Trash).unwrap();
        assert_eq!(
            store.message_summary(id).unwrap().unwrap().folder_name,
            "Trash"
        );

        store.move_message(id, &FolderRole::Inbox).unwrap();
        assert_eq!(store.messages(inbox.id, "date").unwrap().len(), 1);
    }

    #[test]
    fn drafts_roundtrip_through_the_drafts_folder() {
        let store = Store::open_in_memory().unwrap();
        let account = store
            .add_account(
                "mara@example.com",
                "Mara",
                "custom",
                &AccountKind::Imap,
                None,
            )
            .unwrap();

        let created = store
            .save_draft(&DraftInput {
                id: None,
                account_id: account.id,
                to: vec!["aria@example.com".to_string()],
                cc: Vec::new(),
                subject: "Weekend plan".to_string(),
                body: "Book the train tickets first.".to_string(),
            })
            .unwrap();
        assert_eq!(created.subject, "Weekend plan");
        assert_eq!(created.folder_name, "Drafts");
        assert_eq!(created.from_email.as_deref(), Some("mara@example.com"));
        assert_eq!(created.snippet, "Book the train tickets first.");

        let folders = store.folders(account.id).unwrap();
        assert_eq!(folders.len(), 1);
        assert_eq!(folders[0].role, FolderRole::Drafts);

        let updated = store
            .save_draft(&DraftInput {
                id: Some(created.id),
                account_id: account.id,
                to: vec!["aria@example.com".to_string()],
                cc: vec!["nadia@example.com".to_string()],
                subject: "Weekend plan v2".to_string(),
                body: "Book the tickets and the hotel.".to_string(),
            })
            .unwrap();
        assert_eq!(updated.id, created.id);
        assert_eq!(updated.subject, "Weekend plan v2");
        assert_eq!(store.messages(folders[0].id, "date").unwrap().len(), 1);

        let body = store.message(created.id).unwrap().unwrap();
        assert_eq!(body.cc, vec!["nadia@example.com".to_string()]);

        store.delete_message(created.id).unwrap();
        assert!(store.messages(folders[0].id, "date").unwrap().is_empty());
    }

    #[test]
    fn unified_folders_aggregate_by_role_across_accounts() {
        let store = Store::open_in_memory().unwrap();
        let first = store
            .add_account("one@example.com", "One", "custom", &AccountKind::Imap, None)
            .unwrap();
        let second = store
            .add_account("two@example.com", "Two", "custom", &AccountKind::Imap, None)
            .unwrap();
        let inbox_a = store
            .add_folder(first.id, "Inbox", &FolderRole::Inbox)
            .unwrap();
        let inbox_b = store
            .add_folder(second.id, "Inbox", &FolderRole::Inbox)
            .unwrap();
        let spam = store
            .add_folder(first.id, "Spam", &FolderRole::Spam)
            .unwrap();

        for (index, folder_id) in [inbox_a.id, inbox_b.id, spam.id].iter().enumerate() {
            let message = NewMessage {
                account_id: first.id,
                folder_id: *folder_id,
                thread_id: None,
                uid: Some(index as i64),
                from_name: Some("Sender"),
                from_email: Some("sender@example.com"),
                to: &["one@example.com"],
                subject: "Message",
                snippet: "body",
                body_text: Some("body"),
                body_html: None,
                date: 1_700_000_000 + index as i64,
                is_read: false,
                is_starred: false,
                has_attachments: false,
                calendar_invite: None,
            };
            store.insert_message(&message).unwrap();
        }

        let folders = store.unified_folders().unwrap();
        assert_eq!(folders.len(), 2);
        assert_eq!(folders[0].role, FolderRole::Inbox);
        assert_eq!(folders[0].name, "Inbox");
        assert_eq!(folders[0].unread, 2);
        assert_eq!(folders[0].total, 2);
        assert!(folders[0].id < 0);
        assert_eq!(folders[1].role, FolderRole::Spam);

        let spam_only = store
            .unified_messages(None, Some(vec!["spam".to_string()]), "date", 50)
            .unwrap();
        assert_eq!(spam_only.len(), 1);
        assert_eq!(spam_only[0].folder_name, "Spam");

        // Unknown roles are ignored instead of reaching SQL.
        let fallback = store
            .unified_messages(
                None,
                Some(vec!["'; DROP TABLE messages; --".to_string()]),
                "date",
                50,
            )
            .unwrap();
        assert_eq!(fallback.len(), 2);
        assert_eq!(store.messages(inbox_a.id, "date").unwrap().len(), 1);
    }

    fn event_input(calendar_id: i64, summary: &str) -> CalendarEventInput {
        CalendarEventInput {
            id: None,
            calendar_id,
            uid: None,
            summary: summary.to_string(),
            location: None,
            description: None,
            starts_at: 1_700_000_000,
            ends_at: 1_700_003_600,
            all_day: false,
            rrule: None,
            reminder_minutes: None,
        }
    }

    #[test]
    fn calendar_events_roundtrip() {
        let store = Store::open_in_memory().unwrap();
        let calendar = store.add_calendar("Work", "#e07a3a", "local").unwrap();
        let event = store
            .save_event(&CalendarEventInput {
                uid: Some("design-review@trpn.mail".to_string()),
                location: Some("Room 2".to_string()),
                description: Some("Colours, typography, spacing".to_string()),
                reminder_minutes: Some(15),
                ..event_input(calendar.id, "Design review")
            })
            .unwrap();
        let events = store.events().unwrap();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].id, event.id);
        assert_eq!(events[0].reminder_minutes, Some(15));
        assert_eq!(
            store
                .events_between(1_699_999_000, 1_700_000_000)
                .unwrap()
                .len(),
            1
        );
        assert!(store
            .events_between(1_700_100_000, 1_700_200_000)
            .unwrap()
            .is_empty());

        // An update keeps the row and the UID.
        let updated = store
            .save_event(&CalendarEventInput {
                id: Some(event.id),
                summary: "Design review (moved)".to_string(),
                starts_at: 1_700_003_600,
                ends_at: 1_700_007_200,
                ..event_input(calendar.id, "")
            })
            .unwrap();
        assert_eq!(updated.id, event.id);
        assert_eq!(store.events().unwrap().len(), 1);

        assert!(store.save_event(&event_input(calendar.id, "   ")).is_err());

        store.delete_event(event.id).unwrap();
        assert!(store.events().unwrap().is_empty());
    }

    #[test]
    fn caldav_events_upsert_on_href_and_uid() {
        let store = Store::open_in_memory().unwrap();
        let calendar = store.add_calendar("Work", "#3b82f6", "local").unwrap();
        let input = CalendarEventInput {
            uid: Some("standup@trpn.mail".to_string()),
            rrule: Some("FREQ=DAILY".to_string()),
            ..event_input(calendar.id, "Standup")
        };
        let href = "https://dav.example.com/cal/standup.ics";
        let id = store
            .upsert_dav_event(
                calendar.id,
                href,
                Some("\"v1\""),
                &input,
                Some("BEGIN:VEVENT"),
            )
            .unwrap();

        // The same href pulled again updates in place instead of duplicating.
        let again = store
            .upsert_dav_event(
                calendar.id,
                href,
                Some("\"v2\""),
                &CalendarEventInput {
                    summary: "Standup (renamed)".to_string(),
                    ..input.clone()
                },
                Some("BEGIN:VEVENT"),
            )
            .unwrap();
        assert_eq!(again, id);
        assert_eq!(store.events().unwrap().len(), 1);
        assert_eq!(store.events().unwrap()[0].summary, "Standup (renamed)");

        let stored = store.stored_event(id).unwrap().unwrap();
        assert_eq!(stored.href.as_deref(), Some(href));
        assert_eq!(stored.etag.as_deref(), Some("\"v2\""));

        // A moved event is matched by UID even when its href changed.
        store
            .upsert_dav_event(
                calendar.id,
                "https://dav.example.com/cal/standup-2.ics",
                None,
                &input,
                None,
            )
            .unwrap();
        assert_eq!(store.events().unwrap().len(), 1);

        let stale = store
            .stale_event_ids(
                calendar.id,
                &["https://dav.example.com/cal/other.ics".to_string()],
            )
            .unwrap();
        assert_eq!(stale, vec![id]);
    }

    fn contact_input(name: &str, email: &str) -> ContactInput {
        ContactInput {
            id: None,
            uid: None,
            name: name.to_string(),
            email: email.to_string(),
            organization: None,
            notes: None,
        }
    }

    #[test]
    fn carddav_contacts_upsert_on_href_and_uid() {
        let store = Store::open_in_memory().unwrap();
        let account = store
            .add_account(
                "mara@example.com",
                "Mara",
                "custom",
                &AccountKind::Imap,
                None,
            )
            .unwrap();
        let input = ContactInput {
            uid: Some("solveig@example.com".to_string()),
            organization: Some("Nordlys Studio".to_string()),
            ..contact_input("Solveig Berg", "Solveig@Example.com")
        };
        let href = "https://dav.example.com/books/default/solveig.vcf";
        let id = store
            .upsert_dav_contact(account.id, href, Some("\"v1\""), &input)
            .unwrap();

        // The same href pulled again updates in place instead of duplicating.
        let again = store
            .upsert_dav_contact(
                account.id,
                href,
                Some("\"v2\""),
                &ContactInput {
                    name: "Solveig Bergstrom".to_string(),
                    ..input.clone()
                },
            )
            .unwrap();
        assert_eq!(again, id);
        assert_eq!(store.contacts().unwrap().len(), 1);
        assert_eq!(store.contacts().unwrap()[0].name, "Solveig Bergstrom");
        assert_eq!(store.contacts().unwrap()[0].email, "solveig@example.com");

        let stored = store.stored_contact(id).unwrap().unwrap();
        assert_eq!(stored.account_id, Some(account.id));
        assert_eq!(stored.uid.as_deref(), Some("solveig@example.com"));
        assert_eq!(stored.href.as_deref(), Some(href));
        assert_eq!(stored.etag.as_deref(), Some("\"v2\""));
        assert_eq!(store.dav_contacts(account.id).unwrap().len(), 1);

        // A card the server moved is matched by UID even when its href changed.
        store
            .upsert_dav_contact(
                account.id,
                "https://dav.example.com/books/default/solveig-2.vcf",
                None,
                &input,
            )
            .unwrap();
        assert_eq!(store.contacts().unwrap().len(), 1);
        assert_eq!(
            store.stored_contact(id).unwrap().unwrap().href.as_deref(),
            Some("https://dav.example.com/books/default/solveig-2.vcf")
        );

        let stale = store
            .stale_contact_ids(
                account.id,
                &["https://dav.example.com/books/default/other.vcf".to_string()],
            )
            .unwrap();
        assert_eq!(stale, vec![id]);
    }

    #[test]
    fn carddav_contacts_reject_a_malformed_address() {
        let store = Store::open_in_memory().unwrap();
        let account = store
            .add_account(
                "mara@example.com",
                "Mara",
                "custom",
                &AccountKind::Imap,
                None,
            )
            .unwrap();
        let outcome = store.upsert_dav_contact(
            account.id,
            "https://dav.example.com/books/default/nobody.vcf",
            None,
            &contact_input("Nobody", "not-an-address"),
        );
        assert!(matches!(outcome, Err(StoreError::Invalid(_))));
        assert!(store.contacts().unwrap().is_empty());
    }

    #[test]
    fn carddav_address_books_upsert_on_url() {
        let store = Store::open_in_memory().unwrap();
        let account = store
            .add_account(
                "mara@example.com",
                "Mara",
                "custom",
                &AccountKind::Imap,
                None,
            )
            .unwrap();
        let book = store
            .add_address_book(
                Some(account.id),
                "Contacts",
                "https://dav.example.com/books/default/",
                Some("mara@example.com"),
            )
            .unwrap();
        let again = store
            .add_address_book(
                Some(account.id),
                "Personal",
                "https://dav.example.com/books/default/",
                Some("mara@example.com"),
            )
            .unwrap();
        assert_eq!(again.id, book.id);
        assert_eq!(store.address_book_sources().unwrap().len(), 1);
        assert_eq!(
            store.address_book_source(account.id).unwrap().unwrap().name,
            "Personal"
        );
        store.remove_address_books(account.id).unwrap();
        assert!(store.address_book_sources().unwrap().is_empty());
    }
}
