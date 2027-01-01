//! Rule set (categories > subcategories > items), todo placement, notes labels and the view.

use std::collections::{HashMap, HashSet};

use regex::{Regex, RegexBuilder};
use serde::{Deserialize, Serialize};

use crate::Problem;
use crate::amount;
use crate::caldav::Todo;
use crate::metadata::MetaView;

#[derive(Serialize, Deserialize, Clone)]
pub struct Rules {
    pub categories: Vec<Category>,
    /// List order = match priority.
    pub items: Vec<Item>,
    /// Units for merging amounts besides the built-in ones: `[singular, plural]`, plural optional.
    #[serde(default = "default_units")]
    pub units: Vec<Vec<String>>,
    /// Title of the metadata list in the ⋮ menu and above the list; empty = the UI's default ("Metadata").
    #[serde(default)]
    pub metadata_title: String,
}

impl Default for Rules {
    fn default() -> Rules {
        Rules { categories: Vec::new(), items: Vec::new(), units: default_units(), metadata_title: String::new() }
    }
}

fn default_units() -> Vec<Vec<String>> {
    vec![vec!["Glas".into(), "Gläser".into()], vec!["Pck".into()]]
}

#[derive(Serialize, Deserialize, Clone)]
pub struct Category {
    pub id: u32,
    pub name: String,
    /// Display order.
    pub subcategories: Vec<Subcategory>,
}

/// Owned by one category; `items` in display order.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Subcategory {
    pub name: String,
    pub items: Vec<u32>,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct Item {
    pub id: u32,
    pub name: String,
    pub regex: String,
}

/// Rules saved by 0.1.0: categories referenced today's items (then called subcategories) directly.
#[derive(Deserialize)]
struct Legacy {
    categories: Vec<LegacyCategory>,
    subcategories: Vec<Item>,
}

#[derive(Deserialize)]
struct LegacyCategory {
    id: u32,
    name: String,
    subcategories: Vec<u32>,
}

#[derive(Clone, Debug)]
pub struct Matcher {
    /// Item regexes in priority order.
    items: Vec<(u32, Regex)>,
    pub amount: amount::Units,
}

/// Indices into `Rules::categories` and that category's `subcategories`.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Place {
    pub category: usize,
    pub subcategory: usize,
}

pub struct Target {
    pub at: Place,
    /// Position of the matched item within its subcategory.
    pub rank: usize,
    /// Next category carrying the item, in rotation order.
    pub next: Option<Place>,
}

#[derive(Serialize)]
pub struct View {
    pub error: Option<Problem>,
    pub categories: Vec<CategoryView>,
    pub unsorted: Vec<TodoView>,
    /// Product names (amount and "?" dropped) of open todos no item matches, deduplicated, alphabetical: suggestions for new items.
    pub unknown: Vec<String>,
    /// Number of completed todos on the server, also when the view does not include them (menu entry "Delete completed").
    pub done_count: usize,
    /// Only in the reply to `/api/add` and `/api/rename`: the todo the new or renamed one ended up as.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub added: Option<Added>,
    /// The metadata list; only when `caldav_metadata_url` is set.
    pub metadata: Option<MetaView>,
}

#[derive(Serialize)]
pub struct Added {
    pub uid: String,
    /// The todo was merged into another one (`uid` is that one).
    pub merged: bool,
}

#[derive(Serialize)]
pub struct CategoryView {
    pub id: u32,
    pub name: String,
    pub sections: Vec<Section>,
}

#[derive(Serialize)]
pub struct Section {
    pub name: String,
    pub todos: Vec<TodoView>,
}

#[derive(Serialize)]
pub struct TodoView {
    pub uid: String,
    pub summary: String,
    pub next_category: Option<u32>,
    pub done: bool,
    #[serde(skip)]
    rank: usize,
    #[serde(skip)]
    sort_order: Option<i64>,
}

/// Parses saved rules. A 0.1.0 file gets one subcategory per non-empty category, named like the category.
pub fn load(bytes: &[u8]) -> serde_json::Result<Rules> {
    serde_json::from_slice(bytes).or_else(|e| {
        let legacy: Legacy = serde_json::from_slice(bytes).map_err(|_| e)?;
        let categories = legacy
            .categories
            .into_iter()
            .map(|c| Category {
                subcategories: if c.subcategories.is_empty() {
                    Vec::new()
                } else {
                    vec![Subcategory { name: c.name.clone(), items: c.subcategories }]
                },
                id: c.id,
                name: c.name,
            })
            .collect();
        Ok(Rules { categories, items: legacy.subcategories, ..Rules::default() })
    })
}

