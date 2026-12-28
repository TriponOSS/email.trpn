//! CalDAV client: discovery, calendar listing, event queries, and writes.
//!
//! Only the parts trpn.mail needs are implemented: `PROPFIND` for the principal, home set, and
//! calendar collections, `REPORT` with a `calendar-query` time range, and `PUT`/`DELETE` for
//! changes made in the app. Requests carry HTTP Basic credentials, which every mainstream CalDAV
//! service (iCloud, Fastmail, mailbox.org, Posteo, Zoho) accepts for app passwords.

use base64::Engine;
use roxmltree::Document;

use crate::ics::format_utc;
use crate::MailError;

/// A calendar collection found on a CalDAV server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DavCalendar {
    pub href: String,
    pub name: String,
    pub color: Option<String>,
}

/// One stored calendar object with its payload and validator.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DavResource {
    pub href: String,
    pub etag: Option<String>,
    pub data: String,
}

const PRINCIPAL_BODY: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<d:propfind xmlns:d="DAV:"><d:prop><d:current-user-principal/></d:prop></d:propfind>"#;

const HOME_BODY: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<d:propfind xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav"><d:prop><c:calendar-home-set/></d:prop></d:propfind>"#;

const CALENDARS_BODY: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<d:propfind xmlns:d="DAV:" xmlns:cs="http://calendarserver.org/ns/"><d:prop><d:displayname/><d:resourcetype/><cs:calendar-color/></d:prop></d:propfind>"#;

const QUERY_TEMPLATE: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<c:calendar-query xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav">
  <d:prop><d:getetag/><c:calendar-data/></d:prop>
  <c:filter><c:comp-filter name="VCALENDAR"><c:comp-filter name="VEVENT">
    <c:time-range start="{{START}}" end="{{END}}"/>
  </c:comp-filter></c:comp-filter></c:filter>
</c:calendar-query>"#;

fn auth_header(username: &str, password: &str) -> String {
    let token = base64::engine::general_purpose::STANDARD.encode(format!("{username}:{password}"));
    format!("Basic {token}")
}

/// One CalDAV request. Non-2xx statuses that carry a body come back as `Ok` so the caller can
/// decide, matching how DAV servers report per-resource failures inside a multistatus.
fn request(
    method: &str,
    url: &str,
    username: &str,
    password: &str,
    depth: Option<&str>,
    body: &str,
) -> Result<(u16, String), MailError> {
    let mut call = ureq::request(method, url)
        .set("Authorization", &auth_header(username, password))
        .set("User-Agent", "trpn.mail")
        .set("Accept", "application/xml, text/calendar");
    if let Some(depth) = depth {
        call = call.set("Depth", depth);
    }
    let response = if body.is_empty() {
        call.call()
    } else {
        call.set("Content-Type", "application/xml; charset=utf-8")
            .send_string(body)
    };
    match response {
        Ok(response) => {
            let status = response.status();
            let text = response
                .into_string()
                .map_err(|error| MailError::Config(format!("caldav body: {error}")))?;
            Ok((status, text))
        }
        Err(ureq::Error::Status(status, response)) => Ok((
            status,
            response.into_string().unwrap_or_else(|_| String::new()),
        )),
        Err(error) => Err(MailError::Config(format!("caldav request failed: {error}"))),
    }
}

fn status_error(action: &str, status: u16) -> MailError {
    let hint = match status {
        401 | 403 => " (check the username and app password)",
        404 => " (check the server address)",
        _ => "",
    };
    MailError::Config(format!("{action} failed with HTTP {status}{hint}"))
}

/// Resolve a possibly relative `href` against the URL it was read from.
pub fn join_url(base: &str, href: &str) -> String {
    if href.starts_with("http://") || href.starts_with("https://") {
        return href.to_string();
    }
    let (scheme, rest) = base.split_once("://").unwrap_or(("https", base));
    let authority = rest.split('/').next().unwrap_or(rest);
    if href.starts_with('/') {
        return format!("{scheme}://{authority}{href}");
    }
    let mut path = base.to_string();
    if !path.ends_with('/') {
        path = path
            .rsplit_once('/')
            .map(|(head, _)| head.to_string())
            .unwrap_or(path);
    }
    format!("{}/{}", path.trim_end_matches('/'), href)
}

/// Text of the first `<href>` inside the first element with the given local name.
fn first_href(xml: &str, tag: &str) -> Option<String> {
    let doc = Document::parse(xml).ok()?;
    doc.descendants()
        .filter(|node| node.is_element() && node.tag_name().name() == tag)
        .find_map(|node| {
            node.descendants()
                .filter(|child| child.is_element() && child.tag_name().name() == "href")
                .find_map(|child| child.text().map(|text| text.trim().to_string()))
        })
        .filter(|href| !href.is_empty())
}

