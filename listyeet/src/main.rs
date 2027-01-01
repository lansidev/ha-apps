mod amount;
mod caldav;
mod ical;
mod metadata;
mod rules;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt;
use std::fs;
use std::io::{ErrorKind, Read};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::process::exit;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use tiny_http::{Header, Method, Request, Response, Server};

use caldav::{Client, Todo, WriteError};
use rules::{Matcher, Rules, View};

/// User-facing error; the UI translates `code` and fills in `params`.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Problem {
    pub code: &'static str,
    pub params: BTreeMap<&'static str, String>,
}

impl Problem {
    pub fn new<const N: usize>(code: &'static str, params: [(&'static str, String); N]) -> Problem {
        Problem { code, params: BTreeMap::from(params) }
    }
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(self.code)?;
        for (k, v) in &self.params {
            write!(f, " {k}={v}")?;
        }
        Ok(())
    }
}

const OPTIONS_PATH: &str = "/data/options.json";
const RULES_PATH: &str = "/data/listyeet.json";
const INDEX: &str = include_str!("index.html");
const JSON: &str = "application/json";
const TEXT: &str = "text/plain; charset=utf-8";
/// Supervisor ingress proxy.
const INGRESS: IpAddr = IpAddr::V4(Ipv4Addr::new(172, 30, 32, 2));

#[derive(Deserialize)]
struct Options {
    caldav_url: String,
    /// Optional second list, shown as a plain checklist (⋮ menu). HA omits an unset optional option.
    #[serde(default)]
    caldav_metadata_url: Option<String>,
    username: String,
    password: String,
}

struct State {
    rules: Rules,
    matcher: Matcher,
    items: Vec<Todo>,
    /// Completed todos, only shown on request.
    done: Vec<Todo>,
    error: Option<Problem>,
    /// Todos of the metadata list, open and completed.
    meta: Vec<Todo>,
    meta_error: Option<Problem>,
}

/// Lock rule: never hold `state` during HTTP or `sync`; `sync` takes `sync_lock` first, then `state` briefly.
struct App {
    client: Client,
    /// `None` without `caldav_metadata_url`.
    meta_client: Option<Client>,
    state: Mutex<State>,
    /// Held for a whole sync; uids of todos merged into another one whose DELETE has not succeeded yet. They are never shown, merged or relabeled again.
    sync_lock: Mutex<HashSet<String>>,
}

/// (status, content type, body)
type Reply = (u16, &'static str, Vec<u8>);
type Failure = (u16, Problem);

fn main() {
    let options: Options = match fs::read(OPTIONS_PATH) {
        Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|e| die(format!("{OPTIONS_PATH}: {e}"))),
        Err(e) => die(format!("{OPTIONS_PATH}: {e}")),
    };
    let rules: Rules = match fs::read(RULES_PATH) {
        Ok(bytes) => rules::load(&bytes).unwrap_or_else(|e| die(format!("{RULES_PATH} is corrupt: {e}"))),
        Err(e) if e.kind() == ErrorKind::NotFound => Rules::default(),
        Err(e) => die(format!("{RULES_PATH}: {e}")),
    };
    let matcher = rules::compile(&rules).unwrap_or_else(|p| die(format!("{RULES_PATH} has invalid rules: {p}")));
    let meta_url = options.caldav_metadata_url.as_deref().map(str::trim).filter(|u| !u.is_empty());
    let app = Arc::new(App {
        client: Client::new(&options.caldav_url, &options.username, &options.password),
        meta_client: meta_url.map(|u| Client::new(u, &options.username, &options.password)),
        state: Mutex::new(State {
            rules,
            matcher,
            items: Vec::new(),
            done: Vec::new(),
            error: None,
            meta: Vec::new(),
            meta_error: None,
        }),
        sync_lock: Mutex::new(HashSet::new()),
    });

    let background = Arc::clone(&app);
    thread::spawn(move || {
        loop {
            sync(&background);
            sync_meta(&background);
            thread::sleep(Duration::from_secs(15));
        }
    });

    let server = Server::http("0.0.0.0:8099").unwrap_or_else(|e| die(format!("Cannot listen on :8099: {e}")));
    println!("listyeet: listening on :8099, list {}", options.caldav_url);
    if let Some(u) = meta_url {
        println!("listyeet: metadata list {u}");
    }
    for mut req in server.incoming_requests() {
        let (status, content_type, body) = if allowed(req.remote_addr()) {
            route(&app, &mut req).unwrap_or_else(|(status, p)| json(status, &p))
        } else {
            (403, TEXT, b"Forbidden".to_vec())
        };
        let header = Header::from_bytes(&b"Content-Type"[..], content_type.as_bytes()).expect("static header");
        if let Err(e) = req.respond(Response::from_data(body).with_status_code(status).with_header(header)) {
            eprintln!("Response failed: {e}");
        }
    }
}

