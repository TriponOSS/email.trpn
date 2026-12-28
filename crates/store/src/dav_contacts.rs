use rusqlite::{params, OptionalExtension};

use trpn_core::{AddressBookInfo, Contact, ContactInput};

use crate::{Store, StoreError};

const CONTACT_SELECT: &str = "SELECT id, name, email, organization, notes FROM contacts";

/// Fields a CardDAV write needs for one stored contact.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredContact {
    pub id: i64,
    pub account_id: Option<i64>,
    pub uid: Option<String>,
    pub href: Option<String>,
    pub etag: Option<String>,
}

/// One CardDAV address book, with the login it was discovered with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AddressBookSource {
    pub id: i64,
    pub account_id: Option<i64>,
    pub name: String,
    pub url: String,
    pub username: Option<String>,
}

fn row_to_stored_contact(row: &rusqlite::Row<'_>) -> rusqlite::Result<StoredContact> {
    Ok(StoredContact {
        id: row.get(0)?,
        account_id: row.get(1)?,
        uid: row.get(2)?,
        href: row.get(3)?,
        etag: row.get(4)?,
    })
}

impl Store {
    /// Every CardDAV address book discovered so far.
    pub fn address_book_sources(&self) -> Result<Vec<AddressBookSource>, StoreError> {
        let mut stmt = self
            .conn
            .prepare("SELECT id, account_id, name, url, username FROM address_books ORDER BY id")?;
        let out = stmt
            .query_map([], |row| {
                Ok(AddressBookSource {
                    id: row.get(0)?,
                    account_id: row.get(1)?,
                    name: row.get(2)?,
                    url: row.get(3)?,
                    username: row.get(4)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(out)
    }

    /// The address book connected for an account, when it has one.
    pub fn address_book_source(
        &self,
        account_id: i64,
    ) -> Result<Option<AddressBookSource>, StoreError> {
        Ok(self
            .address_book_sources()?
            .into_iter()
            .find(|book| book.account_id == Some(account_id)))
    }

    /// Register a CardDAV address book discovered on a server.
    pub fn add_address_book(
        &self,
        account_id: Option<i64>,
        name: &str,
        url: &str,
        username: Option<&str>,
    ) -> Result<AddressBookInfo, StoreError> {
        if let Some(existing) = self
            .address_book_sources()?
            .into_iter()
            .find(|book| book.url == url)
        {
            self.conn.execute(
                "UPDATE address_books SET account_id = ?1, name = ?2, username = ?3 WHERE id = ?4",
                params![account_id, name, username, existing.id],
            )?;
            return Ok(AddressBookInfo {
                id: existing.id,
                account_id,
                name: name.to_string(),
                url: url.to_string(),
            });
        }
        self.conn.execute(
            "INSERT INTO address_books (account_id, name, url, username) VALUES (?1, ?2, ?3, ?4)",
            params![account_id, name, url, username],
        )?;
        Ok(AddressBookInfo {
            id: self.conn.last_insert_rowid(),
            account_id,
            name: name.to_string(),
            url: url.to_string(),
        })
    }

    /// Forget every address book connected for an account.
    pub fn remove_address_books(&self, account_id: i64) -> Result<(), StoreError> {
        self.conn.execute(
            "DELETE FROM address_books WHERE account_id = ?1",
            params![account_id],
        )?;
        Ok(())
    }

    /// One contact with the CardDAV coordinates a write needs.
    pub fn stored_contact(&self, id: i64) -> Result<Option<StoredContact>, StoreError> {
        let contact = self
            .conn
            .query_row(
                "SELECT id, account_id, uid, dav_href, dav_etag FROM contacts WHERE id = ?1",
                params![id],
                row_to_stored_contact,
            )
            .optional()?;
        Ok(contact)
    }

    /// Remember where a server stores a contact, so later writes can address it.
    pub fn set_contact_href(
        &self,
        id: i64,
        href: &str,
        etag: Option<&str>,
    ) -> Result<(), StoreError> {
        self.conn.execute(
            "UPDATE contacts SET dav_href = ?1, dav_etag = COALESCE(?2, dav_etag) WHERE id = ?3",
            params![href, etag, id],
        )?;
        Ok(())
    }

    /// Link a contact to the CardDAV account that now owns it, keeping its UID stable.
    pub fn set_contact_account(
        &self,
        id: i64,
        account_id: i64,
        uid: &str,
    ) -> Result<(), StoreError> {
        self.conn.execute(
            "UPDATE contacts SET account_id = ?1, uid = ?2 WHERE id = ?3",
            params![account_id, uid, id],
        )?;
        Ok(())
    }

    /// Insert or update one contact pulled from a CardDAV address book, matched on its href or UID.
    pub fn upsert_dav_contact(
        &self,
        account_id: i64,
        href: &str,
        etag: Option<&str>,
        input: &ContactInput,
    ) -> Result<i64, StoreError> {
        let existing: Option<i64> = self
            .conn
            .query_row(
                "SELECT id FROM contacts WHERE account_id = ?1 AND (dav_href = ?2 OR (uid IS NOT NULL AND uid = ?3)) LIMIT 1",
                params![account_id, href, input.uid],
                |row| row.get(0),
            )
            .optional()?;
        let id = self
            .save_contact(&ContactInput {
                id: existing,
                ..input.clone()
            })?
            .id;
        self.conn.execute(
            "UPDATE contacts SET account_id = ?1, uid = ?2, dav_href = ?3, dav_etag = ?4 WHERE id = ?5",
            params![account_id, input.uid, href, etag, id],
        )?;
        Ok(id)
    }

    /// Contacts of an account the server no longer reports.
    pub fn stale_contact_ids(
        &self,
        account_id: i64,
        live_hrefs: &[String],
    ) -> Result<Vec<i64>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, dav_href FROM contacts WHERE account_id = ?1 AND dav_href IS NOT NULL",
        )?;
        let rows = stmt.query_map(params![account_id], |row| {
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

    /// Contacts of one account that live on a CardDAV server, alphabetically by name.
    pub fn dav_contacts(&self, account_id: i64) -> Result<Vec<Contact>, StoreError> {
        let mut stmt = self.conn.prepare(&format!(
            "{CONTACT_SELECT} WHERE account_id = ?1 AND dav_href IS NOT NULL
             ORDER BY name COLLATE NOCASE, email"
        ))?;
        let out = stmt
            .query_map(params![account_id], |row| {
                Ok(Contact {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    email: row.get(2)?,
                    organization: row.get(3)?,
                    notes: row.get(4)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(out)
    }
}
