//! Folders the user creates, renames, and deletes, on top of the ones a sync pass discovers.

use rusqlite::params;

use trpn_core::{Folder, FolderRole};

use crate::{Store, StoreError};

fn row_to_folder(row: &rusqlite::Row<'_>) -> rusqlite::Result<Folder> {
    Ok(Folder {
        id: row.get(0)?,
        account_id: row.get(1)?,
        name: row.get(2)?,
        role: FolderRole::from_db(&row.get::<_, String>(3)?),
        unread: row.get(4)?,
        total: row.get(5)?,
    })
}

const FOLDER_SELECT: &str = "SELECT f.id, f.account_id, f.name, f.role,
        (SELECT COUNT(*) FROM messages m WHERE m.folder_id = f.id AND m.is_read = 0),
        (SELECT COUNT(*) FROM messages m WHERE m.folder_id = f.id)
     FROM folders f";

impl Store {
    pub fn folder(&self, id: i64) -> Result<Option<Folder>, StoreError> {
        let mut stmt = self
            .conn
            .prepare(&format!("{FOLDER_SELECT} WHERE f.id = ?1"))?;
        let mut rows = stmt.query_map(params![id], row_to_folder)?;
        match rows.next() {
            Some(folder) => Ok(Some(folder?)),
            None => Ok(None),
        }
    }

    /// Rename a folder locally. The caller pushes the same name to the server.
    pub fn rename_folder(&self, id: i64, name: &str) -> Result<(), StoreError> {
        let name = name.trim();
        if name.is_empty() {
            return Err(StoreError::Invalid("a folder needs a name".to_string()));
        }
        self.conn.execute(
            "UPDATE folders SET name = ?1 WHERE id = ?2",
            params![name, id],
        )?;
        Ok(())
    }

    /// Drop a folder and the messages cached in it.
    pub fn delete_folder(&self, id: i64) -> Result<(), StoreError> {
        self.conn
            .execute("DELETE FROM messages WHERE folder_id = ?1", params![id])?;
        self.conn
            .execute("DELETE FROM folders WHERE id = ?1", params![id])?;
        Ok(())
    }
}
