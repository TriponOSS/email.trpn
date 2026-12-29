//! Tags: coloured labels a message can carry, and the filter that lists one tag's messages.

use rusqlite::params;

use trpn_core::{MessageSummary, Tag, TagInput, TaggedMessage};

use crate::{row_to_summary, Store, StoreError, SUMMARY_SELECT};

const TAG_SELECT: &str = "SELECT id, name, color FROM tags";

fn row_to_tag(row: &rusqlite::Row<'_>) -> rusqlite::Result<Tag> {
    Ok(Tag {
        id: row.get(0)?,
        name: row.get(1)?,
        color: row.get(2)?,
    })
}

impl Store {
    /// Every tag, in the order they were created.
    pub fn tags(&self) -> Result<Vec<Tag>, StoreError> {
        let mut stmt = self
            .conn
            .prepare(&format!("{TAG_SELECT} ORDER BY name COLLATE NOCASE"))?;
        let out = stmt
            .query_map([], row_to_tag)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(out)
    }

    pub fn tag(&self, id: i64) -> Result<Option<Tag>, StoreError> {
        let mut stmt = self.conn.prepare(&format!("{TAG_SELECT} WHERE id = ?1"))?;
        let mut rows = stmt.query_map(params![id], row_to_tag)?;
        match rows.next() {
            Some(tag) => Ok(Some(tag?)),
            None => Ok(None),
        }
    }

    /// Create a tag, or update the tag with the id given in the input.
    pub fn save_tag(&self, input: &TagInput) -> Result<Tag, StoreError> {
        let name = input.name.trim();
        if name.is_empty() {
            return Err(StoreError::Invalid("a tag needs a name".to_string()));
        }
        let color = input.color.trim();
        let color = if color.is_empty() { "#3b82f6" } else { color };
        match input.id {
            Some(id) => {
                self.conn.execute(
                    "UPDATE tags SET name = ?1, color = ?2 WHERE id = ?3",
                    params![name, color, id],
                )?;
                self.tag(id)?
                    .ok_or_else(|| StoreError::Invalid(format!("unknown tag {id}")))
            }
            None => {
                self.conn.execute(
                    "INSERT INTO tags (name, color) VALUES (?1, ?2)
                     ON CONFLICT(name) DO UPDATE SET color = excluded.color",
                    params![name, color],
                )?;
                let id: i64 = self.conn.query_row(
                    "SELECT id FROM tags WHERE name = ?1",
                    params![name],
                    |row| row.get(0),
                )?;
                self.tag(id)?
                    .ok_or_else(|| StoreError::Invalid("the tag could not be saved".to_string()))
            }
        }
    }

    pub fn delete_tag(&self, id: i64) -> Result<(), StoreError> {
        self.conn
            .execute("DELETE FROM tags WHERE id = ?1", params![id])?;
        Ok(())
    }

    /// The tags one message carries.
    pub fn message_tags(&self, message_id: i64) -> Result<Vec<Tag>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT t.id, t.name, t.color FROM tags t
             JOIN message_tags mt ON mt.tag_id = t.id
             WHERE mt.message_id = ?1
             ORDER BY t.name COLLATE NOCASE",
        )?;
        let out = stmt
            .query_map(params![message_id], row_to_tag)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(out)
    }

    /// Tags for a page of messages, so a list can decorate its rows in one call.
    pub fn tags_for_messages(&self, ids: &[i64]) -> Result<Vec<TaggedMessage>, StoreError> {
        let mut out = Vec::new();
        for id in ids {
            let tags = self.message_tags(*id)?;
            if !tags.is_empty() {
                out.push(TaggedMessage {
                    message_id: *id,
                    tags,
                });
            }
        }
        Ok(out)
    }

    /// Attach or detach one tag.
    pub fn set_message_tag(
        &self,
        message_id: i64,
        tag_id: i64,
        on: bool,
    ) -> Result<(), StoreError> {
        if on {
            self.conn.execute(
                "INSERT OR IGNORE INTO message_tags (message_id, tag_id) VALUES (?1, ?2)",
                params![message_id, tag_id],
            )?;
        } else {
            self.conn.execute(
                "DELETE FROM message_tags WHERE message_id = ?1 AND tag_id = ?2",
                params![message_id, tag_id],
            )?;
        }
        Ok(())
    }

    /// Newest messages carrying one tag.
    pub fn messages_with_tag(
        &self,
        tag_id: i64,
        limit: i64,
    ) -> Result<Vec<MessageSummary>, StoreError> {
        let sql = format!(
            "{SUMMARY_SELECT} JOIN message_tags mt ON mt.message_id = m.id
             WHERE mt.tag_id = ?1 ORDER BY m.date DESC LIMIT ?2"
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let out = stmt
            .query_map(params![tag_id, limit], row_to_summary)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(out)
    }
}