fn die(message: String) -> ! {
    eprintln!("{message}");
    exit(1)
}

fn allowed(addr: Option<&SocketAddr>) -> bool {
    addr.is_some_and(|a| a.ip().is_loopback() || a.ip() == INGRESS)
}

fn route(app: &App, req: &mut Request) -> Result<Reply, Failure> {
    let (path, query) = req.url().split_once('?').unwrap_or((req.url(), ""));
    // `?done`: the view in the reply includes the completed todos. HA ingress forwards it as `?done=`.
    let (path, with_done) = (path.to_string(), query.split('&').any(|p| p == "done" || p.starts_with("done=")));
    match (req.method(), path.as_str()) {
        (Method::Get, "/") => Ok((200, "text/html; charset=utf-8", INDEX.as_bytes().to_vec())),
        (Method::Get, "/api/view") => Ok(json(200, &current_view(app, with_done))),
        (Method::Get, "/api/rules") => Ok(json(200, &app.state.lock().unwrap().rules)),
        (Method::Put, "/api/rules") => put_rules(app, req),
        (Method::Post, "/api/move") => item_action(app, req, Action::Move, with_done),
        (Method::Post, "/api/complete") => item_action(app, req, Action::Complete, with_done),
        (Method::Post, "/api/reopen") => item_action(app, req, Action::Reopen, with_done),
        (Method::Post, "/api/confirm") => item_action(app, req, Action::Confirm, with_done),
        (Method::Post, "/api/rename") => item_action(app, req, Action::Rename, with_done),
        (Method::Post, "/api/add") => add(app, req, with_done),
        (Method::Post, "/api/clear-done") => clear_done(app, with_done),
        (Method::Post, "/api/meta/complete") => meta_action(app, req, true, with_done),
        (Method::Post, "/api/meta/reopen") => meta_action(app, req, false, with_done),
        (Method::Post, "/api/meta/add") => meta_add(app, req, with_done),
        _ => Ok((404, TEXT, b"Not found".to_vec())),
    }
}

fn json(status: u16, value: &impl Serialize) -> Reply {
    (status, JSON, serde_json::to_vec(value).expect("serializable"))
}

fn body<T: DeserializeOwned>(req: &mut Request) -> Result<T, Failure> {
    serde_json::from_reader(req.as_reader().take(1 << 20))
        .map_err(|e| (400, Problem::new("bad_request", [("detail", e.to_string())])))
}

fn now_stamp() -> String {
    ical::utc_stamp(SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs()))
}

/// The open todos; `with_done` adds the completed ones.
fn current_view(app: &App, with_done: bool) -> View {
    let state = app.state.lock().unwrap();
    let done: &[Todo] = if with_done { &state.done } else { &[] };
    let mut view = rules::view(&state.rules, &state.matcher, state.items.iter().chain(done));
    view.error = state.error.clone();
    view.done_count = state.done.len();
    if app.meta_client.is_some() {
        view.metadata = Some(metadata::view(&state.rules.metadata_title, &state.meta, with_done, state.meta_error.clone()));
    }
    view
}

fn put_rules(app: &App, req: &mut Request) -> Result<Reply, Failure> {
    let mut rules: Rules = body(req)?;
    for c in &mut rules.categories {
        c.name = c.name.trim().to_string();
        for s in &mut c.subcategories {
            s.name = s.name.trim().to_string();
        }
    }
    for item in &mut rules.items {
        item.name = item.name.trim().to_string();
    }
    rules.metadata_title = rules.metadata_title.trim().to_string();
    for u in &mut rules.units {
        u.iter_mut().for_each(|s| *s = s.trim().to_string());
        // an empty plural (the UI's blank field) means none
        if u.len() == 2 && u[1].is_empty() {
            u.pop();
        }
    }
    let matcher = rules::compile(&rules).map_err(|p| (400, p))?;
    save(&rules).map_err(|e| (500, Problem::new("save_failed", [("detail", e.to_string())])))?;
    let mut state = app.state.lock().unwrap();
    state.rules = rules;
    state.matcher = matcher;
    Ok((204, TEXT, Vec::new()))
}

