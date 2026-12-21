//! Text-based VTODO reading and rewriting. Lines listyeet does not touch stay byte-identical.

pub struct Parsed {
    pub uid: String,
    pub summary: String,
    pub description: String,
    pub sort_order: Option<i64>,
    pub done: bool,
}

/// First VTODO of a calendar resource; `None` without a VTODO or without UID.
// shortcut: only the first VTODO per resource (no RECURRENCE-ID overrides), fine for list items
pub fn parse(ics: &str) -> Option<Parsed> {
    let mut stack: Vec<String> = Vec::new();
    let (mut uid, mut summary, mut description, mut sort_order) = (None, String::new(), String::new(), None);
    let (mut status, mut completed) = (String::new(), false);
    for (line, _) in unfold(ics) {
        let name = prop_name(&line);
        let value = prop_value(&line);
        match name.as_str() {
            "BEGIN" => stack.push(value.trim().to_ascii_uppercase()),
            "END" => {
                if stack.pop().as_deref() == Some("VTODO") {
                    break;
                }
            }
            _ if stack.last().map(String::as_str) != Some("VTODO") => {}
            "UID" => uid = Some(value.trim().to_string()),
            "SUMMARY" => summary = unescape(value).replace('\n', " ").trim().to_string(),
            "DESCRIPTION" => description = unescape(value),
            "X-APPLE-SORT-ORDER" => sort_order = value.trim().parse().ok(),
            "STATUS" => status = value.trim().to_ascii_uppercase(),
            "COMPLETED" => completed = true,
            _ => {}
        }
    }
    Some(Parsed {
        uid: uid?,
        summary,
        description,
        sort_order,
        done: completed || status == "COMPLETED" || status == "CANCELLED",
    })
}

pub fn complete(ics: &str, stamp: &str) -> String {
    replace_props(
        ics,
        &["STATUS", "COMPLETED", "PERCENT-COMPLETE", "DTSTAMP", "LAST-MODIFIED"],
        &[
            "STATUS:COMPLETED".to_string(),
            format!("COMPLETED:{stamp}"),
            "PERCENT-COMPLETE:100".to_string(),
            format!("DTSTAMP:{stamp}"),
            format!("LAST-MODIFIED:{stamp}"),
        ],
    )
}

/// Undoes `complete` (and CANCELLED): the VTODO is open again.
pub fn reopen(ics: &str, stamp: &str) -> String {
    replace_props(
        ics,
        &["STATUS", "COMPLETED", "PERCENT-COMPLETE", "DTSTAMP", "LAST-MODIFIED"],
        &["STATUS:NEEDS-ACTION".to_string(), format!("DTSTAMP:{stamp}"), format!("LAST-MODIFIED:{stamp}")],
    )
}

/// `None` summary keeps SUMMARY; `""` description removes DESCRIPTION; `None` sort order keeps X-APPLE-SORT-ORDER.
pub fn update(ics: &str, summary: Option<&str>, description: &str, sort_order: Option<i64>, stamp: &str) -> String {
    let mut remove = vec!["DESCRIPTION", "DTSTAMP", "LAST-MODIFIED"];
    let mut insert = Vec::new();
    if let Some(s) = summary {
        remove.push("SUMMARY");
        insert.push(format!("SUMMARY:{}", escape(s)));
    }
    if !description.is_empty() {
        insert.push(format!("DESCRIPTION:{}", escape(description)));
    }
    if let Some(n) = sort_order {
        remove.push("X-APPLE-SORT-ORDER");
        insert.push(format!("X-APPLE-SORT-ORDER:{n}"));
    }
    insert.push(format!("DTSTAMP:{stamp}"));
    insert.push(format!("LAST-MODIFIED:{stamp}"));
    replace_props(ics, &remove, &insert)
}

/// A calendar resource holding one open VTODO.
pub fn new_todo(uid: &str, summary: &str, stamp: &str) -> String {
    format!(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//listyeet//EN\r\nBEGIN:VTODO\r\nUID:{uid}\r\nDTSTAMP:{stamp}\r\n\
         CREATED:{stamp}\r\nLAST-MODIFIED:{stamp}\r\n{}\r\nSTATUS:NEEDS-ACTION\r\nEND:VTODO\r\nEND:VCALENDAR\r\n",
        fold(&format!("SUMMARY:{}", escape(summary)))
    )
}

