//! REPORT/PUT/DELETE against one CalDAV todo collection.

use std::fmt::Display;
use std::time::Duration;

use roxmltree::{Document, Node};
use ureq::Agent;
use ureq::http::Request;

use crate::{Problem, ical};

pub struct Todo {
    pub uid: String,
    pub summary: String,
    pub description: String,
    pub sort_order: Option<i64>,
    pub done: bool,
    pub href: String,
    pub etag: String,
    pub ics: String,
}

pub enum WriteError {
    /// The todo changed or vanished on the server.
    Conflict,
    Other(Problem),
}

pub struct Client {
    agent: Agent,
    url: String,
    auth: String,
}

const DAV: &str = "DAV:";
const CALDAV: &str = "urn:ietf:params:xml:ns:caldav";
const QUERY: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<c:calendar-query xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav">
  <d:prop><d:getetag/><c:calendar-data/></d:prop>
  <c:filter><c:comp-filter name="VCALENDAR"><c:comp-filter name="VTODO"/></c:comp-filter></c:filter>
</c:calendar-query>
"#;

impl Client {
    pub fn new(url: &str, user: &str, pass: &str) -> Client {
        let mut url = url.to_string();
        if !url.ends_with('/') {
            url.push('/');
        }
        let agent = Agent::config_builder()
            .allow_non_standard_methods(true)
            .http_status_as_error(false)
            .timeout_global(Some(Duration::from_secs(20)))
            .build()
            .into();
        Client { agent, url, auth: basic_auth(user, pass) }
    }

    /// All todos of the collection, open and completed.
    pub fn fetch(&self) -> Result<Vec<Todo>, Problem> {
        let req = Request::builder()
            .method("REPORT")
            .uri(&self.url)
            .header("Depth", "1")
            .header("Content-Type", "application/xml; charset=utf-8")
            .header("Authorization", &self.auth)
            .body(QUERY)
            .map_err(network)?;
        let mut res = self.agent.run(req).map_err(network)?;
        if res.status().as_u16() != 207 {
            return Err(Problem::new("caldav_http", [("status", res.status().as_u16().to_string())]));
        }
        let body = res.body_mut().read_to_string().map_err(network)?;
        parse_multistatus(&body, &self.url)
    }

    pub fn put(&self, href: &str, etag: &str, ics: &str) -> Result<(), WriteError> {
        match self.send("PUT", href, etag, Some("text/calendar; charset=utf-8"), ics).map_err(WriteError::Other)? {
            200..=299 => Ok(()),
            404 | 412 => Err(WriteError::Conflict),
            status => Err(WriteError::Other(Problem::new("caldav_http", [("status", status.to_string())]))),
        }
    }

    /// New resource `<uid>.ics` in the collection.
    pub fn create(&self, uid: &str, ics: &str) -> Result<(), Problem> {
        match self.send("PUT", &format!("{}{uid}.ics", self.url), "", Some("text/calendar; charset=utf-8"), ics)? {
            200..=299 => Ok(()),
            status => Err(Problem::new("caldav_http", [("status", status.to_string())])),
        }
    }

    pub fn delete(&self, href: &str, etag: &str) -> Result<(), WriteError> {
        match self.send("DELETE", href, etag, None, "").map_err(WriteError::Other)? {
            // already gone is fine
            200..=299 | 404 => Ok(()),
            412 => Err(WriteError::Conflict),
            status => Err(WriteError::Other(Problem::new("caldav_http", [("status", status.to_string())]))),
        }
    }

    /// Status code of a conditional (`If-Match` unless `etag` is empty) write.
    fn send(&self, method: &str, href: &str, etag: &str, content_type: Option<&str>, body: &str) -> Result<u16, Problem> {
        let mut req = Request::builder().method(method).uri(href).header("Authorization", &self.auth);
        if !etag.is_empty() {
            req = req.header("If-Match", etag);
        }
        if let Some(t) = content_type {
            req = req.header("Content-Type", t);
        }
        let req = req.body(body).map_err(network)?;
        let res = self.agent.run(req).map_err(network)?;
        Ok(res.status().as_u16())
    }
}

fn network(e: impl Display) -> Problem {
    Problem::new("caldav_network", [("detail", e.to_string())])
}

