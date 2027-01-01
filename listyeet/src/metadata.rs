//! The optional second list (`caldav_metadata_url`): a plain checklist without categories, rules, merging or labels.

use serde::Serialize;

use crate::Problem;
use crate::caldav::Todo;

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct MetaView {
    /// From the settings (General tab); empty = the UI's default title.
    pub title: String,
    pub todos: Vec<MetaTodo>,
    /// Number of completed todos on the server, also when the view does not include them.
    pub done_count: usize,
    pub error: Option<Problem>,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct MetaTodo {
    pub uid: String,
    pub summary: String,
    pub description: String,
    pub done: bool,
}

/// Open todos first, each group in the server's order (`X-APPLE-SORT-ORDER`, todos without one last), then by title.
/// `with_done` includes the completed ones.
pub fn view(title: &str, todos: &[Todo], with_done: bool, error: Option<Problem>) -> MetaView {
    let mut rows: Vec<&Todo> = todos.iter().filter(|t| with_done || !t.done).collect();
    rows.sort_by_cached_key(|t| (t.done, t.sort_order.is_none(), t.sort_order, t.summary.to_lowercase(), t.uid.clone()));
    MetaView {
        title: title.to_string(),
        todos: rows
            .into_iter()
            .map(|t| MetaTodo {
                uid: t.uid.clone(),
                summary: t.summary.clone(),
                description: t.description.trim_end().to_string(),
                done: t.done,
            })
            .collect(),
        done_count: todos.iter().filter(|t| t.done).count(),
        error,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn todo(uid: &str, summary: &str, sort_order: Option<i64>, done: bool) -> Todo {
        Todo {
            uid: uid.into(),
            summary: summary.into(),
            description: format!("Notiz zu {summary}\n"),
            sort_order,
            done,
            href: String::new(),
            etag: String::new(),
            ics: String::new(),
        }
    }

    #[test]
    fn open_first_in_server_order() {
        let todos = [
            todo("a", "Zahnpasta", None, false),
            todo("b", "Batterien", None, false),
            todo("c", "Pfand", Some(20), false),
            todo("d", "Altglas", Some(10), true),
            todo("e", "Müll", Some(5), false),
        ];
        let v = view("Haushalt", &todos, false, None);
        assert_eq!(v.title, "Haushalt");
        assert_eq!(v.todos.iter().map(|t| t.uid.as_str()).collect::<Vec<_>>(), ["e", "c", "b", "a"]);
        assert_eq!(v.done_count, 1);
        assert_eq!(v.todos[0].description, "Notiz zu Müll");

        let v = view("", &todos, true, None);
        assert_eq!(v.todos.iter().map(|t| t.uid.as_str()).collect::<Vec<_>>(), ["e", "c", "b", "a", "d"]);
        assert!(v.todos[4].done);
    }
}