/// `YYYYMMDDTHHMMSSZ`, via Howard Hinnant's civil_from_days.
pub fn utc_stamp(unix_secs: u64) -> String {
    let z = (unix_secs / 86_400) as i64 + 719_468;
    let secs = unix_secs % 86_400;
    let era = z / 146_097;
    let doe = z % 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}{month:02}{day:02}T{:02}{:02}{:02}Z",
        secs / 3600,
        secs / 60 % 60,
        secs % 60
    )
}

/// Logical (unfolded) lines, each with the physical lines it came from.
fn unfold(ics: &str) -> Vec<(String, Vec<&str>)> {
    let mut out: Vec<(String, Vec<&str>)> = Vec::new();
    for line in ics.lines() {
        match (line.strip_prefix([' ', '\t']), out.last_mut()) {
            (Some(rest), Some((logical, physical))) => {
                logical.push_str(rest);
                physical.push(line);
            }
            _ => out.push((line.to_string(), vec![line])),
        }
    }
    out
}

fn prop_name(line: &str) -> String {
    line[..line.find([':', ';']).unwrap_or(line.len())].to_ascii_uppercase()
}

/// Everything after the first `:` outside a quoted parameter value.
fn prop_value(line: &str) -> &str {
    let mut quoted = false;
    for (i, c) in line.char_indices() {
        match c {
            '"' => quoted = !quoted,
            ':' if !quoted => return &line[i + 1..],
            _ => {}
        }
    }
    ""
}

/// Drops `remove` properties of every VTODO (not of nested components) and inserts `insert` before its END.
fn replace_props(ics: &str, remove: &[&str], insert: &[String]) -> String {
    let mut out = String::with_capacity(ics.len() + 256);
    let mut stack: Vec<String> = Vec::new();
    for (line, physical) in unfold(ics) {
        let name = prop_name(&line);
        let in_vtodo = stack.last().is_some_and(|c| c == "VTODO");
        match name.as_str() {
            "BEGIN" => stack.push(prop_value(&line).trim().to_ascii_uppercase()),
            "END" => {
                if in_vtodo {
                    for prop in insert {
                        out.push_str(&fold(prop));
                        out.push_str("\r\n");
                    }
                }
                stack.pop();
            }
            name if in_vtodo && remove.contains(&name) => continue,
            _ => {}
        }
        for l in physical {
            out.push_str(l);
            out.push_str("\r\n");
        }
    }
    out
}

fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            ';' => out.push_str("\\;"),
            ',' => out.push_str("\\,"),
            '\n' => out.push_str("\\n"),
            '\r' => {}
            c => out.push(c),
        }
    }
    out
}

fn unescape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n' | 'N') => out.push('\n'),
            Some(x) => out.push(x),
            None => out.push('\\'),
        }
    }
    out
}

