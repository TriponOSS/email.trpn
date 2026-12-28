use rusqlite::params;

use trpn_core::{FolderRole, Rule, RuleAction, RuleField, RuleInput, RuleOperator};

use crate::{Store, StoreError};

const RULE_SELECT: &str =
    "SELECT id, name, enabled, field, operator, value, action, action_value, position FROM rules";

fn row_to_rule(row: &rusqlite::Row<'_>) -> rusqlite::Result<Rule> {
    Ok(Rule {
        id: row.get(0)?,
        name: row.get(1)?,
        enabled: row.get::<_, i64>(2)? != 0,
        field: RuleField::from_db(&row.get::<_, String>(3)?),
        operator: RuleOperator::from_db(&row.get::<_, String>(4)?),
        value: row.get(5)?,
        action: RuleAction::from_db(&row.get::<_, String>(6)?),
        action_value: row.get(7)?,
        position: row.get(8)?,
    })
}

impl Store {
    /// Every rule, in the order they are evaluated.
    pub fn rules(&self) -> Result<Vec<Rule>, StoreError> {
        let mut stmt = self
            .conn
            .prepare(&format!("{RULE_SELECT} ORDER BY position, id"))?;
        let out = stmt
            .query_map([], row_to_rule)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(out)
    }

    pub fn save_rule(&self, input: &RuleInput) -> Result<Rule, StoreError> {
        let value = input.value.trim().to_string();
        if value.is_empty() {
            return Err(StoreError::Invalid(
                "a rule needs a match value".to_string(),
            ));
        }
        let action_value = input
            .action_value
            .as_ref()
            .map(|raw| raw.trim().to_string())
            .filter(|raw| !raw.is_empty())
            .filter(|_| matches!(input.action, RuleAction::MoveToRole));
        let id = match input.id {
            Some(id) => {
                self.conn.execute(
                    "UPDATE rules SET name = ?1, enabled = ?2, field = ?3, operator = ?4, value = ?5,
                            action = ?6, action_value = ?7, position = ?8
                     WHERE id = ?9",
                    params![
                        input.name.trim(),
                        input.enabled as i64,
                        input.field.as_str(),
                        input.operator.as_str(),
                        value,
                        input.action.as_str(),
                        action_value,
                        input.position,
                        id
                    ],
                )?;
                id
            }
            None => {
                self.conn.execute(
                    "INSERT INTO rules (name, enabled, field, operator, value, action, action_value, position)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                    params![
                        input.name.trim(),
                        input.enabled as i64,
                        input.field.as_str(),
                        input.operator.as_str(),
                        value,
                        input.action.as_str(),
                        action_value,
                        input.position
                    ],
                )?;
                self.conn.last_insert_rowid()
            }
        };
        self.rule(id)?
            .ok_or_else(|| StoreError::Invalid(format!("no rule with id {id}")))
    }

    pub fn rule(&self, id: i64) -> Result<Option<Rule>, StoreError> {
        let mut stmt = self.conn.prepare(&format!("{RULE_SELECT} WHERE id = ?1"))?;
        let rule = stmt
            .query_map(params![id], row_to_rule)?
            .next()
            .transpose()?;
        Ok(rule)
    }

    pub fn delete_rule(&self, id: i64) -> Result<(), StoreError> {
        self.conn
            .execute("DELETE FROM rules WHERE id = ?1", params![id])?;
        Ok(())
    }

    /// Apply every enabled rule to one cached message.
    ///
    /// Returns true when at least one rule matched, so a caller can tell "filed by rule" apart
    /// from "left where the server put it".
    pub fn apply_rules(&self, message_id: i64) -> Result<bool, StoreError> {
        let rules = self.rules()?;
        if rules.is_empty() {
            return Ok(false);
        }
        let Some(message) = self.message(message_id)? else {
            return Ok(false);
        };
        let from = format!(
            "{} {}",
            message.from_name.unwrap_or_default(),
            message.from_email.unwrap_or_default()
        )
        .to_lowercase();
        let to = message.to.join(" ").to_lowercase();
        let subject = message.subject.to_lowercase();
        let body = message.body_text.unwrap_or_default().to_lowercase();

        let mut matched = false;
        for rule in rules.iter().filter(|rule| rule.enabled) {
            let haystack = match rule.field {
                RuleField::From => &from,
                RuleField::To => &to,
                RuleField::Subject => &subject,
                RuleField::Body => &body,
            };
            let needle = rule.value.trim().to_lowercase();
            if needle.is_empty() || !rule.operator.matches(haystack, &needle) {
                continue;
            }
            matched = true;
            match rule.action {
                RuleAction::MoveToRole => {
                    let role = rule
                        .action_value
                        .as_deref()
                        .map(FolderRole::from_db)
                        .unwrap_or(FolderRole::Archive);
                    self.move_message(message_id, &role)?;
                }
                RuleAction::Star => self.set_starred(message_id, true)?,
                RuleAction::MarkRead => self.set_read(message_id, true)?,
                RuleAction::Delete => self.delete_message(message_id)?,
            }
        }
        Ok(matched)
    }
}