fn text_of<'a>(node: roxmltree::Node<'a, '_>, tag: &str) -> Option<String> {
    node.descendants()
        .filter(|child| child.is_element() && child.tag_name().name() == tag)
        .find_map(|child| child.text().map(|text| text.trim().to_string()))
}

/// Calendar collections inside a `PROPFIND` multistatus response.
pub fn parse_calendars(xml: &str, base: &str) -> Vec<DavCalendar> {
    let Ok(doc) = Document::parse(xml) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for response in doc
        .descendants()
        .filter(|node| node.is_element() && node.tag_name().name() == "response")
    {
        let Some(href) = text_of(response, "href") else {
            continue;
        };
        // Only collections whose resource type includes <calendar/> are calendars.
        let is_calendar = response
            .descendants()
            .any(|node| node.is_element() && node.tag_name().name() == "calendar");
        if !is_calendar {
            continue;
        }
        let name = text_of(response, "displayname")
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| "Calendar".to_string());
        let color = text_of(response, "calendar-color").filter(|color| !color.is_empty());
        out.push(DavCalendar {
            href: join_url(base, &href),
            name,
            color,
        });
    }
    out
}

/// Calendar objects inside a `REPORT` multistatus response.
pub fn parse_resources(xml: &str, base: &str) -> Vec<DavResource> {
    let Ok(doc) = Document::parse(xml) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for response in doc
        .descendants()
        .filter(|node| node.is_element() && node.tag_name().name() == "response")
    {
        let Some(href) = text_of(response, "href") else {
            continue;
        };
        let Some(data) = text_of(response, "calendar-data") else {
            continue;
        };
        if !data.contains("BEGIN:VEVENT") {
            continue;
        }
        out.push(DavResource {
            href: join_url(base, &href),
            etag: text_of(response, "getetag").filter(|etag| !etag.is_empty()),
            data,
        });
    }
    out
}

/// Find the calendar collections reachable from a CalDAV entry point (usually `/.well-known/caldav`
/// or a home URL such as `https://caldav.fastmail.com`).
pub fn discover(url: &str, username: &str, password: &str) -> Result<Vec<DavCalendar>, MailError> {
    let (status, body) = request(
        "PROPFIND",
        url,
        username,
        password,
        Some("0"),
        PRINCIPAL_BODY,
    )?;
    if status >= 400 {
        return Err(status_error("caldav principal lookup", status));
    }
    let principal = first_href(&body, "current-user-principal")
        .map(|href| join_url(url, &href))
        .unwrap_or_else(|| url.to_string());

    let (status, body) = request(
        "PROPFIND",
        &principal,
        username,
        password,
        Some("0"),
        HOME_BODY,
    )?;
    if status >= 400 {
        return Err(status_error("caldav home lookup", status));
    }
    let home = first_href(&body, "calendar-home-set")
        .map(|href| join_url(&principal, &href))
        .unwrap_or(principal);

    let (status, body) = request(
        "PROPFIND",
        &home,
        username,
        password,
        Some("1"),
        CALENDARS_BODY,
    )?;
    if status >= 400 {
        return Err(status_error("caldav calendar listing", status));
    }
    Ok(parse_calendars(&body, &home))
}

/// Events in one calendar between two unix timestamps.
pub fn fetch_events(
    url: &str,
    username: &str,
    password: &str,
    start: i64,
    end: i64,
) -> Result<Vec<DavResource>, MailError> {
    let body = QUERY_TEMPLATE
        .replace("{{START}}", &format_utc(start))
        .replace("{{END}}", &format_utc(end));
    let (status, text) = request("REPORT", url, username, password, Some("1"), &body)?;
    if status >= 400 {
        return Err(status_error("calendar query", status));
    }
    Ok(parse_resources(&text, url))
}

/// Upload one calendar object. With an `etag` the write only lands if nothing changed underneath.
pub fn put_event(
    url: &str,
    username: &str,
    password: &str,
    ics: &str,
    etag: Option<&str>,
) -> Result<Option<String>, MailError> {
    let mut call = ureq::request("PUT", url)
        .set("Authorization", &auth_header(username, password))
        .set("User-Agent", "trpn.mail")
        .set("Content-Type", "text/calendar; charset=utf-8");
    call = match etag {
        Some(etag) => call.set("If-Match", etag),
        // A new resource must not overwrite something already stored at that URL.
        None => call.set("If-None-Match", "*"),
    };
    match call.send_string(ics) {
        Ok(response) => Ok(response.header("etag").map(str::to_string)),
        Err(ureq::Error::Status(412, _)) => Err(MailError::Config(
            "this event changed on the server; sync and try again".to_string(),
        )),
        Err(ureq::Error::Status(status, _)) => Err(status_error("event upload", status)),
        Err(error) => Err(MailError::Config(format!("event upload failed: {error}"))),
    }
}

