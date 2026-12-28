//! CardDAV client: discovery, address book listing, contact queries, and writes.
//!
//! Only the parts trpn.mail needs are implemented: `PROPFIND` for the principal, home set, and
//! address book collections, `REPORT` with an `addressbook-query`, and `PUT`/`DELETE` for changes
//! made in the app. Requests carry HTTP Basic credentials, which every mainstream CardDAV service
//! (iCloud, Fastmail, mailbox.org, Posteo, Zoho) accepts for app passwords.

use base64::Engine;
use roxmltree::Document;

use crate::MailError;

pub use crate::caldav::{delete_resource, join_url, DavResource};

/// An address book collection found on a CardDAV server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DavAddressBook {
    pub href: String,
    pub name: String,
}

const PRINCIPAL_BODY: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<d:propfind xmlns:d="DAV:"><d:prop><d:current-user-principal/></d:prop></d:propfind>"#;

const HOME_BODY: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<d:propfind xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:carddav"><d:prop><c:addressbook-home-set/></d:prop></d:propfind>"#;

const ADDRESSBOOKS_BODY: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<d:propfind xmlns:d="DAV:"><d:prop><d:displayname/><d:resourcetype/></d:prop></d:propfind>"#;

const QUERY_BODY: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<c:addressbook-query xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:carddav">
  <d:prop><d:getetag/><c:address-data/></d:prop>
</c:addressbook-query>"#;

fn auth_header(username: &str, password: &str) -> String {
    let token = base64::engine::general_purpose::STANDARD.encode(format!("{username}:{password}"));
    format!("Basic {token}")
}

/// One CardDAV request. Non-2xx statuses that carry a body come back as `Ok` so the caller can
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
        .set("Accept", "application/xml, text/vcard");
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
                .map_err(|error| MailError::Config(format!("carddav body: {error}")))?;
            Ok((status, text))
        }
        Err(ureq::Error::Status(status, response)) => Ok((
            status,
            response.into_string().unwrap_or_else(|_| String::new()),
        )),
        Err(error) => Err(MailError::Config(format!(
            "carddav request failed: {error}"
        ))),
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

/// Address book collections inside a `PROPFIND` multistatus response.
pub fn parse_address_books(xml: &str, base: &str) -> Vec<DavAddressBook> {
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
        // Only collections whose resource type includes <addressbook/> are address books.
        let is_address_book = response
            .descendants()
            .any(|node| node.is_element() && node.tag_name().name() == "addressbook");
        if !is_address_book {
            continue;
        }
        let name = text_of(response, "displayname")
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| "Contacts".to_string());
        out.push(DavAddressBook {
            href: join_url(base, &href),
            name,
        });
    }
    out
}

