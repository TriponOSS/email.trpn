//! Minimal iCalendar (RFC 5545) reader and writer for CalDAV sync and mail invites.
//!
//! Only the parts a desktop client needs are implemented: `VEVENT` properties, `VALARM`
//! reminders, and the folding rules. `VTIMEZONE` blocks are ignored in favour of the IANA
//! database through `chrono-tz`, which matches how CalDAV servers address zones (`TZID`).

use std::str::FromStr;

use chrono::{NaiveDate, NaiveDateTime, TimeZone};
use chrono_tz::Tz;

/// One `VEVENT` lifted out of an iCalendar stream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IcsEvent {
    pub uid: String,
    pub summary: String,
    pub description: Option<String>,
    pub location: Option<String>,
    /// Unix seconds, UTC.
    pub starts_at: i64,
    /// Unix seconds, UTC.
    pub ends_at: i64,
    pub all_day: bool,
    pub rrule: Option<String>,
    /// Minutes before the start that the event should remind; from the first `VALARM`.
    pub reminder_minutes: Option<i64>,
}

impl IcsEvent {
    /// Event with no reminders or repeats, used when the app creates one.
    pub fn new(uid: &str, summary: &str, starts_at: i64, ends_at: i64) -> Self {
        IcsEvent {
            uid: uid.to_string(),
            summary: summary.to_string(),
            description: None,
            location: None,
            starts_at,
            ends_at,
            all_day: false,
            rrule: None,
            reminder_minutes: None,
        }
    }
}

/// Unfold RFC 5545 line continuations (a leading space or tab joins the previous line).
fn unfold(ics: &str) -> Vec<String> {
    let normalized = ics.replace("\r\n", "\n").replace('\r', "\n");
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

/// Name, parameters, and value of one content line.
type Property = (String, Vec<(String, String)>, String);

/// Split `NAME;PARAM=VALUE:content` into its three parts.
fn split_property(line: &str) -> Option<Property> {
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
    let value = tail[1..].to_string();
    let mut parts = head.split(';');
    let name = parts.next()?.trim().to_uppercase();
    if name.is_empty() {
        return None;
    }
    let params = parts
        .filter_map(|part| {
            let (key, raw) = part.split_once('=')?;
            Some((
                key.trim().to_uppercase(),
                raw.trim().trim_matches('"').to_string(),
            ))
        })
        .collect();
    Some((name, params, value))
}

fn param<'a>(params: &'a [(String, String)], key: &str) -> Option<&'a str> {
    params
        .iter()
        .find(|(name, _)| name == key)
        .map(|(_, value)| value.as_str())
}

/// Undo RFC 5545 text escaping.
pub fn unescape_text(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut characters = value.chars();
    while let Some(character) = characters.next() {
        if character != '\\' {
            out.push(character);
            continue;
        }
        match characters.next() {
            Some('n') | Some('N') => out.push('\n'),
            Some(other) => out.push(other),
            None => out.push('\\'),
        }
    }
    out
}

/// Apply RFC 5545 text escaping.
pub fn escape_text(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for character in value.chars() {
        match character {
            '\\' => out.push_str("\\\\"),
            ';' => out.push_str("\\;"),
            ',' => out.push_str("\\,"),
            '\n' => out.push_str("\\n"),
            '\r' => {}
            other => out.push(other),
        }
    }
    out
}

/// Resolve a `TZID`, tolerating vendor prefixes such as `/freeassociation.sourceforge.net/Tzfile/Europe/Berlin`.
pub fn tz_from_name(name: &str) -> Option<Tz> {
    let parts: Vec<&str> = name.split('/').filter(|part| !part.is_empty()).collect();
    for start in 0..parts.len() {
        if let Ok(tz) = Tz::from_str(&parts[start..].join("/")) {
            return Some(tz);
        }
    }
    None
}