fn save(rules: &Rules) -> std::io::Result<()> {
    let tmp = format!("{RULES_PATH}.tmp");
    fs::write(&tmp, serde_json::to_vec_pretty(rules)?)?;
    fs::rename(&tmp, RULES_PATH)
}

#[derive(Deserialize)]
struct ItemBody {
    uid: String,
    /// Only for `/api/rename`: the new title.
    #[serde(default)]
    summary: String,
}

#[derive(Deserialize)]
struct AddBody {
    summary: String,
}

/// Creates an open todo; the sync right after merges, labels and sorts it like any other.
/// The reply's view names in `added` the todo it ended up as, so the UI can say where that is.
fn add(app: &App, req: &mut Request, with_done: bool) -> Result<Reply, Failure> {
    let AddBody { summary } = body(req)?;
    let summary = summary.trim();
    if summary.is_empty() {
        return Err((400, Problem::new("name_empty", [])));
    }
    // unique: requests are handled one at a time, and other clients use UUIDs
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    let uid = format!("listyeet-{nanos:x}");
    app.client.create(&uid, &ical::new_todo(&uid, summary, &now_stamp())).map_err(|p| (502, p))?;
    let merged = sync(app);
    let mut view = current_view(app, with_done);
    let into = merged_into(&merged, &uid);
    view.added = Some(rules::Added { merged: into != uid, uid: into });
    Ok(json(200, &view))
}

/// Follows absorbed -> survivor links to the todo `uid` now lives in (itself if it was not merged).
fn merged_into(merged: &HashMap<String, String>, uid: &str) -> String {
    let mut at = uid;
    // bounded: a merge never absorbs its own survivor, but a cycle must not hang a request
    for _ in 0..merged.len() {
        match merged.get(at) {
            Some(next) => at = next,
            None => break,
        }
    }
    at.to_string()
}

/// Deletes every completed todo from the server for good (the ones of the last sync).
/// One changed elsewhere since (e.g. reopened on the iPhone: its ETag no longer matches) is kept.
fn clear_done(app: &App, with_done: bool) -> Result<Reply, Failure> {
    let done: Vec<(String, String)> = app.state.lock().unwrap().done.iter().map(|t| (t.href.clone(), t.etag.clone())).collect();
    let mut problem = None;
    for (href, etag) in &done {
        match app.client.delete(href, etag) {
            Ok(()) | Err(WriteError::Conflict) => {}
            Err(WriteError::Other(p)) => problem = Some(p),
        }
    }
    sync(app);
    match problem {
        Some(p) => Err((502, p)),
        None => Ok(json(200, &current_view(app, with_done))),
    }
}

fn meta_client(app: &App) -> Result<&Client, Failure> {
    app.meta_client.as_ref().ok_or((404, Problem::new("not_found", [])))
}

/// Creates an open todo on the metadata list; no merging, labels or sort order there.
fn meta_add(app: &App, req: &mut Request, with_done: bool) -> Result<Reply, Failure> {
    let client = meta_client(app)?;
    let AddBody { summary } = body(req)?;
    let summary = summary.trim();
    if summary.is_empty() {
        return Err((400, Problem::new("name_empty", [])));
    }
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    let uid = format!("listyeet-{nanos:x}");
    client.create(&uid, &ical::new_todo(&uid, summary, &now_stamp())).map_err(|p| (502, p))?;
    sync_meta(app);
    Ok(json(200, &current_view(app, with_done)))
}

/// Checks a todo of the metadata list off (`complete`) or reopens it.
fn meta_action(app: &App, req: &mut Request, complete: bool, with_done: bool) -> Result<Reply, Failure> {
    let client = meta_client(app)?;
    let ItemBody { uid, .. } = body(req)?;
    let stamp = now_stamp();
    let (href, etag, ics) = {
        let state = app.state.lock().unwrap();
        let todo = state.meta.iter().find(|t| t.uid == uid && t.done != complete).ok_or((404, Problem::new("not_found", [])))?;
        let ics = if complete { ical::complete(&todo.ics, &stamp) } else { ical::reopen(&todo.ics, &stamp) };
        (todo.href.clone(), todo.etag.clone(), ics)
    };
    let result = client.put(&href, &etag, &ics);
    sync_meta(app);
    match result {
        Ok(()) => Ok(json(200, &current_view(app, with_done))),
        Err(WriteError::Conflict) => Err((409, Problem::new("conflict", []))),
        Err(WriteError::Other(p)) => Err((502, p)),
    }
}

