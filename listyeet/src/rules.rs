//! Rule set (categories + subcategories), item placement, notes labels and the view.

use std::collections::{HashMap, HashSet};

use regex::{Regex, RegexBuilder};
use serde::{Deserialize, Serialize};

use crate::Problem;
use crate::caldav::Todo;

#[derive(Serialize, Deserialize, Clone, Default)]
pub struct Rules {
    pub categories: Vec<Category>,
    pub subcategories: Vec<Subcategory>,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct Category {
    pub id: u32,
    pub name: String,
    /// Ordered = display order.
    pub subcategories: Vec<u32>,
}

/// List order = match priority.
#[derive(Serialize, Deserialize, Clone)]
pub struct Subcategory {
    pub id: u32,
    pub name: String,
    pub regex: String,
}

pub type Matcher = Vec<(u32, Regex)>;

/// Where an item sits; indices into `Rules::categories`.
pub struct Target {
    pub category: usize,
    pub next: Option<usize>,
    pub sub: u32,
    pub sub_name: String,
}

#[derive(Serialize)]
pub struct View {
    pub error: Option<Problem>,
    pub categories: Vec<CategoryView>,
    pub unsorted: Vec<ItemView>,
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
    pub items: Vec<ItemView>,
}

#[derive(Serialize)]
pub struct ItemView {
    pub uid: String,
    pub summary: String,
    pub next_category: Option<u32>,
}

/// Validates the rules (names already trimmed) and compiles the regexes in priority order.
pub fn compile(rules: &Rules) -> Result<Matcher, Problem> {
    let mut sub_ids = HashSet::new();
    let mut matcher = Vec::with_capacity(rules.subcategories.len());
    for s in &rules.subcategories {
        if s.name.is_empty() {
            return Err(Problem::new("name_empty", []));
        }
        if !sub_ids.insert(s.id) {
            return Err(Problem::new("duplicate_id", [("id", s.id.to_string())]));
        }
        if s.regex.is_empty() {
            return Err(Problem::new("regex_empty", [("name", s.name.clone())]));
        }
        let re = RegexBuilder::new(&s.regex)
            .case_insensitive(true)
            .build()
            .map_err(|e| Problem::new("regex_invalid", [("name", s.name.clone()), ("detail", e.to_string())]))?;
        matcher.push((s.id, re));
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
        let mut seen = HashSet::new();
        for &sub in &c.subcategories {
            let problem = |code| Problem::new(code, [("name", c.name.clone()), ("id", sub.to_string())]);
            if !sub_ids.contains(&sub) {
                return Err(problem("unknown_subcategory"));
            }
            if !seen.insert(sub) {
                return Err(problem("duplicate_subcategory"));
            }
        }
    }
    Ok(matcher)
}

/// First matching subcategory in priority order.
pub fn subcategory_of(m: &Matcher, summary: &str) -> Option<u32> {
    m.iter().find(|(_, re)| re.is_match(summary)).map(|(id, _)| *id)
}

/// Current category from the notes label (fallback: first category carrying the subcategory) and the next one in rotation.
pub fn target(rules: &Rules, m: &Matcher, todo: &Todo) -> Option<Target> {
    let sub = subcategory_of(m, &todo.summary)?;
    let hosts: Vec<usize> = (0..rules.categories.len())
        .filter(|&i| rules.categories[i].subcategories.contains(&sub))
        .collect();
    if hosts.is_empty() {
        return None;
    }
    let current = label_category(&todo.description);
    let cur = hosts
        .iter()
        .position(|&i| Some(rules.categories[i].name.as_str()) == current)
        .unwrap_or(0);
    Some(Target {
        category: hosts[cur],
        next: (hosts.len() > 1).then(|| hosts[(cur + 1) % hosts.len()]),
        sub,
        sub_name: rules.subcategories.iter().find(|s| s.id == sub)?.name.clone(),
    })
}

pub fn label(category: &Category, sub_name: &str) -> String {
    format!("{} > {}", category.name, sub_name)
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

pub fn view(rules: &Rules, m: &Matcher, items: &[Todo]) -> View {
    let sub_names: HashMap<u32, &str> = rules.subcategories.iter().map(|s| (s.id, s.name.as_str())).collect();
    let mut categories: Vec<CategoryView> = rules
        .categories
        .iter()
        .map(|c| CategoryView {
            id: c.id,
            name: c.name.clone(),
            sections: c
                .subcategories
                .iter()
                .map(|id| Section { name: sub_names[id].to_string(), items: Vec::new() })
                .collect(),
        })
        .collect();
    let mut unsorted = Vec::new();
    for todo in items {
        let target = target(rules, m, todo);
        let item = ItemView {
            uid: todo.uid.clone(),
            summary: todo.summary.clone(),
            next_category: target.as_ref().and_then(|t| Some(rules.categories[t.next?].id)),
        };
        match target {
            Some(t) => {
                // the target category carries the subcategory by construction
                let pos = rules.categories[t.category].subcategories.iter().position(|&s| s == t.sub).unwrap();
                categories[t.category].sections[pos].items.push(item);
            }
            None => unsorted.push(item),
        }
    }
    let sort = |items: &mut Vec<ItemView>| items.sort_by_cached_key(|i| (i.summary.to_lowercase(), i.uid.clone()));
    for c in &mut categories {
        c.sections.retain(|s| !s.items.is_empty());
        c.sections.iter_mut().for_each(|s| sort(&mut s.items));
    }
    sort(&mut unsorted);
    View { error: None, categories, unsorted }
}

/// uid -> X-APPLE-SORT-ORDER: 1..n in display order across all categories, then unsorted.
// shortcut: dense renumbering, an inserted item rewrites every item after it; switch to gapped values if lists get long
pub fn sort_orders(view: &View) -> HashMap<String, i64> {
    view.categories
        .iter()
        .flat_map(|c| &c.sections)
        .flat_map(|s| &s.items)
        .chain(&view.unsorted)
        .zip(1..)
        .map(|(item, n)| (item.uid.clone(), n))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rules() -> Rules {
        let cat = |id, name: &str, subcategories: &[u32]| Category { id, name: name.into(), subcategories: subcategories.to_vec() };
        let sub = |id, name: &str, regex: &str| Subcategory { id, name: name.into(), regex: regex.into() };
        Rules {
            categories: vec![cat(1, "Aldi", &[10, 11]), cat(2, "DM", &[]), cat(3, "Rewe", &[11])],
            subcategories: vec![sub(10, "Tomaten", "tomate"), sub(11, "Quark", "quark")],
        }
    }

    fn todo(summary: &str, description: &str) -> Todo {
        Todo {
            uid: summary.into(),
            summary: summary.into(),
            description: description.into(),
            sort_order: None,
            href: String::new(),
            etag: String::new(),
            ics: String::new(),
        }
    }

    fn items(quark_description: &str) -> Vec<Todo> {
        vec![todo("Strauchtomaten", ""), todo("QUARK", quark_description), todo("Klopapier", ""), todo("Rispentomaten", "")]
    }

    /// (category name, [(section name, [(summary, next category id)])])
    fn shape(v: &View) -> Vec<(&str, Vec<(&str, Vec<(&str, Option<u32>)>)>)> {
        v.categories
            .iter()
            .map(|c| {
                let sections = c
                    .sections
                    .iter()
                    .map(|s| (s.name.as_str(), s.items.iter().map(|i| (i.summary.as_str(), i.next_category)).collect()))
                    .collect();
                (c.name.as_str(), sections)
            })
            .collect()
    }

    #[test]
    fn places_by_first_host_without_label() {
        let r = rules();
        let m = compile(&r).unwrap();
        let v = view(&r, &m, &items(""));
        assert_eq!(
            shape(&v),
            vec![
                (
                    "Aldi",
                    vec![
                        ("Tomaten", vec![("Rispentomaten", None), ("Strauchtomaten", None)]),
                        ("Quark", vec![("QUARK", Some(3))]),
                    ]
                ),
                ("DM", vec![]),
                ("Rewe", vec![]),
            ]
        );
        assert_eq!(v.unsorted.iter().map(|i| i.summary.as_str()).collect::<Vec<_>>(), ["Klopapier"]);
        let t = target(&r, &m, &todo("QUARK", "")).unwrap();
        assert_eq!(label(&r.categories[t.category], &t.sub_name), "Aldi > Quark");
    }

    #[test]
    fn label_selects_category() {
        let r = rules();
        let m = compile(&r).unwrap();
        let v = view(&r, &m, &items("Rewe > Quark\n2 Packungen"));
        assert_eq!(shape(&v)[0].1.len(), 1);
        assert_eq!(shape(&v)[2], ("Rewe", vec![("Quark", vec![("QUARK", Some(1))])]));

        let v = view(&r, &m, &items("DM > Quark"));
        assert_eq!(shape(&v)[0].1[1], ("Quark", vec![("QUARK", Some(3))]));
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
    fn first_matching_subcategory_wins() {
        let r = Rules {
            categories: vec![],
            subcategories: vec![
                Subcategory { id: 1, name: "Dosentomaten".into(), regex: "dose".into() },
                Subcategory { id: 2, name: "Tomaten".into(), regex: "tomate".into() },
            ],
        };
        assert_eq!(subcategory_of(&compile(&r).unwrap(), "Dosentomaten"), Some(1));
    }

    #[test]
    fn compile_reports_problems() {
        let mut r = rules();
        r.subcategories[0].regex = "(".into();
        let p = compile(&r).unwrap_err();
        assert_eq!((p.code, p.params["name"].as_str()), ("regex_invalid", "Tomaten"));

        let mut r = rules();
        r.categories[1].subcategories = vec![99];
        let p = compile(&r).unwrap_err();
        assert_eq!(p, Problem::new("unknown_subcategory", [("name", "DM".into()), ("id", "99".into())]));

        let mut r = rules();
        r.categories[1].name = "Aldi".into();
        assert_eq!(compile(&r).unwrap_err().code, "duplicate_category_name");

        let mut r = rules();
        r.categories[1].name = "A > B".into();
        assert_eq!(compile(&r).unwrap_err().code, "category_name_separator");
    }

    #[test]
    fn sort_orders_follow_display_order() {
        let r = rules();
        let m = compile(&r).unwrap();
        let orders = |items: &[Todo]| {
            let o = sort_orders(&view(&r, &m, items));
            items.iter().map(|t| (t.summary.clone(), o[&t.uid])).collect::<HashMap<_, _>>()
        };
        let o = orders(&items(""));
        assert_eq!([o["Rispentomaten"], o["Strauchtomaten"], o["QUARK"], o["Klopapier"]], [1, 2, 3, 4]);

        let mut list = items("Rewe > Quark");
        list.push(todo("Cherrytomaten", ""));
        let o = orders(&list);
        assert_eq!(
            [o["Cherrytomaten"], o["Rispentomaten"], o["Strauchtomaten"], o["QUARK"], o["Klopapier"]],
            [1, 2, 3, 4, 5]
        );
    }
}