/// Unix seconds for an iCalendar date or date-time value.
fn parse_datetime(value: &str, tzid: Option<&str>, is_date: bool) -> Option<i64> {
    let value = value.trim();
    if is_date || value.len() == 8 {
        let date = NaiveDate::parse_from_str(value, "%Y%m%d").ok()?;
        return Some(date.and_hms_opt(0, 0, 0)?.and_utc().timestamp());
    }
    let utc = value.ends_with('Z') || value.ends_with('z');
    let naive =
        NaiveDateTime::parse_from_str(value.trim_end_matches(['Z', 'z']), "%Y%m%dT%H%M%S").ok()?;
    if utc {
        return Some(naive.and_utc().timestamp());
    }
    match tzid.and_then(tz_from_name) {
        Some(tz) => tz
            .from_local_datetime(&naive)
            .single()
            .map(|moment| moment.timestamp()),
        // Unknown zone: read the wall clock as UTC rather than dropping the event.
        None => Some(naive.and_utc().timestamp()),
    }
}

/// `20261228T150400Z`, the form CalDAV time ranges and `DTSTAMP` use.
pub fn format_utc(timestamp: i64) -> String {
    match chrono::DateTime::from_timestamp(timestamp, 0) {
        Some(moment) => moment.format("%Y%m%dT%H%M%SZ").to_string(),
        None => "19700101T000000Z".to_string(),
    }
}

/// Minutes before the event that a `TRIGGER` value names (`-PT15M`, `PT1H`, `-P1D`).
pub fn parse_trigger_minutes(value: &str) -> Option<i64> {
    let trimmed = value.trim();
    let positive = !trimmed.starts_with('-');
    let body = trimmed
        .trim_start_matches(['-', '+'])
        .trim_start_matches('P');
    let (date_part, time_part) = match body.split_once('T') {
        Some((date, time)) => (date, time),
        None => (body, ""),
    };
    let mut minutes = 0;
    let read = |unit: char, scale: i64, minutes: &mut i64| {
        if let Some(index) = time_part.find(unit) {
            let prefix = &time_part[..index];
            let start = prefix
                .rfind(|character: char| !character.is_ascii_digit())
                .map(|index| index + 1)
                .unwrap_or(0);
            if let Ok(amount) = prefix[start..].parse::<i64>() {
                *minutes += amount * scale;
            }
        }
    };
    read('H', 60, &mut minutes);
    read('M', 1, &mut minutes);
    read('S', 1, &mut minutes);
    if let Some(index) = date_part.find('D') {
        if let Ok(days) = date_part[..index].parse::<i64>() {
            minutes += days * 24 * 60;
        }
    }
    if let Some(index) = date_part.find('W') {
        if let Ok(weeks) = date_part[..index].parse::<i64>() {
            minutes += weeks * 7 * 24 * 60;
        }
    }
    if minutes == 0 {
        return Some(0);
    }
    Some(if positive { minutes } else { -minutes })
}

/// Every `VEVENT` in an iCalendar stream, in the order they appear.
pub fn parse_events(ics: &str) -> Vec<IcsEvent> {
    let mut events = Vec::new();
    let mut inside = false;
    let mut current = IcsEvent::new("", "", 0, 0);
    let mut has_start = false;
    let mut has_end = false;
    let mut in_alarm = false;

    for line in unfold(ics) {
        let line = line.trim_end();
        if line.eq_ignore_ascii_case("BEGIN:VEVENT") {
            inside = true;
            current = IcsEvent::new("", "", 0, 0);
            has_start = false;
            has_end = false;
            in_alarm = false;
            continue;
        }
        if line.eq_ignore_ascii_case("BEGIN:VALARM") {
            in_alarm = true;
            continue;
        }
        if line.eq_ignore_ascii_case("END:VALARM") {
            in_alarm = false;
            continue;
        }
        if line.eq_ignore_ascii_case("END:VEVENT") {
            if inside && has_start {
                if current.uid.is_empty() {
                    current.uid = format!("trpn-{}-{}", current.starts_at, events.len());
                }
                if !has_end {
                    current.ends_at =
                        current.starts_at + if current.all_day { 86_400 } else { 3_600 };
                }
                events.push(current.clone());
            }
            inside = false;
            continue;
        }
        if !inside {
            continue;
        }
        let Some((name, params, value)) = split_property(line) else {
            continue;
        };
        // An alarm carries its own DESCRIPTION and SUMMARY; only its TRIGGER belongs to the event.
        if in_alarm && name != "TRIGGER" {
            continue;
        }
        match name.as_str() {
            "UID" => current.uid = unescape_text(&value).trim().to_string(),
            "SUMMARY" => current.summary = unescape_text(&value).trim().to_string(),
            "DESCRIPTION" => {
                let text = unescape_text(&value).trim().to_string();
                if !text.is_empty() {
                    current.description = Some(text);
                }
            }
            "LOCATION" => {
                let text = unescape_text(&value).trim().to_string();
                if !text.is_empty() {
                    current.location = Some(text);
                }
            }
            "RRULE" => {
                let text = value.trim().to_string();
                if !text.is_empty() {
                    current.rrule = Some(text);
                }
            }
            "DTSTART" => {
                let is_date = param(&params, "VALUE") == Some("DATE");
                if let Some(stamp) = parse_datetime(&value, param(&params, "TZID"), is_date) {
                    current.starts_at = stamp;
                    current.all_day = is_date;
                    has_start = true;
                }
            }
            "DTEND" => {
                let is_date = param(&params, "VALUE") == Some("DATE");
                if let Some(stamp) = parse_datetime(&value, param(&params, "TZID"), is_date) {
                    current.ends_at = stamp;
                    has_end = true;
                }
            }
            "TRIGGER" if current.reminder_minutes.is_none() => {
                current.reminder_minutes = parse_trigger_minutes(&value).map(i64::abs);
            }
            _ => {}
        }
    }
    events
}

