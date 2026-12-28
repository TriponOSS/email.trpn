use rusqlite::{params, OptionalExtension};

use trpn_core::{Contact, ContactInput, Signature, SignatureInput};

use crate::{Store, StoreError};

const CONTACT_SELECT: &str = "SELECT id, name, email, organization, notes FROM contacts";

fn row_to_contact(row: &rusqlite::Row<'_>) -> rusqlite::Result<Contact> {
    Ok(Contact {
        id: row.get(0)?,
        name: row.get(1)?,
        email: row.get(2)?,
        organization: row.get(3)?,
        notes: row.get(4)?,
    })
}

fn row_to_signature(row: &rusqlite::Row<'_>) -> rusqlite::Result<Signature> {
    Ok(Signature {
        id: row.get(0)?,
        account_id: row.get(1)?,
        name: row.get(2)?,
        body: row.get(3)?,
        is_default: row.get::<_, i64>(4)? != 0,
    })
}

impl Store {
    /// Saved contacts, alphabetically by name.
    pub fn contacts(&self) -> Result<Vec<Contact>, StoreError> {
        let mut stmt = self
            .conn
            .prepare(&format!("{CONTACT_SELECT} ORDER BY name COLLATE NOCASE, email"))?;
        let out = stmt
            .query_map([], row_to_contact)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(out)
    }

    pub fn search_contacts(&self, query: &str) -> Result<Vec<Contact>, StoreError> {
        let match_expr = crate::fts_query(query);
        if match_expr.is_empty() {
            return self.contacts();
        }
        let mut stmt = self.conn.prepare(&format!(
            "{CONTACT_SELECT} WHERE id IN (SELECT rowid FROM contacts_fts WHERE contacts_fts MATCH ?1)
             ORDER BY name COLLATE NOCASE, email"
        ))?;
        let out = stmt
            .query_map(params![match_expr], row_to_contact)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(out)
    }

    pub fn contact(&self, id: i64) -> Result<Option<Contact>, StoreError> {
        let mut stmt = self.conn.prepare(&format!("{CONTACT_SELECT} WHERE id = ?1"))?;
        let contact = stmt
            .query_map(params![id], row_to_contact)?
            .next()
            .transpose()?;
        Ok(contact)
    }

    /// Create or update a contact. An address already on file is updated in place.
    pub fn save_contact(&self, input: &ContactInput) -> Result<Contact, StoreError> {
        let email = input.email.trim().to_lowercase();
        if !email.contains('@') {
            return Err(StoreError::Invalid(format!("{email} is not an address")));
        }
        let name = input.name.trim();
        let id = match input.id {
            Some(id) => Some(id),
            None => self.contact_id_for_email(&email)?,
        };
        let id = match id {
            Some(id) => {
                self.conn.execute(
                    "UPDATE contacts SET name = ?1, email = ?2, organization = ?3, notes = ?4
                     WHERE id = ?5",
                    params![name, email, input.organization, input.notes, id],
                )?;
                id
            }
            None => {
                self.conn.execute(
                    "INSERT INTO contacts (name, email, organization, notes) VALUES (?1, ?2, ?3, ?4)",
                    params![name, email, input.organization, input.notes],
                )?;
                self.conn.last_insert_rowid()
            }
        };
        self.contact(id)?
            .ok_or_else(|| StoreError::Invalid(format!("no contact with id {id}")))
    }

    pub fn delete_contact(&self, id: i64) -> Result<(), StoreError> {
        self.conn
            .execute("DELETE FROM contacts WHERE id = ?1", params![id])?;
        Ok(())
    }

    fn contact_id_for_email(&self, email: &str) -> Result<Option<i64>, StoreError> {
        let id = self
            .conn
            .query_row(
                "SELECT id FROM contacts WHERE email = ?1 COLLATE NOCASE",
                params![email],
                |row| row.get::<_, i64>(0),
            )
            .optional()?;
        Ok(id)
    }

    /// Composer autocomplete: saved contacts first, then the addresses this mailbox writes to us.
    pub fn address_book(&self, limit: i64) -> Result<Vec<Contact>, StoreError> {
        let mut out = self.contacts()?;
        let known: Vec<String> = out
            .iter()
            .map(|contact| contact.email.to_lowercase())
            .collect();
        let mut stmt = self.conn.prepare(
            "SELECT COALESCE(MAX(m.from_name), ''), m.from_email, COUNT(*)
             FROM messages m
             WHERE m.from_email IS NOT NULL AND m.from_email <> ''
             GROUP BY LOWER(m.from_email)
             ORDER BY COUNT(*) DESC, m.from_email COLLATE NOCASE
             LIMIT ?1",
        )?;
        let seen = stmt.query_map(params![limit], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, i64>(2)?,
            ))
        })?;
        for entry in seen {
            let (name, email, _) = entry?;
            if known.contains(&email.to_lowercase()) {
                continue;
            }
            out.push(Contact {
                id: 0,
                name,
                email,
                organization: None,
                notes: None,
            });
        }
        Ok(out)
    }

    pub fn signatures(&self) -> Result<Vec<Signature>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, account_id, name, body, is_default FROM signatures
             ORDER BY is_default DESC, name COLLATE NOCASE, id",
        )?;
        let out = stmt
            .query_map([], row_to_signature)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(out)
    }

    pub fn save_signature(&self, input: &SignatureInput) -> Result<Signature, StoreError> {
        let name = input.name.trim();
        let id = match input.id {
            Some(id) => {
                self.conn.execute(
                    "UPDATE signatures SET account_id = ?1, name = ?2, body = ?3, is_default = ?4
                     WHERE id = ?5",
                    params![
                        input.account_id,
                        name,
                        input.body,
                        input.is_default as i64,
                        id
                    ],
                )?;
                id
            }
            None => {
                self.conn.execute(
                    "INSERT INTO signatures (account_id, name, body, is_default)
                     VALUES (?1, ?2, ?3, ?4)",
                    params![
                        input.account_id,
                        name,
                        input.body,
                        input.is_default as i64
                    ],
                )?;
                self.conn.last_insert_rowid()
            }
        };
        if input.is_default {
            // One default per scope: the account's own, or the shared one when unscoped.
            self.conn.execute(
                "UPDATE signatures SET is_default = 0 WHERE account_id IS ?1 AND id <> ?2",
                params![input.account_id, id],
            )?;
        }
        let signature = self
            .signatures()?
            .into_iter()
            .find(|signature| signature.id == id)
            .ok_or_else(|| StoreError::Invalid(format!("no signature with id {id}")))?;
        Ok(signature)
    }

    pub fn delete_signature(&self, id: i64) -> Result<(), StoreError> {
        self.conn
            .execute("DELETE FROM signatures WHERE id = ?1", params![id])?;
        Ok(())
    }
}