/// Remove one calendar object. A resource that is already gone counts as removed.
pub fn delete_resource(
    url: &str,
    username: &str,
    password: &str,
    etag: Option<&str>,
) -> Result<(), MailError> {
    let mut call = ureq::request("DELETE", url)
        .set("Authorization", &auth_header(username, password))
        .set("User-Agent", "trpn.mail");
    if let Some(etag) = etag {
        call = call.set("If-Match", etag);
    }
    match call.call() {
        Ok(_) => Ok(()),
        Err(ureq::Error::Status(404, _)) => Ok(()),
        Err(ureq::Error::Status(status, _)) => Err(status_error("event deletion", status)),
        Err(error) => Err(MailError::Config(format!("event deletion failed: {error}"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CALENDAR_LIST: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<d:multistatus xmlns:d="DAV:" xmlns:cs="http://calendarserver.org/ns/">
  <d:response>
    <d:href>/dav/calendars/mara@example.com/</d:href>
    <d:propstat><d:prop><d:resourcetype><d:collection/></d:resourcetype></d:prop></d:propstat>
  </d:response>
  <d:response>
    <d:href>/dav/calendars/mara@example.com/work/</d:href>
    <d:propstat><d:prop>
      <d:displayname>Work</d:displayname>
      <d:resourcetype><d:collection/><c:calendar xmlns:c="urn:ietf:params:xml:ns:caldav"/></d:resourcetype>
      <cs:calendar-color>#3b82f6</cs:calendar-color>
    </d:prop></d:propstat>
  </d:response>
  <d:response>
    <d:href>/dav/calendars/mara@example.com/personal/</d:href>
    <d:propstat><d:prop>
      <d:displayname>Personal</d:displayname>
      <d:resourcetype><d:collection/><c:calendar xmlns:c="urn:ietf:params:xml:ns:caldav"/></d:resourcetype>
    </d:prop></d:propstat>
  </d:response>
</d:multistatus>"#;

    const EVENT_REPORT: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<d:multistatus xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav">
  <d:response>
    <d:href>/dav/calendars/mara@example.com/work/design-review.ics</d:href>
    <d:propstat><d:prop>
      <d:getetag>"abc123"</d:getetag>
      <c:calendar-data>BEGIN:VCALENDAR
VERSION:2.0
BEGIN:VEVENT
UID:design-review@trpn.mail
DTSTART:20261228T150400Z
SUMMARY:Design review
END:VEVENT
END:VCALENDAR
</c:calendar-data>
    </d:prop></d:propstat>
  </d:response>
  <d:response>
    <d:href>/dav/calendars/mara@example.com/work/empty/</d:href>
    <d:propstat><d:prop><d:resourcetype><d:collection/></d:resourcetype></d:prop></d:propstat>
  </d:response>
</d:multistatus>"#;

    #[test]
    fn hrefs_resolve_against_the_request_url() {
        assert_eq!(
            join_url("https://dav.example.com/dav/", "/dav/calendars/a/"),
            "https://dav.example.com/dav/calendars/a/"
        );
        assert_eq!(
            join_url("https://dav.example.com/dav/home", "work/"),
            "https://dav.example.com/dav/work/"
        );
        assert_eq!(
            join_url(
                "https://dav.example.com/dav/",
                "https://other.example.com/x/"
            ),
            "https://other.example.com/x/"
        );
    }

    #[test]
    fn calendar_listing_keeps_only_calendars() {
        let calendars = parse_calendars(CALENDAR_LIST, "https://dav.example.com/");
        assert_eq!(calendars.len(), 2);
        assert_eq!(calendars[0].name, "Work");
        assert_eq!(calendars[0].color.as_deref(), Some("#3b82f6"));
        assert_eq!(
            calendars[0].href,
            "https://dav.example.com/dav/calendars/mara@example.com/work/"
        );
        assert_eq!(calendars[1].name, "Personal");
        assert!(calendars[1].color.is_none());
    }

    #[test]
    fn event_report_yields_ics_payloads() {
        let resources = parse_resources(EVENT_REPORT, "https://dav.example.com/");
        assert_eq!(resources.len(), 1);
        assert_eq!(resources[0].etag.as_deref(), Some("\"abc123\""));
        assert!(resources[0].data.contains("BEGIN:VEVENT"));
        let events = crate::ics::parse_events(&resources[0].data);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].summary, "Design review");
        assert_eq!(
            resources[0].href,
            "https://dav.example.com/dav/calendars/mara@example.com/work/design-review.ics"
        );
    }

    #[test]
    fn malformed_xml_is_not_fatal() {
        assert!(parse_calendars("<not xml", "https://dav.example.com/").is_empty());
        assert!(parse_resources("", "https://dav.example.com/").is_empty());
    }
}