/// Todos of a REPORT multistatus; hrefs made absolute against the collection URL.
fn parse_multistatus(xml: &str, collection_url: &str) -> Result<Vec<Todo>, Problem> {
    let doc = Document::parse(xml).map_err(|e| Problem::new("caldav_xml", [("detail", e.to_string())]))?;
    let origin = match collection_url.find("://") {
        Some(i) => &collection_url[..collection_url[i + 3..].find('/').map_or(collection_url.len(), |j| i + 3 + j)],
        None => "",
    };
    let mut todos = Vec::new();
    for response in doc.descendants().filter(|n| n.has_tag_name((DAV, "response"))) {
        let Some(ics) = text(response, CALDAV, "calendar-data") else { continue };
        let Some(p) = ical::parse(ics) else { continue };
        let href = text(response, DAV, "href").unwrap_or("").trim();
        todos.push(Todo {
            uid: p.uid,
            summary: p.summary,
            description: p.description,
            sort_order: p.sort_order,
            done: p.done,
            href: if href.starts_with('/') { format!("{origin}{href}") } else { href.to_string() },
            etag: text(response, DAV, "getetag").unwrap_or("").trim().to_string(),
            ics: ics.to_string(),
        });
    }
    Ok(todos)
}

/// Text of the first non-empty descendant element `ns:name` (skips empty ones from 404 propstats).
fn text<'a>(node: Node<'a, '_>, ns: &str, name: &str) -> Option<&'a str> {
    node.descendants().filter(|n| n.has_tag_name((ns, name))).find_map(|n| n.text())
}

/// `Basic <base64(user:pass)>`.
fn basic_auth(user: &str, pass: &str) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let input = format!("{user}:{pass}");
    let mut out = String::from("Basic ");
    for chunk in input.as_bytes().chunks(3) {
        let n = chunk.iter().enumerate().fold(0u32, |n, (i, &b)| n | u32::from(b) << (16 - 8 * i));
        for i in 0..4 {
            out.push(if i <= chunk.len() { ALPHABET[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn basic_auth_encodes() {
        assert_eq!(basic_auth("user", "pass"), "Basic dXNlcjpwYXNz");
        assert_eq!(basic_auth("a", "b"), "Basic YTpi");
        assert_eq!(basic_auth("ab", "c"), "Basic YWI6Yw==");
        assert_eq!(basic_auth("abc", "d"), "Basic YWJjOmQ=");
    }

    #[test]
    fn multistatus_parses_open_and_completed_todos() {
        let xml = r#"<?xml version="1.0" encoding="utf-8"?>
<d:multistatus xmlns:d="DAV:" xmlns:C="urn:ietf:params:xml:ns:caldav">
  <d:response>
    <d:href>/caldav/u/l/a.ics</d:href>
    <d:propstat><d:prop><d:getetag>"etag-a"</d:getetag><C:calendar-data>BEGIN:VCALENDAR
BEGIN:VTODO
UID:a
SUMMARY:Quark
DESCRIPTION:Aldi > Quark
X-APPLE-SORT-ORDER:5
END:VTODO
END:VCALENDAR
</C:calendar-data></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat>
  </d:response>
  <d:response>
    <d:href>/caldav/u/l/b.ics</d:href>
    <d:propstat><d:prop><d:getetag>"etag-b"</d:getetag><C:calendar-data>BEGIN:VCALENDAR
BEGIN:VTODO
UID:b
SUMMARY:Milch
STATUS:COMPLETED
END:VTODO
END:VCALENDAR
</C:calendar-data></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat>
  </d:response>
  <d:response>
    <d:href>/caldav/u/l/</d:href>
    <d:propstat><d:prop><d:getetag>"etag-c"</d:getetag></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat>
  </d:response>
</d:multistatus>"#;
        let todos = parse_multistatus(xml, "https://cloud.example/caldav/u/l/").unwrap();
        assert_eq!(todos.iter().map(|t| (t.uid.as_str(), t.done)).collect::<Vec<_>>(), [("a", false), ("b", true)]);
        let t = &todos[0];
        assert_eq!(t.uid, "a");
        assert_eq!(t.href, "https://cloud.example/caldav/u/l/a.ics");
        assert_eq!(t.etag, "\"etag-a\"");
        assert_eq!(t.description, "Aldi > Quark");
        assert_eq!(t.sort_order, Some(5));

        assert_eq!(parse_multistatus("<d:multistatus", "https://x/").err().map(|p| p.code), Some("caldav_xml"));
    }
}