/// Fetches the metadata list as it is; nothing is rewritten there.
fn sync_meta(app: &App) {
    let Some(client) = &app.meta_client else { return };
    let result = client.fetch();
    let mut state = app.state.lock().unwrap();
    let problem = match result {
        Ok(todos) => {
            state.meta = todos;
            None
        }
        Err(p) => Some(p),
    };
    match &problem {
        Some(p) if state.meta_error.as_ref() != Some(p) => eprintln!("Metadata sync failed: {p}"),
        None if state.meta_error.is_some() => eprintln!("Metadata sync recovered"),
        _ => {}
    }
    state.meta_error = problem;
}

enum Action {
    Move,
    Complete,
    Reopen,
    /// Removes the "?" from the title.
    Confirm,
    /// Sets the title to the request's `summary`.
    Rename,
}

fn item_action(app: &App, req: &mut Request, action: Action, with_done: bool) -> Result<Reply, Failure> {
    let ItemBody { uid, summary } = body(req)?;
    let stamp = now_stamp();
    let (href, etag, ics) = {
        let state = app.state.lock().unwrap();
        let todos = if matches!(action, Action::Reopen) { &state.done } else { &state.items };
        let todo = todos.iter().find(|t| t.uid == uid).ok_or((404, Problem::new("not_found", [])))?;
        let ics = match action {
            Action::Complete => ical::complete(&todo.ics, &stamp),
            Action::Reopen => ical::reopen(&todo.ics, &stamp),
            Action::Move => {
                let next = rules::target(&state.rules, &state.matcher, todo).and_then(|t| t.next);
                let Some(next) = next else {
                    return Err((409, Problem::new("not_movable", [])));
                };
                let label = rules::label(&state.rules, next);
                ical::update(&todo.ics, None, &rules::with_label(&todo.description, Some(&label)), None, &stamp)
            }
            Action::Confirm => {
                let summary = amount::confirmed(&todo.summary);
                if summary.is_empty() {
                    return Err((400, Problem::new("name_empty", [])));
                }
                ical::update(&todo.ics, Some(&summary), &todo.description, None, &stamp)
            }
            Action::Rename => {
                let summary = summary.trim();
                if summary.is_empty() {
                    return Err((400, Problem::new("name_empty", [])));
                }
                ical::update(&todo.ics, Some(summary), &todo.description, None, &stamp)
            }
        };
        (todo.href.clone(), todo.etag.clone(), ics)
    };
    match app.client.put(&href, &etag, &ics) {
        Ok(()) => {
            let merged = sync(app);
            let mut view = current_view(app, with_done);
            // a new title can move the todo to another category or merge it into another todo
            if matches!(action, Action::Rename) {
                let into = merged_into(&merged, &uid);
                view.added = Some(rules::Added { merged: into != uid, uid: into });
            }
            Ok(json(200, &view))
        }
        Err(WriteError::Conflict) => {
            sync(app);
            Err((409, Problem::new("conflict", [])))
        }
        Err(WriteError::Other(p)) => Err((502, p)),
    }
}

/// Fetches the list, merges todos naming the same thing, rewrites labels and sort order where they differ, stores the result.
/// Returns the merges it did: absorbed uid -> survivor uid.
fn sync(app: &App) -> HashMap<String, String> {
    let mut absorbed = app.sync_lock.lock().unwrap();
    let mut merged = HashMap::new();
    let result = fetch_and_fix(app, &mut absorbed, &mut merged);
    let mut state = app.state.lock().unwrap();
    let problem = match result {
        Ok(((items, done), put_problem)) => {
            state.items = items;
            state.done = done;
            put_problem
        }
        Err(p) => Some(p),
    };
    match &problem {
        Some(p) if state.error.as_ref() != Some(p) => eprintln!("Sync failed: {p}"),
        None if state.error.is_some() => eprintln!("Sync recovered"),
        _ => {}
    }
    state.error = problem;
    merged
}

/// (open todos, completed todos)
type Todos = (Vec<Todo>, Vec<Todo>);