/// Contact cards inside a `REPORT` multistatus response.
pub fn parse_cards(xml: &str, base: &str) -> Vec<DavResource> {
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
        let Some(data) = text_of(response, "address-data") else {
            continue;
        };
        if !data.contains("BEGIN:VCARD") {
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

/// Find the address books reachable from a CardDAV entry point (usually `/.well-known/carddav` or
/// a home URL such as `https://carddav.fastmail.com`).
pub fn discover(
    url: &str,
    username: &str,
    password: &str,
) -> Result<Vec<DavAddressBook>, MailError> {
    let (status, body) = request(
        "PROPFIND",
        url,
        username,
        password,
        Some("0"),
        PRINCIPAL_BODY,
    )?;
    if status >= 400 {
        return Err(status_error("carddav principal lookup", status));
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
        return Err(status_error("carddav home lookup", status));
    }
    let home = first_href(&body, "addressbook-home-set")
        .map(|href| join_url(&principal, &href))
        .unwrap_or(principal);

    let (status, body) = request(
        "PROPFIND",
        &home,
        username,
        password,
        Some("1"),
        ADDRESSBOOKS_BODY,
    )?;
    if status >= 400 {
        return Err(status_error("carddav address book listing", status));
    }
    Ok(parse_address_books(&body, &home))
}

/// Cards in one address book.
pub fn fetch_cards(
    url: &str,
    username: &str,
    password: &str,
) -> Result<Vec<DavResource>, MailError> {
    let (status, text) = request("REPORT", url, username, password, Some("1"), QUERY_BODY)?;
    if status >= 400 {
        return Err(status_error("contacts query", status));
    }
    Ok(parse_cards(&text, url))
}

/// Upload one contact card. With an `etag` the write only lands if nothing changed underneath.
pub fn put_card(
    url: &str,
    username: &str,
    password: &str,
    vcf: &str,
    etag: Option<&str>,
) -> Result<Option<String>, MailError> {
    let mut call = ureq::request("PUT", url)
        .set("Authorization", &auth_header(username, password))
        .set("User-Agent", "trpn.mail")
        .set("Content-Type", "text/vcard; charset=utf-8");
    call = match etag {
        Some(etag) => call.set("If-Match", etag),
        // A new resource must not overwrite something already stored at that URL.
        None => call.set("If-None-Match", "*"),
    };
    match call.send_string(vcf) {
        Ok(response) => Ok(response.header("etag").map(str::to_string)),
        Err(ureq::Error::Status(412, _)) => Err(MailError::Config(
            "this contact changed on the server; sync and try again".to_string(),
        )),
        Err(ureq::Error::Status(status, _)) => Err(status_error("contact upload", status)),
        Err(error) => Err(MailError::Config(format!("contact upload failed: {error}"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ADDRESS_BOOK_LIST: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<d:multistatus xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:carddav">
  <d:response>
    <d:href>/dav/addressbooks/mara@example.com/</d:href>
    <d:propstat><d:prop><d:resourcetype><d:collection/></d:resourcetype></d:prop></d:propstat>
  </d:response>
  <d:response>
    <d:href>/dav/addressbooks/mara@example.com/default/</d:href>
    <d:propstat><d:prop>
      <d:displayname>Contacts</d:displayname>
      <d:resourcetype><d:collection/><c:addressbook/></d:resourcetype>
    </d:prop></d:propstat>
  </d:response>
  <d:response>
    <d:href>/dav/addressbooks/mara@example.com/work/</d:href>
    <d:propstat><d:prop>
      <d:displayname>Work</d:displayname>
      <d:resourcetype><d:collection/><c:addressbook/></d:resourcetype>
    </d:prop></d:propstat>
  </d:response>
</d:multistatus>"#;

    const CARD_REPORT: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<d:multistatus xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:carddav">
  <d:response>
    <d:href>/dav/addressbooks/mara@example.com/default/mara.vcf</d:href>
    <d:propstat><d:prop>
      <d:getetag>"abc123"</d:getetag>
      <c:address-data>BEGIN:VCARD
VERSION:4.0
UID:mara@example.com
FN:Mara Lindqvist
EMAIL:mara@example.com
END:VCARD
</c:address-data>
    </d:prop></d:propstat>
  </d:response>
  <d:response>
    <d:href>/dav/addressbooks/mara@example.com/default/</d:href>
    <d:propstat><d:prop><d:resourcetype><d:collection/></d:resourcetype></d:prop></d:propstat>
  </d:response>
</d:multistatus>"#;

    #[test]
    fn address_book_listing_keeps_only_address_books() {
        let books = parse_address_books(ADDRESS_BOOK_LIST, "https://dav.example.com/");
        assert_eq!(books.len(), 2);
        assert_eq!(books[0].name, "Contacts");
        assert_eq!(
            books[0].href,
            "https://dav.example.com/dav/addressbooks/mara@example.com/default/"
        );
        assert_eq!(books[1].name, "Work");
    }

    #[test]
    fn card_report_yields_vcf_payloads() {
        let resources = parse_cards(CARD_REPORT, "https://dav.example.com/");
        assert_eq!(resources.len(), 1);
        assert_eq!(resources[0].etag.as_deref(), Some("\"abc123\""));
        assert!(resources[0].data.contains("BEGIN:VCARD"));
        assert_eq!(
            resources[0].href,
            "https://dav.example.com/dav/addressbooks/mara@example.com/default/mara.vcf"
        );
        let cards = crate::vcard::parse_cards(&resources[0].data);
        assert_eq!(cards.len(), 1);
        assert_eq!(cards[0].name, "Mara Lindqvist");
    }

    #[test]
    fn malformed_xml_is_not_fatal() {
        assert!(parse_address_books("<not xml", "https://dav.example.com/").is_empty());
        assert!(parse_cards("", "https://dav.example.com/").is_empty());
    }
}