/// Splits a content line into chunks of at most 75 octets (continuations: space + 74).
fn fold(line: &str) -> String {
    let mut out = String::with_capacity(line.len() + line.len() / 74 * 3);
    let (mut limit, mut used) = (75, 0);
    for c in line.chars() {
        if used + c.len_utf8() > limit {
            out.push_str("\r\n ");
            (limit, used) = (74, 0);
        }
        out.push(c);
        used += c.len_utf8();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: &str = "20260102T030405Z";

    fn vtodo(props: &str) -> String {
        format!(
            "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:test\r\nBEGIN:VTODO\r\nUID:abc-1\r\n{props}\
             BEGIN:VALARM\r\nACTION:DISPLAY\r\nSUMMARY:alarm\r\nDESCRIPTION:alarm text\r\nTRIGGER:-PT15M\r\nEND:VALARM\r\n\
             END:VTODO\r\nEND:VCALENDAR\r\n"
        )
    }

    const VALARM: &str = "BEGIN:VALARM\r\nACTION:DISPLAY\r\nSUMMARY:alarm\r\nDESCRIPTION:alarm text\r\nTRIGGER:-PT15M\r\nEND:VALARM\r\n";

    #[test]
    fn parse_unfolds_unescapes_and_ignores_valarm() {
        let ics = vtodo(
            "DTSTAMP:20260101T000000Z\r\nSUMMARY;LANGUAGE=de:Rispen\\, Str\r\n auch\r\n\
             DESCRIPTION:Aldi > Tomaten\\n2 Packungen\r\nSTATUS:NEEDS-ACTION\r\n",
        );
        let p = parse(&ics).unwrap();
        assert_eq!(p.uid, "abc-1");
        assert_eq!(p.summary, "Rispen, Strauch");
        assert_eq!(p.description, "Aldi > Tomaten\n2 Packungen");
        assert_eq!(p.sort_order, None);
        assert!(!p.done);
    }

    #[test]
    fn parse_done() {
        assert!(parse(&vtodo("STATUS:COMPLETED\r\n")).unwrap().done);
        assert!(parse(&vtodo("COMPLETED:20260101T000000Z\r\n")).unwrap().done);
        assert!(parse("BEGIN:VCALENDAR\r\nBEGIN:VTODO\r\nSUMMARY:x\r\nEND:VTODO\r\nEND:VCALENDAR\r\n").is_none());
    }

    #[test]
    fn complete_sets_status_and_keeps_the_rest() {
        let ics = vtodo("DTSTAMP:20260101T000000Z\r\nSTATUS:NEEDS-ACTION\r\nX-FOO:abc\r\n def\r\nSUMMARY:Quark\r\n");
        let out = complete(&ics, S);
        assert_eq!(out.matches("STATUS:").count(), 1);
        assert!(out.contains("STATUS:COMPLETED\r\n"));
        assert_eq!(out.matches("\r\nCOMPLETED:").count(), 1);
        assert!(out.contains(&format!("\r\nCOMPLETED:{S}\r\n")));
        assert!(out.contains("PERCENT-COMPLETE:100\r\n"));
        assert_eq!(out.matches("DTSTAMP:").count(), 1);
        assert!(out.contains("X-FOO:abc\r\n def\r\n"));
        assert!(out.contains(VALARM));
        assert!(parse(&out).unwrap().done);

        let open = reopen(&out, S);
        assert!(!parse(&open).unwrap().done);
        assert_eq!(open.matches("STATUS:").count(), 1);
        assert!(open.contains("STATUS:NEEDS-ACTION\r\n"));
        assert!(!open.contains("COMPLETE"));
        assert!(open.contains("X-FOO:abc\r\n def\r\n"));
        assert!(open.contains(VALARM));
        assert!(!parse(&reopen(&vtodo("STATUS:CANCELLED\r\n"), S)).unwrap().done);
    }

    #[test]
    fn update_round_trips_description_and_sort_order() {
        let ics = vtodo("SUMMARY:Quark\r\nX-APPLE-SORT-ORDER:731\r\nDESCRIPTION:old line\\nline\r\n  two\r\n");
        let desc = "Aldi > Tomaten\n2, Stück; ok";
        let out = update(&ics, None, desc, Some(7), S);
        let p = parse(&out).unwrap();
        assert_eq!(p.description, desc);
        assert_eq!(p.sort_order, Some(7));
        assert_eq!(out.matches("X-APPLE-SORT-ORDER").count(), 1);
        assert!(out.contains("X-APPLE-SORT-ORDER:7\r\n"));
        // one VTODO DESCRIPTION group + the untouched VALARM one
        assert_eq!(out.matches("DESCRIPTION:").count(), 2);
        assert!(!out.contains(" two"));
        assert!(out.contains(VALARM));

        let kept = update(&ics, None, "x", None, S);
        assert!(kept.contains("\r\nX-APPLE-SORT-ORDER:731\r\n"));

        let removed = update(&ics, None, "", None, S);
        assert_eq!(parse(&removed).unwrap().description, "");
        assert_eq!(removed.matches("DESCRIPTION:").count(), 1);
        assert!(removed.contains(VALARM));

        let long = "Grüße äöü ß, ".repeat(16);
        let folded = update(&ics, None, &long, None, S);
        assert!(folded.split("\r\n").all(|l| l.len() <= 75));
        assert_eq!(parse(&folded).unwrap().description, long);

        let renamed = update(&ics, Some("550g Mandeln"), "", None, S);
        assert_eq!(parse(&renamed).unwrap().summary, "550g Mandeln");
        // the VTODO SUMMARY + the untouched VALARM one
        assert_eq!(renamed.matches("SUMMARY:").count(), 2);
        assert!(renamed.contains(VALARM));
    }

    #[test]
    fn new_todo_parses_back_open() {
        let summary = "Rispen, Strauch; Bio äöü".repeat(5);
        let ics = new_todo("listyeet-1", &summary, S);
        let p = parse(&ics).unwrap();
        assert_eq!((p.uid.as_str(), p.summary.as_str(), p.done), ("listyeet-1", summary.as_str(), false));
        assert!(ics.split("\r\n").all(|l| l.len() <= 75));
    }

    #[test]
    fn stamps() {
        assert_eq!(utc_stamp(0), "19700101T000000Z");
        assert_eq!(utc_stamp(951_782_400), "20000229T000000Z");
        assert_eq!(utc_stamp(1_767_323_045), "20260102T030405Z");
    }
}