/// Validates the rules (names and units already trimmed) and compiles the regexes in priority order.
pub fn compile(rules: &Rules) -> Result<Matcher, Problem> {
    if rules.units.iter().any(|u| u.is_empty() || u.iter().any(String::is_empty)) {
        return Err(Problem::new("unit_empty", []));
    }
    let mut item_ids = HashSet::new();
    let mut matcher = Vec::with_capacity(rules.items.len());
    for item in &rules.items {
        if item.name.is_empty() {
            return Err(Problem::new("name_empty", []));
        }
        if !item_ids.insert(item.id) {
            return Err(Problem::new("duplicate_id", [("id", item.id.to_string())]));
        }
        if item.regex.is_empty() {
            return Err(Problem::new("regex_empty", [("name", item.name.clone())]));
        }
        let re = RegexBuilder::new(&item.regex)
            .case_insensitive(true)
            .build()
            .map_err(|e| Problem::new("regex_invalid", [("name", item.name.clone()), ("detail", e.to_string())]))?;
        matcher.push((item.id, re));
    }
    let (mut ids, mut names) = (HashSet::new(), HashSet::new());
    for c in &rules.categories {
        if c.name.is_empty() {
            return Err(Problem::new("name_empty", []));
        }
        if !ids.insert(c.id) {
            return Err(Problem::new("duplicate_id", [("id", c.id.to_string())]));
        }
        if !names.insert(c.name.as_str()) {
            return Err(Problem::new("duplicate_category_name", [("name", c.name.clone())]));
        }
        if c.name.contains(" > ") {
            return Err(Problem::new("category_name_separator", [("name", c.name.clone())]));
        }
        // an item sits in at most one subcategory per category
        let mut seen = HashSet::new();
        for s in &c.subcategories {
            if s.name.is_empty() {
                return Err(Problem::new("name_empty", []));
            }
            for &item in &s.items {
                let problem = |code| Problem::new(code, [("name", c.name.clone()), ("id", item.to_string())]);
                if !item_ids.contains(&item) {
                    return Err(problem("unknown_item"));
                }
                if !seen.insert(item) {
                    return Err(problem("duplicate_item"));
                }
            }
        }
    }
    Ok(Matcher { items: matcher, amount: amount::Units::new(&rules.units) })
}

/// First matching item in priority order.
pub fn item_of(m: &Matcher, summary: &str) -> Option<u32> {
    m.items.iter().find(|(_, re)| re.is_match(summary)).map(|(id, _)| *id)
}

/// Current place from the notes label (fallback: first category carrying the item) and the next one in rotation.
pub fn target(rules: &Rules, m: &Matcher, todo: &Todo) -> Option<Target> {
    let item = item_of(m, &todo.summary)?;
    let hosts: Vec<(Place, usize)> = rules
        .categories
        .iter()
        .enumerate()
        .filter_map(|(category, c)| {
            c.subcategories.iter().enumerate().find_map(|(subcategory, s)| {
                let rank = s.items.iter().position(|&i| i == item)?;
                Some((Place { category, subcategory }, rank))
            })
        })
        .collect();
    let current = label_category(&todo.description);
    let cur = hosts
        .iter()
        .position(|(p, _)| Some(rules.categories[p.category].name.as_str()) == current)
        .unwrap_or(0);
    let &(at, rank) = hosts.get(cur)?;
    Some(Target { at, rank, next: (hosts.len() > 1).then(|| hosts[(cur + 1) % hosts.len()].0) })
}

/// `<category> > <subcategory>`
pub fn label(rules: &Rules, at: Place) -> String {
    let c = &rules.categories[at.category];
    format!("{} > {}", c.name, c.subcategories[at.subcategory].name)
}

/// The first notes line is listyeet's label iff it contains ` > `.
fn split_label(description: &str) -> (Option<&str>, &str) {
    let (first, rest) = description.split_once('\n').unwrap_or((description, ""));
    if first.contains(" > ") { (Some(first), rest) } else { (None, description) }
}

