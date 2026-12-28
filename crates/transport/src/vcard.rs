//! Minimal vCard (RFC 6350) reader and writer for CardDAV sync.
//!
//! Only the properties a desktop client keeps are read: the formatted name, the structured name
//! as a fallback, the first address, the organisation, a note, and the UID. Text values use the
//! same backslash escaping as iCalendar, and long lines are folded at 73 octets.

use crate::ics::{escape_text, unescape_text};

/// One contact card lifted out of a vCard stream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VCard {
    pub uid: String,
    pub name: String,
    pub email: String,
    pub organization: Option<String>,
    pub notes: Option<String>,
}

/// Unfold RFC 6350 line continuations (a leading space or tab joins the previous line).
fn unfold(vcard: &str) -> Vec<String> {
    let normalized = vcard.replace("\r\n", "\n").replace('\r', "\n");
    let mut lines: Vec<String> = Vec::new();
    for raw in normalized.split('\n') {
        if let Some(rest) = raw.strip_prefix(' ').or_else(|| raw.strip_prefix('\t')) {
            if let Some(last) = lines.last_mut() {
                last.push_str(rest);
                continue;
            }
        }
        lines.push(raw.to_string());
    }
    lines
}

/// Split `NAME;PARAM=VALUE:content` into its name and its raw value.
///
/// A property group prefix (`item1.EMAIL`) is dropped, and a `:` inside a quoted parameter does
/// not end the name.
fn split_property(line: &str) -> Option<(String, String)> {
    let mut separator = None;
    let mut quoted = false;
    for (index, character) in line.char_indices() {
        match character {
            '"' => quoted = !quoted,
            ':' if !quoted => {
                separator = Some(index);
                break;
            }
            _ => {}
        }
    }
    let separator = separator?;
    let (head, tail) = line.split_at(separator);
    let name = head
        .split(';')
        .next()?
        .rsplit('.')
        .next()?
        .trim()
        .to_uppercase();
    if name.is_empty() {
        return None;
    }
    Some((name, tail[1..].to_string()))
}

/// Display name from an `N` value (`Family;Given;Middle;Prefix;Suffix`).
fn structured_name(value: &str) -> String {
    let mut parts = value.split(';');
    let family = unescape_text(parts.next().unwrap_or_default())
        .trim()
        .to_string();
    let given = unescape_text(parts.next().unwrap_or_default())
        .trim()
        .to_string();
    match (given.is_empty(), family.is_empty()) {
        (false, false) => format!("{given} {family}"),
        (false, true) => given,
        (true, false) => family,
        (true, true) => String::new(),
    }
}

/// Turn the properties read from one card into a `VCard`, when it carries an address.
fn card_from(
    uid: Option<String>,
    formatted: Option<String>,
    structured: Option<String>,
    email: Option<String>,
    organization: Option<String>,
    notes: Option<String>,
) -> Option<VCard> {
    let email = email.filter(|value| !value.is_empty())?;
    let name = formatted
        .filter(|value| !value.trim().is_empty())
        .or(structured)
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| email.clone());
    let uid = uid
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| format!("trpn-{email}@trpn.mail"));
    Some(VCard {
        uid,
        name,
        email,
        organization,
        notes,
    })
}

/// Every contact card in a vCard stream that carries an address, in the order they appear.
pub fn parse_cards(data: &str) -> Vec<VCard> {
    let mut out = Vec::new();
    let mut inside = false;
    let mut uid: Option<String> = None;
    let mut formatted: Option<String> = None;
    let mut structured: Option<String> = None;
    let mut email: Option<String> = None;
    let mut organization: Option<String> = None;
    let mut notes: Option<String> = None;

    for line in unfold(data) {
        let line = line.trim_end();
        if line.eq_ignore_ascii_case("BEGIN:VCARD") {
            inside = true;
            uid = None;
            formatted = None;
            structured = None;
            email = None;
            organization = None;
            notes = None;
            continue;
        }
        if line.eq_ignore_ascii_case("END:VCARD") {
            inside = false;
            if let Some(card) = card_from(
                uid.take(),
                formatted.take(),
                structured.take(),
                email.take(),
                organization.take(),
                notes.take(),
            ) {
                out.push(card);
            }
            continue;
        }
        if !inside {
            continue;
        }
        let Some((name, value)) = split_property(line) else {
            continue;
        };
        let text = || unescape_text(&value).trim().to_string();
        match name.as_str() {
            "UID" => uid = Some(text()),
            "FN" => formatted = Some(text()),
            "N" => structured = Some(structured_name(&value)),
            "EMAIL" if email.is_none() => email = Some(text()),
            "ORG" if organization.is_none() => organization = Some(text()),
            "NOTE" if notes.is_none() => notes = Some(text()),
            _ => {}
        }
    }
    out
}

