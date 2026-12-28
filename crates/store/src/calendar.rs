use rusqlite::{params, OptionalExtension};

use trpn_core::{CalendarEvent, CalendarEventInput, CalendarInfo, CalendarSource};

use crate::{Store, StoreError};

const EVENT_SELECT: &str = "SELECT id, calendar_id, summary, starts_at, ends_at, all_day, location, description, reminder_minutes, uid, rrule FROM events";

/// Fields a CalDAV write needs for one stored event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredEvent {
    pub id: i64,
    pub calendar_id: i64,
    pub uid: Option<String>,
    pub href: Option<String>,
    pub etag: Option<String>,
    pub raw_ics: Option<String>,
}

fn row_to_event(row: &rusqlite::Row<'_>) -> rusqlite::Result<CalendarEvent> {
    Ok(CalendarEvent {
        id: row.get(0)?,
        calendar_id: row.get(1)?,
        summary: row.get(2)?,
        starts_at: row.get(3)?,
        ends_at: row.get(4)?,
        all_day: row.get::<_, i64>(5)? != 0,
        location: row.get(6)?,
        description: row.get(7)?,
        reminder_minutes: row.get(8)?,
        uid: row.get(9)?,
        rrule: row.get(10)?,
    })
}

impl Store {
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

    /// Every calendar with its CalDAV connection details, when it has any.
    pub fn calendar_sources(&self) -> Result<Vec<CalendarSource>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, account_id, name, color, url, username, sync_token FROM calendars ORDER BY id",
        )?;
        let out = stmt
            .query_map([], |row| {
                Ok(CalendarSource {
                    id: row.get(0)?,
                    account_id: row.get(1)?,
                    name: row.get(2)?,
                    color: row.get(3)?,
                    url: row.get(4)?,
                    username: row.get(5)?,
                    sync_token: row.get(6)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(out)
    }

    pub fn calendar_source(&self, id: i64) -> Result<Option<CalendarSource>, StoreError> {
        Ok(self
            .calendar_sources()?
            .into_iter()
            .find(|calendar| calendar.id == id))
    }

    /// Register a CalDAV collection discovered on a server.
    pub fn add_calendar_source(
        &self,
        account_id: Option<i64>,
        name: &str,
        color: &str,
        url: &str,
        username: Option<&str>,
    ) -> Result<CalendarInfo, StoreError> {
        if let Some(existing) = self
            .calendar_sources()?
            .into_iter()
            .find(|calendar| calendar.url.as_deref() == Some(url))
        {
            self.conn.execute(
                "UPDATE calendars SET name = ?1, color = ?2, account_id = ?3, username = ?4 WHERE id = ?5",
                params![name, color, account_id, username, existing.id],
            )?;
            return Ok(CalendarInfo {
                id: existing.id,
                name: name.to_string(),
                color: color.to_string(),
                source: "caldav".to_string(),
            });
        }
        self.conn.execute(
            "INSERT INTO calendars (name, color, source, account_id, url, username)
             VALUES (?1, ?2, 'caldav', ?3, ?4, ?5)",
            params![name, color, account_id, url, username],
        )?;
        Ok(CalendarInfo {
            id: self.conn.last_insert_rowid(),
            name: name.to_string(),
            color: color.to_string(),
            source: "caldav".to_string(),
        })
    }

    /// Remember the collection's sync token after a successful pull.
    pub fn set_calendar_token(&self, id: i64, token: &str) -> Result<(), StoreError> {
        self.conn.execute(
            "UPDATE calendars SET sync_token = ?1 WHERE id = ?2",
            params![token, id],
        )?;
        Ok(())
    }

    pub fn remove_calendar(&self, id: i64) -> Result<(), StoreError> {
        self.conn
            .execute("DELETE FROM calendars WHERE id = ?1", params![id])?;
        Ok(())
    }

    pub fn events(&self) -> Result<Vec<CalendarEvent>, StoreError> {
        let mut stmt = self
            .conn
            .prepare(&format!("{EVENT_SELECT} ORDER BY starts_at, id"))?;
        let out = stmt
            .query_map([], row_to_event)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(out)
    }

    /// Events overlapping a window, used by the month grid and the agenda.
    pub fn events_between(&self, start: i64, end: i64) -> Result<Vec<CalendarEvent>, StoreError> {
        let mut stmt = self.conn.prepare(&format!(
            "{EVENT_SELECT} WHERE ends_at >= ?1 AND starts_at <= ?2 ORDER BY starts_at, id"
        ))?;
        let out = stmt
            .query_map(params![start, end], row_to_event)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(out)
    }

    pub fn calendar_events(&self, calendar_id: i64) -> Result<Vec<CalendarEvent>, StoreError> {
        let mut stmt = self.conn.prepare(&format!(
            "{EVENT_SELECT} WHERE calendar_id = ?1 ORDER BY starts_at, id"
        ))?;
        let out = stmt
            .query_map(params![calendar_id], row_to_event)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(out)
    }

    pub fn event(&self, id: i64) -> Result<Option<CalendarEvent>, StoreError> {
        let mut stmt = self
            .conn
            .prepare(&format!("{EVENT_SELECT} WHERE id = ?1"))?;
        let event = stmt
            .query_map(params![id], row_to_event)?
            .next()
            .transpose()?;
        Ok(event)
    }

    /// Create or update an event from the app, keeping its iCalendar UID stable.
    pub fn save_event(&self, input: &CalendarEventInput) -> Result<CalendarEvent, StoreError> {
        let summary = input.summary.trim();
        if summary.is_empty() {
            return Err(StoreError::Invalid("an event needs a title".to_string()));
        }
        if input.ends_at < input.starts_at {
            return Err(StoreError::Invalid(
                "an event cannot end before it starts".to_string(),
            ));
        }
        let uid = input.uid.clone().filter(|uid| !uid.is_empty());
        let id = match input.id {
            Some(id) => {
                self.conn.execute(
                    "UPDATE events SET calendar_id = ?1, summary = ?2, starts_at = ?3, ends_at = ?4,
                            all_day = ?5, location = ?6, description = ?7, reminder_minutes = ?8,
                            uid = ?9, rrule = ?10
                     WHERE id = ?11",
                    params![
                        input.calendar_id,
                        summary,
                        input.starts_at,
                        input.ends_at,
                        input.all_day as i64,
                        input.location,
                        input.description,
                        input.reminder_minutes,
                        uid,
                        input.rrule,
                        id
                    ],
                )?;
                id
            }
            None => {
                self.conn.execute(
                    "INSERT INTO events (calendar_id, uid, summary, starts_at, ends_at, all_day,
                            location, description, reminder_minutes, rrule)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                    params![
                        input.calendar_id,
                        uid,
                        summary,
                        input.starts_at,
                        input.ends_at,
                        input.all_day as i64,
                        input.location,
                        input.description,
                        input.reminder_minutes,
                        input.rrule
                    ],
                )?;
                self.conn.last_insert_rowid()
            }
        };
        self.event(id)?
            .ok_or_else(|| StoreError::Invalid(format!("no event with id {id}")))
    }

    pub fn delete_event(&self, id: i64) -> Result<(), StoreError> {
        self.conn
            .execute("DELETE FROM events WHERE id = ?1", params![id])?;
        Ok(())
    }

    pub fn stored_event(&self, id: i64) -> Result<Option<StoredEvent>, StoreError> {
        let event = self
            .conn
            .query_row(
                "SELECT id, calendar_id, uid, dav_href, dav_etag, raw_ics FROM events WHERE id = ?1",
                params![id],
                |row| {
                    Ok(StoredEvent {
                        id: row.get(0)?,
                        calendar_id: row.get(1)?,
                        uid: row.get(2)?,
                        href: row.get(3)?,
                        etag: row.get(4)?,
                        raw_ics: row.get(5)?,
                    })
                },
            )
            .optional()?;
        Ok(event)
    }

    /// Remember where a server stores an event, so later writes can address it.
    pub fn set_event_href(
        &self,
        id: i64,
        href: &str,
        etag: Option<&str>,
    ) -> Result<(), StoreError> {
        self.conn.execute(
            "UPDATE events SET dav_href = ?1, dav_etag = COALESCE(?2, dav_etag) WHERE id = ?3",
            params![href, etag, id],
        )?;
        Ok(())
    }

    /// Insert or update one event pulled from a CalDAV collection, matched on its href or UID.
    pub fn upsert_dav_event(
        &self,
        calendar_id: i64,
        href: &str,
        etag: Option<&str>,
        input: &CalendarEventInput,
        raw_ics: Option<&str>,
    ) -> Result<i64, StoreError> {
        let existing: Option<i64> = self
            .conn
            .query_row(
                "SELECT id FROM events WHERE calendar_id = ?1 AND (dav_href = ?2 OR (uid IS NOT NULL AND uid = ?3)) LIMIT 1",
                params![calendar_id, href, input.uid],
                |row| row.get(0),
            )
            .optional()?;
        let id = self
            .save_event(&CalendarEventInput {
                id: existing,
                ..input.clone()
            })?
            .id;
        self.conn.execute(
            "UPDATE events SET dav_href = ?1, dav_etag = ?2, raw_ics = ?3, calendar_id = ?4 WHERE id = ?5",
            params![href, etag, raw_ics, calendar_id, id],
        )?;
        Ok(id)
    }

    /// Events of a calendar the server no longer reports.
    pub fn stale_event_ids(
        &self,
        calendar_id: i64,
        live_hrefs: &[String],
    ) -> Result<Vec<i64>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, dav_href FROM events WHERE calendar_id = ?1 AND dav_href IS NOT NULL",
        )?;
        let rows = stmt.query_map(params![calendar_id], |row| {
            Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
        })?;
        let mut stale = Vec::new();
        for row in rows {
            let (id, href) = row?;
            if !live_hrefs.contains(&href) {
                stale.push(id);
            }
        }
        Ok(stale)
    }

    /// The `text/calendar` invitation a message carries, when it has one.
    pub fn message_invite(&self, message_id: i64) -> Result<Option<String>, StoreError> {
        let invite = self
            .conn
            .query_row(
                "SELECT calendar_invite FROM messages WHERE id = ?1",
                params![message_id],
                |row| row.get::<_, Option<String>>(0),
            )
            .optional()?;
        Ok(invite.flatten())
    }
}