pub fn label_category(description: &str) -> Option<&str> {
    let (label, _) = split_label(description);
    label.and_then(|l| l.split_once(" > ")).map(|(category, _)| category.trim())
}

/// Replaces (or with `None` removes) the label line, keeping all other note lines.
pub fn with_label(description: &str, label: Option<&str>) -> String {
    let (_, rest) = split_label(description);
    match label {
        Some(l) if rest.is_empty() => l.to_string(),
        Some(l) => format!("{l}\n{rest}"),
        None => rest.to_string(),
    }
}

/// `todos` open and completed; a completed one comes after the open ones of its section and is never moved or suggested.
pub fn view<'a>(rules: &Rules, m: &Matcher, todos: impl IntoIterator<Item = &'a Todo>) -> View {
    let mut categories: Vec<CategoryView> = rules
        .categories
        .iter()
        .map(|c| CategoryView {
            id: c.id,
            name: c.name.clone(),
            sections: c.subcategories.iter().map(|s| Section { name: s.name.clone(), todos: Vec::new() }).collect(),
        })
        .collect();
    let mut unsorted = Vec::new();
    let mut unknown: Vec<String> = Vec::new();
    for todo in todos {
        let target = target(rules, m, todo);
        let row = TodoView {
            uid: todo.uid.clone(),
            summary: todo.summary.clone(),
            next_category: target.as_ref().filter(|_| !todo.done).and_then(|t| Some(rules.categories[t.next?.category].id)),
            done: todo.done,
            rank: target.as_ref().map_or(0, |t| t.rank),
            sort_order: todo.sort_order,
        };
        match target {
            Some(t) => categories[t.at.category].sections[t.at.subcategory].todos.push(row),
            None => {
                // unsorted because no item matches, not because its item is in no category
                if !todo.done && item_of(m, &todo.summary).is_none() {
                    let name = m.amount.product(&todo.summary);
                    if !name.is_empty() {
                        unknown.push(name);
                    }
                }
                unsorted.push(row);
            }
        }
    }
    let sort = |todos: &mut Vec<TodoView>| todos.sort_by_cached_key(|t| (t.done, t.rank, t.summary.to_lowercase(), t.uid.clone()));
    for c in &mut categories {
        c.sections.retain(|s| !s.todos.is_empty());
        c.sections.iter_mut().for_each(|s| sort(&mut s.todos));
    }
    sort(&mut unsorted);
    unknown.sort_by_cached_key(|s| s.to_lowercase());
    unknown.dedup_by(|a, b| a.to_lowercase() == b.to_lowercase());
    View { error: None, categories, unsorted, unknown, done_count: 0, added: None, metadata: None }
}

/// Gap between the sort orders listyeet assigns, so todos added later fit in between.
const STEP: i64 = 1024;

/// uid -> X-APPLE-SORT-ORDER, ascending in display order across all categories, then unsorted.
/// Every rewrite races with a check-off in another client, which Apple Reminders undoes on the conflict. So current values
/// that already ascend stay (a completed todo rewrites nothing) and the others are fitted into the gaps between them (an
/// added or moved todo rewrites only itself); all are renumbered in steps of STEP only when a gap is too narrow.
pub fn sort_orders(view: &View) -> HashMap<String, i64> {
    let rows: Vec<&TodoView> =
        view.categories.iter().flat_map(|c| &c.sections).flat_map(|s| &s.todos).chain(&view.unsorted).collect();
    let current: Vec<Option<i64>> = rows.iter().map(|t| t.sort_order.filter(|&n| n > 0)).collect();
    let orders = keep_ascending(&current).unwrap_or_else(|| (1..=rows.len() as i64).map(|n| n * STEP).collect());
    rows.iter().zip(orders).map(|(t, n)| (t.uid.clone(), n)).collect()
}