/// Fold a content line at 73 bytes so no line exceeds the RFC 6350 limit.
fn fold_line(line: &str) -> String {
    const LIMIT: usize = 73;
    if line.len() <= LIMIT {
        return format!("{line}\r\n");
    }
    let mut out = String::with_capacity(line.len() + 8);
    let mut width = 0;
    for character in line.chars() {
        let size = character.len_utf8();
        if width + size > LIMIT {
            out.push_str("\r\n ");
            width = 0;
        }
        out.push(character);
        width += size;
    }
    out.push_str("\r\n");
    out
}

/// Serialise one contact as a standalone vCard, ready for a CardDAV `PUT`.
pub fn build_card(card: &VCard) -> String {
    let mut out = String::new();
    out.push_str("BEGIN:VCARD\r\n");
    out.push_str("VERSION:4.0\r\n");
    out.push_str(&fold_line(&format!("UID:{}", escape_text(&card.uid))));
    out.push_str(&fold_line(&format!("FN:{}", escape_text(&card.name))));
    out.push_str(&fold_line(&format!("EMAIL:{}", escape_text(&card.email))));
    if let Some(organization) = card
        .organization
        .as_deref()
        .filter(|value| !value.is_empty())
    {
        out.push_str(&fold_line(&format!("ORG:{}", escape_text(organization))));
    }
    if let Some(notes) = card.notes.as_deref().filter(|value| !value.is_empty()) {
        out.push_str(&fold_line(&format!("NOTE:{}", escape_text(notes))));
    }
    out.push_str("END:VCARD\r\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "BEGIN:VCARD\r\nVERSION:3.0\r\nUID:mara@example.com\r\nFN:Mara Lindqvist\r\nN:Lindqvist;Mara;;;\r\nEMAIL;TYPE=WORK:mara@example.com\r\nORG:Nordlys Studio\r\nNOTE:Met at the conference\r\nEND:VCARD\r\n";

    #[test]
    fn parses_card_properties() {
        let cards = parse_cards(SAMPLE);
        assert_eq!(cards.len(), 1);
        assert_eq!(cards[0].uid, "mara@example.com");
        assert_eq!(cards[0].name, "Mara Lindqvist");
        assert_eq!(cards[0].email, "mara@example.com");
        assert_eq!(cards[0].organization.as_deref(), Some("Nordlys Studio"));
        assert_eq!(cards[0].notes.as_deref(), Some("Met at the conference"));
    }

    #[test]
    fn folded_lines_are_unfolded() {
        let folded = "BEGIN:VCARD\r\nUID:folded@example.com\r\nFN:Solveig Bergstr\u{f8}m-\r\n Nilsen\r\nEMAIL:folded@example.com\r\nEND:VCARD\r\n";
        let cards = parse_cards(folded);
        assert_eq!(cards.len(), 1);
        assert_eq!(cards[0].name, "Solveig Bergstr\u{f8}m-Nilsen");
    }

    #[test]
    fn escaped_values_are_unescaped() {
        let escaped = "BEGIN:VCARD\r\nUID:escaped@example.com\r\nFN:Berg\\, Solveig\\; Studio\r\nEMAIL:escaped@example.com\r\nEND:VCARD\r\n";
        let cards = parse_cards(escaped);
        assert_eq!(cards[0].name, "Berg, Solveig; Studio");
    }

    #[test]
    fn cards_without_an_address_are_skipped() {
        let mixed = "BEGIN:VCARD\r\nUID:no-email@example.com\r\nFN:No Email\r\nEND:VCARD\r\nBEGIN:VCARD\r\nUID:kept@example.com\r\nFN:Kept\r\nEMAIL:kept@example.com\r\nEND:VCARD\r\n";
        let cards = parse_cards(mixed);
        assert_eq!(cards.len(), 1);
        assert_eq!(cards[0].email, "kept@example.com");
    }

    #[test]
    fn missing_names_and_uids_are_filled_in() {
        let bare = "BEGIN:VCARD\r\nN:Okafor;Ada;;;\r\nEMAIL:ada@example.com\r\nEND:VCARD\r\nBEGIN:VCARD\r\nEMAIL:solo@example.com\r\nEND:VCARD\r\n";
        let cards = parse_cards(bare);
        assert_eq!(cards.len(), 2);
        assert_eq!(cards[0].name, "Ada Okafor");
        assert_eq!(cards[0].uid, "trpn-ada@example.com@trpn.mail");
        assert_eq!(cards[1].name, "solo@example.com");
        assert_eq!(cards[1].uid, "trpn-solo@example.com@trpn.mail");
    }

    #[test]
    fn built_cards_round_trip() {
        let card = VCard {
            uid: "trpn-42@trpn.mail".to_string(),
            name:
                "Berg, Solveig; a name long enough that the writer has to fold it across two lines"
                    .to_string(),
            email: "solveig@example.com".to_string(),
            organization: Some("Nordlys Studio, Bergen".to_string()),
            notes: Some("Line one\nLine two".to_string()),
        };
        let built = build_card(&card);
        assert!(built.contains("\r\n "), "a long name is folded");
        let parsed = parse_cards(&built);
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0], card);
    }
}