/// Fold a content line at 73 bytes so no line exceeds the RFC 5545 limit.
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

/// Serialise one event as a standalone `VCALENDAR`, ready for a CalDAV `PUT`.
pub fn build_event(event: &IcsEvent) -> String {
    let mut out = String::new();
    out.push_str("BEGIN:VCALENDAR\r\n");
    out.push_str("VERSION:2.0\r\n");
    out.push_str("PRODID:-//trpn.mail//NONSGML trpn.mail//EN\r\n");
    out.push_str("CALSCALE:GREGORIAN\r\n");
    out.push_str("BEGIN:VEVENT\r\n");
    out.push_str(&fold_line(&format!("UID:{}", escape_text(&event.uid))));
    let stamp = format_utc(if event.starts_at > 0 {
        event.starts_at
    } else {
        0
    });
    out.push_str(&fold_line(&format!("DTSTAMP:{stamp}")));
    let (start, end) = if event.all_day {
        (
            day_stamp(event.starts_at, "%Y%m%d").unwrap_or_else(|| "19700101".to_string()),
            day_stamp(event.ends_at, "%Y%m%d").unwrap_or_else(|| "19700101".to_string()),
        )
    } else {
        (format_utc(event.starts_at), format_utc(event.ends_at))
    };
    if event.all_day {
        out.push_str(&fold_line(&format!("DTSTART;VALUE=DATE:{start}")));
        out.push_str(&fold_line(&format!("DTEND;VALUE=DATE:{end}")));
    } else {
        out.push_str(&fold_line(&format!("DTSTART:{start}")));
        out.push_str(&fold_line(&format!("DTEND:{end}")));
    }
    out.push_str(&fold_line(&format!(
        "SUMMARY:{}",
        escape_text(&event.summary)
    )));
    if let Some(location) = event.location.as_deref().filter(|value| !value.is_empty()) {
        out.push_str(&fold_line(&format!("LOCATION:{}", escape_text(location))));
    }
    if let Some(description) = event
        .description
        .as_deref()
        .filter(|value| !value.is_empty())
    {
        out.push_str(&fold_line(&format!(
            "DESCRIPTION:{}",
            escape_text(description)
        )));
    }
    if let Some(rrule) = event.rrule.as_deref().filter(|value| !value.is_empty()) {
        out.push_str(&fold_line(&format!("RRULE:{}", rrule.trim())));
    }
    if let Some(minutes) = event.reminder_minutes.filter(|minutes| *minutes > 0) {
        out.push_str("BEGIN:VALARM\r\n");
        out.push_str("ACTION:DISPLAY\r\n");
        out.push_str(&fold_line(&format!("TRIGGER:-PT{minutes}M")));
        out.push_str(&fold_line(&format!(
            "DESCRIPTION:{}",
            escape_text(&event.summary)
        )));
        out.push_str("END:VALARM\r\n");
    }
    out.push_str("END:VEVENT\r\n");
    out.push_str("END:VCALENDAR\r\n");
    out
}