/// Keeps the longest strictly ascending run of `current` values and fits the others in between, after the last one in
/// steps of STEP; None if a gap is too narrow.
fn keep_ascending(current: &[Option<i64>]) -> Option<Vec<i64>> {
    // (length, predecessor) of the longest ascending run ending at each value; O(n²), lists are short
    let mut runs: Vec<(usize, Option<usize>)> = vec![(0, None); current.len()];
    for (i, &v) in current.iter().enumerate() {
        let Some(v) = v else { continue };
        let mut best = (1, None);
        for (j, &w) in current[..i].iter().enumerate() {
            if w.is_some_and(|w| w < v) && runs[j].0 >= best.0 {
                best = (runs[j].0 + 1, Some(j));
            }
        }
        runs[i] = best;
    }
    let mut kept = vec![false; current.len()];
    let mut at = (0..current.len()).filter(|&i| runs[i].0 > 0).max_by_key(|&i| runs[i].0);
    while let Some(i) = at {
        kept[i] = true;
        at = runs[i].1;
    }
    let mut out = Vec::with_capacity(current.len());
    let (mut lo, mut start) = (0_i64, 0);
    for end in (0..current.len()).filter(|&i| kept[i]).chain([current.len()]) {
        let gap = (end - start) as i64;
        let Some(hi) = current.get(end).copied().flatten() else {
            for k in 1..=gap {
                out.push(lo.checked_add(STEP.checked_mul(k)?)?);
            }
            break;
        };
        if hi - lo <= gap {
            return None;
        }
        out.extend((1..=gap).map(|k| lo + (i128::from(hi - lo) * i128::from(k) / i128::from(gap + 1)) as i64));
        out.push(hi);
        (lo, start) = (hi, end + 1);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sub(name: &str, items: &[u32]) -> Subcategory {
        Subcategory { name: name.into(), items: items.to_vec() }
    }

    fn item(id: u32, name: &str, regex: &str) -> Item {
        Item { id, name: name.into(), regex: regex.into() }
    }

    fn rules() -> Rules {
        let cat = |id, name: &str, subcategories| Category { id, name: name.into(), subcategories };
        Rules {
            categories: vec![
                cat(1, "Aldi", vec![sub("Gemüse", &[10, 12]), sub("Kühlregal", &[11])]),
                cat(2, "DM", vec![]),
                cat(3, "Rewe", vec![sub("Molkerei", &[11])]),
            ],
            items: vec![item(10, "Tomaten", "tomate"), item(11, "Quark", "quark"), item(12, "Gurken", "gurke")],
            ..Rules::default()
        }
    }

    fn todo(summary: &str, description: &str) -> Todo {
        Todo {
            uid: summary.into(),
            summary: summary.into(),
            description: description.into(),
            sort_order: None,
            done: false,
            href: String::new(),
            etag: String::new(),
            ics: String::new(),
        }
    }

    fn todos(quark_description: &str) -> Vec<Todo> {
        vec![
            todo("Strauchtomaten", ""),
            todo("QUARK", quark_description),
            todo("Klopapier", ""),
            todo("Bio-Gurke", ""),
            todo("Rispentomaten", ""),
        ]
    }

    /// (category name, [(section name, [(summary, next category id)])])
    fn shape(v: &View) -> Vec<(&str, Vec<(&str, Vec<(&str, Option<u32>)>)>)> {
        v.categories
            .iter()
            .map(|c| {
                let sections = c
                    .sections
                    .iter()
                    .map(|s| (s.name.as_str(), s.todos.iter().map(|t| (t.summary.as_str(), t.next_category)).collect()))
                    .collect();
                (c.name.as_str(), sections)
            })
            .collect()
    }

    #[test]
    fn places_by_item_order_then_name() {
        let r = rules();
        let m = compile(&r).unwrap();
        let v = view(&r, &m, &todos(""));
        assert_eq!(
            shape(&v),
            vec![
                (
                    "Aldi",
                    vec![
                        ("Gemüse", vec![("Rispentomaten", None), ("Strauchtomaten", None), ("Bio-Gurke", None)]),
                        ("Kühlregal", vec![("QUARK", Some(3))]),
                    ]
                ),
                ("DM", vec![]),
                ("Rewe", vec![]),
            ]
        );
        assert_eq!(v.unsorted.iter().map(|t| t.summary.as_str()).collect::<Vec<_>>(), ["Klopapier"]);
        assert_eq!(v.unknown, ["Klopapier"]);
        let t = target(&r, &m, &todo("QUARK", "")).unwrap();
        assert_eq!(label(&r, t.at), "Aldi > Kühlregal");
        assert_eq!(label(&r, t.next.unwrap()), "Rewe > Molkerei");
    }

    #[test]
    fn label_selects_category() {
        let r = rules();
        let m = compile(&r).unwrap();
        let v = view(&r, &m, &todos("Rewe > Molkerei\n2 Packungen"));
        assert_eq!(shape(&v)[0].1.len(), 1);
        assert_eq!(shape(&v)[2], ("Rewe", vec![("Molkerei", vec![("QUARK", Some(1))])]));

        let v = view(&r, &m, &todos("DM > Quark"));
        assert_eq!(shape(&v)[0].1[1], ("Kühlregal", vec![("QUARK", Some(3))]));
        assert!(shape(&v)[2].1.is_empty());
    }

    #[test]
    fn with_label_keeps_other_lines() {
        assert_eq!(with_label("2 Packungen", Some("Aldi > Quark")), "Aldi > Quark\n2 Packungen");
        assert_eq!(with_label("Rewe > Quark\n2 Packungen", Some("Aldi > Quark")), "Aldi > Quark\n2 Packungen");
        assert_eq!(with_label("Aldi > Quark", None), "");
        assert_eq!(with_label("Aldi > Quark\nweich", None), "weich");
        assert_eq!(with_label("", Some("X > Y")), "X > Y");
    }

    #[test]
    fn unknown_lists_unmatched_products() {
        let mut r = rules();
        r.items.push(item(13, "Brot", "brot")); // known, but in no subcategory
        let m = compile(&r).unwrap();
        let list = ["2 Haferdrink?", "haferdrink", "Klopapier", "Quark?", "Brot", "?"].map(|s| todo(s, ""));
        assert_eq!(view(&r, &m, &list).unknown, ["Haferdrink", "Klopapier"]);
    }

    #[test]
    fn completed_todos_follow_open_ones() {
        let r = rules();
        let m = compile(&r).unwrap();
        let done = |s: &str| Todo { done: true, ..todo(s, "") };
        let v = view(&r, &m, &[done("Cherrytomaten"), todo("Strauchtomaten", ""), done("Quark"), done("Klopapier")]);
        // Quark: not movable to Rewe
        assert_eq!(
            shape(&v)[0],
            ("Aldi", vec![("Gemüse", vec![("Strauchtomaten", None), ("Cherrytomaten", None)]), ("Kühlregal", vec![("Quark", None)])])
        );
        assert!(v.categories[0].sections[0].todos[1].done && v.unsorted[0].done);
        assert!(v.unknown.is_empty());
    }

    #[test]
    fn first_matching_item_wins() {
        let r = Rules { items: vec![item(1, "Dosentomaten", "dose"), item(2, "Tomaten", "tomate")], ..Rules::default() };
        assert_eq!(item_of(&compile(&r).unwrap(), "Dosentomaten"), Some(1));
    }

    #[test]
    fn compile_reports_problems() {
        let mut r = rules();
        r.items[0].regex = "(".into();
        let p = compile(&r).unwrap_err();
        assert_eq!((p.code, p.params["name"].as_str()), ("regex_invalid", "Tomaten"));

        let mut r = rules();
        r.categories[1].subcategories = vec![sub("Drogerie", &[99])];
        let p = compile(&r).unwrap_err();
        assert_eq!(p, Problem::new("unknown_item", [("name", "DM".into()), ("id", "99".into())]));

        let mut r = rules();
        r.categories[0].subcategories[1].items.push(10);
        let p = compile(&r).unwrap_err();
        assert_eq!(p, Problem::new("duplicate_item", [("name", "Aldi".into()), ("id", "10".into())]));

        let mut r = rules();
        r.categories[2].subcategories[0].name = String::new();
        assert_eq!(compile(&r).unwrap_err().code, "name_empty");

        let mut r = rules();
        r.categories[1].name = "Aldi".into();
        assert_eq!(compile(&r).unwrap_err().code, "duplicate_category_name");

        let mut r = rules();
        r.categories[1].name = "A > B".into();
        assert_eq!(compile(&r).unwrap_err().code, "category_name_separator");

        let mut r = rules();
        r.units.push(vec!["Dose".into(), String::new()]);
        assert_eq!(compile(&r).unwrap_err().code, "unit_empty");
        r.units = vec![vec![]];
        assert_eq!(compile(&r).unwrap_err().code, "unit_empty");
    }

    #[test]
    fn sort_orders_follow_display_order() {
        let r = rules();
        let m = compile(&r).unwrap();
        let orders = |todos: &[Todo]| {
            let o = sort_orders(&view(&r, &m, todos));
            todos.iter().map(|t| (t.summary.clone(), o[&t.uid])).collect::<HashMap<_, _>>()
        };
        let o = orders(&todos(""));
        assert_eq!(
            [o["Rispentomaten"], o["Strauchtomaten"], o["Bio-Gurke"], o["QUARK"], o["Klopapier"]],
            [1, 2, 3, 4, 5].map(|n| n * STEP)
        );

        let mut list = todos("Rewe > Molkerei");
        list.push(todo("Cherrytomaten", ""));
        let o = orders(&list);
        assert_eq!(
            [o["Cherrytomaten"], o["Rispentomaten"], o["Strauchtomaten"], o["Bio-Gurke"], o["QUARK"], o["Klopapier"]],
            [1, 2, 3, 4, 5, 6].map(|n| n * STEP)
        );
    }

    #[test]
    fn sort_orders_keep_ascending_values() {
        let r = rules();
        let m = compile(&r).unwrap();
        let orders = |list: &[(&str, Option<i64>)]| {
            let todos: Vec<Todo> = list.iter().map(|&(s, n)| Todo { sort_order: n, ..todo(s, "") }).collect();
            let o = sort_orders(&view(&r, &m, &todos));
            list.iter().map(|(s, _)| o[*s]).collect::<Vec<_>>()
        };
        // a completed todo (Strauchtomaten) leaves a gap: nothing is rewritten
        assert_eq!(orders(&[("Rispentomaten", Some(1024)), ("Bio-Gurke", Some(3072)), ("QUARK", Some(4096))]), [1024, 3072, 4096]);
        // an added todo goes into the gap, its neighbours keep their values
        assert_eq!(orders(&[("Rispentomaten", Some(1024)), ("Strauchtomaten", None), ("Bio-Gurke", Some(3072))]), [1024, 2048, 3072]);
        // the one out of place is the only one rewritten
        assert_eq!(
            orders(&[("Rispentomaten", Some(1024)), ("Bio-Gurke", Some(2048)), ("QUARK", Some(1)), ("Klopapier", Some(4096))]),
            [1024, 2048, 3072, 4096]
        );
        // no room between dense values: everything is renumbered in steps
        assert_eq!(orders(&[("Rispentomaten", Some(1)), ("Strauchtomaten", None), ("Bio-Gurke", Some(2))]), [1024, 2048, 3072]);
    }

    #[test]
    fn load_migrates_legacy_rules() {
        let legacy = r#"{"categories":[{"id":1,"name":"Aldi","subcategories":[2,1]},{"id":2,"name":"DM","subcategories":[]}],
            "subcategories":[{"id":1,"name":"Tomaten","regex":"tomate"},{"id":2,"name":"Apfel","regex":"äpfel"}]}"#;
        let r = load(legacy.as_bytes()).unwrap();
        assert_eq!(r.items.iter().map(|i| (i.id, i.name.as_str(), i.regex.as_str())).collect::<Vec<_>>(), [
            (1, "Tomaten", "tomate"),
            (2, "Apfel", "äpfel")
        ]);
        assert_eq!(r.categories[0].subcategories, [sub("Aldi", &[2, 1])]);
        assert!(r.categories[1].subcategories.is_empty());
        assert_eq!(r.units, default_units());
        compile(&r).unwrap();

        // rules saved before configurable units get the default ones
        assert_eq!(load(br#"{"categories":[],"items":[]}"#).unwrap().units, [vec!["Glas", "Gläser"], vec!["Pck"]]);
        // rules saved before the metadata title get the UI's default one
        assert_eq!(load(br#"{"categories":[],"items":[]}"#).unwrap().metadata_title, "");
        assert_eq!(load(br#"{"categories":[],"items":[],"metadata_title":"Haushalt"}"#).unwrap().metadata_title, "Haushalt");
        let r = load(br#"{"categories":[],"items":[],"units":[["Dose","Dosen"]]}"#).unwrap();
        assert_eq!(compile(&r).unwrap().amount.product("2 Dosen Mais"), "Mais");

        let current = serde_json::to_vec(&rules()).unwrap();
        assert_eq!(load(&current).unwrap().categories[0].subcategories, rules().categories[0].subcategories);

        // a corrupt file reports the current format's error
        assert!(load(b"{\"categories\":[]}").err().unwrap().to_string().contains("items"));
    }
}
