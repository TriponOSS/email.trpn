use rusqlite::{params, OptionalExtension};

use trpn_core::Setting;

use crate::{Store, StoreError};

/// One queued outgoing message waiting for a delivery attempt.
pub struct OutboxItem {
    pub id: i64,
    pub account_id: i64,
    pub raw_mime: Vec<u8>,
    pub attempts: i64,
}

impl Store {
    pub fn settings(&self) -> Result<Vec<Setting>, StoreError> {
        let mut stmt = self
            .conn
            .prepare("SELECT key, value FROM settings ORDER BY key")?;
        let out = stmt
            .query_map([], |row| {
                Ok(Setting {
                    key: row.get(0)?,
                    value: row.get(1)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(out)
    }

    pub fn setting(&self, key: &str) -> Result<Option<String>, StoreError> {
        let value = self
            .conn
            .query_row(
                "SELECT value FROM settings WHERE key = ?1",
                params![key],
                |row| row.get::<_, String>(0),
            )
            .optional()?;
        Ok(value)
    }

    pub fn set_setting(&self, key: &str, value: &str) -> Result<(), StoreError> {
        self.conn.execute(
            "INSERT INTO settings (key, value, updated_at) VALUES (?1, ?2, ?3)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
            params![key, value, crate::now_ts()],
        )?;
        Ok(())
    }

    /// Queue a message for delivery. `scheduled_at` is a unix timestamp (0 for "now").
    pub fn queue_outbox(
        &self,
        account_id: i64,
        raw: &[u8],
        scheduled_at: i64,
    ) -> Result<i64, StoreError> {
        self.conn.execute(
            "INSERT INTO outbox (account_id, raw_mime, status, scheduled_at, created_at)
             VALUES (?1, ?2, 'queued', ?3, ?4)",
            params![account_id, raw, scheduled_at, crate::now_ts()],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    /// Queued messages whose next attempt is due, oldest first.
    pub fn due_outbox(&self, now: i64, limit: i64) -> Result<Vec<OutboxItem>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, account_id, raw_mime, attempts FROM outbox
             WHERE status = 'queued' AND COALESCE(scheduled_at, 0) <= ?1
             ORDER BY created_at, id LIMIT ?2",
        )?;
        let out = stmt
            .query_map(params![now, limit], |row| {
                Ok(OutboxItem {
                    id: row.get(0)?,
                    account_id: row.get(1)?,
                    raw_mime: row.get(2)?,
                    attempts: row.get(3)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(out)
    }

    /// Record a failed attempt and back off, or mark the message sent when `error` is `None`.
    pub fn record_outbox_attempt(
        &self,
        id: i64,
        error: Option<&str>,
        next_attempt: i64,
    ) -> Result<(), StoreError> {
        match error {
            Some(error) => {
                self.conn.execute(
                    "UPDATE outbox SET attempts = attempts + 1, last_attempt = ?1, error = ?2,
                            scheduled_at = ?3
                     WHERE id = ?4",
                    params![crate::now_ts(), error, next_attempt, id],
                )?;
            }
            None => {
                self.conn
                    .execute("DELETE FROM outbox WHERE id = ?1", params![id])?;
            }
        }
        Ok(())
    }

    /// Messages still waiting to be delivered.
    pub fn pending_outbox(&self) -> Result<i64, StoreError> {
        let count = self.conn.query_row(
            "SELECT COUNT(*) FROM outbox WHERE status = 'queued'",
            [],
            |row| row.get::<_, i64>(0),
        )?;
        Ok(count)
    }
}