fn day_stamp(timestamp: i64, format: &str) -> Option<String> {
    chrono::DateTime::from_timestamp(timestamp, 0).map(|moment| moment.format(format).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:design-review@trpn.mail\r\nDTSTART:20261228T150400Z\r\nDTEND:20261228T160400Z\r\nSUMMARY:Design review with a very long title that will be folded across two physical lines\r\nLOCATION:Room 2\r\nDESCRIPTION:Agenda: colours, typography, spacing\r\nRRULE:FREQ=WEEKLY;COUNT=4\r\nBEGIN:VALARM\r\nACTION:DISPLAY\r\nTRIGGER:-PT15M\r\nEND:VALARM\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";

    #[test]
    fn parses_event_properties() {
        let events = parse_events(SAMPLE);
        assert_eq!(events.len(), 1);
        let event = &events[0];
        assert_eq!(event.uid, "design-review@trpn.mail");
        assert_eq!(
            event.summary,
            "Design review with a very long title that will be folded across two physical lines"
        );
        assert_eq!(event.location.as_deref(), Some("Room 2"));
        assert_eq!(
            event.description.as_deref(),
            Some("Agenda: colours, typography, spacing")
        );
        assert_eq!(event.rrule.as_deref(), Some("FREQ=WEEKLY;COUNT=4"));
        assert_eq!(event.reminder_minutes, Some(15));
        assert!(!event.all_day);
        assert_eq!(event.ends_at - event.starts_at, 3_600);
        assert_eq!(format_utc(event.starts_at), "20261228T150400Z");
    }

    #[test]
    fn windows_time_zone_ids_resolve_to_the_iana_zone() {
        let berlin = "/freeassociation.sourceforge.net/Tzfile/Europe/Berlin";
        let zone = tz_from_name(berlin).expect("zone resolves");
        assert_eq!(zone.to_string(), "Europe/Berlin");
        assert!(tz_from_name("Not/AZone").is_none());
    }

    #[test]
    fn local_times_use_their_time_zone() {
        // 09:00 in Berlin in December is 08:00 UTC.
        let ics = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:a@b\r\nDTSTART;TZID=Europe/Berlin:20261228T090000\r\nDTEND;TZID=Europe/Berlin:20261228T100000\r\nSUMMARY:Standup\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let event = &parse_events(ics)[0];
        assert_eq!(format_utc(event.starts_at), "20261228T080000Z");
        assert_eq!(event.ends_at - event.starts_at, 3_600);
    }

    #[test]
    fn all_day_events_keep_the_date() {
        let ics = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:holiday@b\r\nDTSTART;VALUE=DATE:20261225\r\nSUMMARY:Time off\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let event = &parse_events(ics)[0];
        assert!(event.all_day);
        assert_eq!(format_utc(event.starts_at), "20261225T000000Z");
        assert_eq!(event.ends_at - event.starts_at, 86_400);
    }

    #[test]
    fn folded_lines_and_triggers_are_handled() {
        let ics = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:folded@b\r\nDTSTART:20261228T150400Z\r\nSUMMARY:alpha beta gamma delta epsilon zeta eta theta iota kappa lambda mu nu xi omicron pi rho sigma\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let built = build_event(&IcsEvent {
            summary: "alpha beta gamma delta epsilon zeta eta theta iota kappa lambda mu nu xi omicron pi rho sigma".to_string(),
            ..parse_events(ics)[0].clone()
        });
        assert!(built.contains("\r\n "));
        let reparsed = parse_events(&built);
        assert_eq!(reparsed[0].summary, parse_events(ics)[0].summary);
        assert_eq!(parse_trigger_minutes("-PT15M"), Some(-15));
        assert_eq!(parse_trigger_minutes("-PT1H30M"), Some(-90));
        assert_eq!(parse_trigger_minutes("-P1D"), Some(-1440));
        assert_eq!(parse_trigger_minutes("PT10M"), Some(10));
    }

    #[test]
    fn events_round_trip_through_the_writer() {
        let event = IcsEvent {
            uid: "round-trip@trpn.mail".to_string(),
            summary: "Quarterly planning; with punctuation, and a comma".to_string(),
            description: Some("Line one\nLine two".to_string()),
            location: Some("Room 2".to_string()),
            starts_at: 1_798_459_400,
            ends_at: 1_798_463_000,
            all_day: false,
            rrule: None,
            reminder_minutes: Some(30),
        };
        let parsed = parse_events(&build_event(&event));
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0], event);
    }
}