/// Ok((todos, last write problem)); Err on fetch failure. Completed todos are never rewritten.
fn fetch_and_fix(
    app: &App,
    absorbed: &mut HashSet<String>,
    merged: &mut HashMap<String, String>,
) -> Result<(Todos, Option<Problem>), Problem> {
    let mut problem = None;
    let stamp = now_stamp();
    let (mut items, mut done) = fetch(app, absorbed, &mut problem)?;
    if merge(app, &items, absorbed, merged, &stamp, &mut problem) {
        (items, done) = fetch(app, absorbed, &mut problem)?;
    }
    let (rules, matcher) = {
        let state = app.state.lock().unwrap();
        (state.rules.clone(), state.matcher.clone())
    };
    let orders = rules::sort_orders(&rules::view(&rules, &matcher, &items));
    let mut wrote = false;
    for todo in &items {
        let label = rules::target(&rules, &matcher, todo).map(|t| rules::label(&rules, t.at));
        let want = rules::with_label(&todo.description, label.as_deref());
        let order = orders[&todo.uid];
        if want.trim_end() == todo.description.trim_end() && todo.sort_order == Some(order) {
            continue;
        }
        match app.client.put(&todo.href, &todo.etag, &ical::update(&todo.ics, None, &want, Some(order), &stamp)) {
            Ok(()) => wrote = true,
            Err(WriteError::Conflict) => {}
            Err(WriteError::Other(p)) => problem = Some(p),
        }
    }
    if wrote {
        (items, done) = fetch(app, absorbed, &mut problem)?;
    }
    Ok(((items, done), problem))
}

/// Open ones sorted by uid (the merge survivor is the first), without absorbed ones, whose DELETE is retried.
fn fetch(app: &App, absorbed: &mut HashSet<String>, problem: &mut Option<Problem>) -> Result<Todos, Problem> {
    let (mut items, done): Todos = app.client.fetch()?.into_iter().partition(|t| !t.done);
    absorbed.retain(|uid| items.iter().any(|t| &t.uid == uid));
    items.retain(|t| {
        if !absorbed.contains(&t.uid) {
            return true;
        }
        match app.client.delete(&t.href, &t.etag) {
            Ok(()) => {
                absorbed.remove(&t.uid);
            }
            Err(WriteError::Conflict) => {}
            Err(WriteError::Other(p)) => *problem = Some(p),
        }
        false
    });
    items.sort_by(|a, b| a.uid.cmp(&b.uid));
    Ok((items, done))
}

/// Sums the amounts of todos naming the same thing into the first one and deletes the others; true if anything was written.
/// Records each absorbed uid with its survivor in `merged`.
fn merge(
    app: &App,
    items: &[Todo],
    absorbed: &mut HashSet<String>,
    merged: &mut HashMap<String, String>,
    stamp: &str,
    problem: &mut Option<Problem>,
) -> bool {
    let mut wrote = false;
    let units = app.state.lock().unwrap().matcher.amount.clone();
    for m in units.merges(&items.iter().map(|t| t.summary.as_str()).collect::<Vec<_>>()) {
        let keep = &items[m.keep];
        let mut notes = keep.description.clone();
        for t in m.absorb.iter().map(|&i| &items[i]) {
            for line in rules::with_label(&t.description, None).lines() {
                if !line.trim().is_empty() && !notes.lines().any(|l| l == line) {
                    if !notes.is_empty() {
                        notes.push('\n');
                    }
                    notes.push_str(line);
                }
            }
        }
        match app.client.put(&keep.href, &keep.etag, &ical::update(&keep.ics, Some(&m.summary), &notes, None, stamp)) {
            Ok(()) => wrote = true,
            Err(WriteError::Conflict) => continue,
            Err(WriteError::Other(p)) => {
                *problem = Some(p);
                continue;
            }
        }
        for t in m.absorb.iter().map(|&i| &items[i]) {
            // recorded before the DELETE: a failed one must never let its amount be counted again
            absorbed.insert(t.uid.clone());
            merged.insert(t.uid.clone(), keep.uid.clone());
            match app.client.delete(&t.href, &t.etag) {
                Ok(()) => {
                    absorbed.remove(&t.uid);
                }
                Err(WriteError::Conflict) => {}
                Err(WriteError::Other(p)) => *problem = Some(p),
            }
        }
    }
    wrote
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merged_into_follows_chains() {
        let merged: HashMap<String, String> =
            [("new", "mid"), ("mid", "old"), ("x", "y")].into_iter().map(|(a, b)| (a.into(), b.into())).collect();
        assert_eq!(merged_into(&merged, "new"), "old");
        assert_eq!(merged_into(&merged, "untouched"), "untouched");
        let cycle: HashMap<String, String> = [("a", "b"), ("b", "a")].into_iter().map(|(a, b)| (a.into(), b.into())).collect();
        assert!(["a", "b"].contains(&merged_into(&cycle, "a").as_str()));
    }
}
