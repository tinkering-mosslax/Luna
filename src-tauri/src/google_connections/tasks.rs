//! Google Tasks addresses: your lists, and the tasks in one you chose for a widget.
use super::{valid_segment, Capability, Method, Resource, Route, Scope};
use crate::accounts::permissions::Can;
use serde::Deserialize;
use serde_json::{json, Map, Value};

const ROOT: &str = "https://tasks.googleapis.com/tasks/v1/";
const READ: &[Scope] = &[Scope::TasksRead, Scope::TasksWrite];
const WRITE: &[Scope] = &[Scope::TasksWrite];

/// ("@default" means another list in another account: a choice has to name one)
pub(super) fn choosable(id: &str) -> bool {
    !id.eq_ignore_ascii_case("@default") && valid_segment(id)
}

pub(super) fn choices() -> Option<Route> {
    Some(Route::new(ROOT, &["users", "@me", "lists"], Method::Get, Capability::Choose, READ)?
        .query("maxResults", "100").query("fields", "nextPageToken,items(id,title)"))
}

pub(super) fn chosen(id: &str) -> Option<Route> {
    if !choosable(id) { return None; }
    Some(Route::new(ROOT, &["lists", id, "tasks"], Method::Get, Capability::View, READ)?
        .query("maxResults", "100").query("showCompleted", "true")
        .query("showHidden", "true").query("showDeleted", "false")
        .query("fields", "nextPageToken,items(id,title,status,due,notes,parent,position)"))
}

/// What a task says. Only what's given changes; an empty `due` or `notes` takes it away.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Fields {
    pub(crate) title: Option<String>,
    pub(crate) notes: Option<String>,
    /// A date (2030-04-15). Google keeps no time with it.
    pub(crate) due: Option<String>,
    pub(crate) completed: Option<bool>,
}

fn line(text: &str) -> Option<&str> {
    (!text.trim().is_empty() && text.chars().count() <= 1024 && !text.chars().any(char::is_control)).then_some(text)
}

impl Fields {
    fn body(&self) -> Option<Value> {
        let mut body = Map::new();
        if let Some(title) = &self.title { body.insert("title".into(), line(title)?.into()); }
        if let Some(notes) = &self.notes {
            let notes = notes.replace("\r\n", "\n");
            if notes.chars().count() > 8192 || notes.chars().any(|c| c.is_control() && c != '\n' && c != '\t') { return None; }
            body.insert("notes".into(), notes.into());
        }
        if let Some(due) = &self.due {
            let due = if due.is_empty() { Value::Null } else {
                if due.len() != 10 || chrono::NaiveDate::parse_from_str(due, "%Y-%m-%d").is_err() { return None; }
                format!("{due}T00:00:00.000Z").into()
            };
            body.insert("due".into(), due);
        }
        if let Some(completed) = self.completed {
            body.insert("status".into(), if completed { "completed" } else { "needsAction" }.into());
        }
        (!body.is_empty()).then_some(Value::Object(body))
    }
}

/// One change you make. `parent` and `previous` place a task: under which, and after which.
#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "do", rename_all = "kebab-case", deny_unknown_fields)]
pub(crate) enum Change {
    Create { fields: Fields, #[serde(default)] parent: Option<String>, #[serde(default)] previous: Option<String> },
    Edit { task: String, fields: Fields },
    /// `to`: another list you chose for the same widget.
    Move { task: String, #[serde(default)] parent: Option<String>, #[serde(default)] previous: Option<String>, #[serde(default)] to: Option<String> },
    Delete { task: String },
    CreateList { title: String },
    RenameList { title: String },
    DeleteList {},
}

impl Change {
    pub(crate) fn needs(&self) -> Can {
        match self {
            Self::Delete { .. } | Self::DeleteList {} => Can::TasksDelete,
            _ => Can::TasksChange,
        }
    }
    pub(crate) fn destination(&self) -> Option<&str> {
        match self { Self::Move { to, .. } => to.as_deref(), _ => None }
    }
    /// The tasks it names, each with the list it has to be in.
    pub(crate) fn names<'a>(&'a self, list: &'a str) -> Vec<(&'a str, &'a str)> {
        let (task, place, at) = match self {
            Self::Create { parent, previous, .. } => (None, [parent, previous], list),
            Self::Move { task, parent, previous, to } => (Some(task), [parent, previous], to.as_deref().unwrap_or(list)),
            Self::Edit { task, .. } | Self::Delete { task } => (Some(task), [&None, &None], list),
            _ => return vec![],
        };
        task.into_iter().map(|id| (list, id.as_str())).chain(place.into_iter().flatten().map(|id| (at, id.as_str()))).collect()
    }

    pub(super) fn route(&self, resource: &Resource) -> Option<Route> {
        let list = match (self, resource) {
            (Self::CreateList { title }, Resource::TaskLists) => {
                return Some(Route::new(ROOT, &["users", "@me", "lists"], Method::Post, Capability::Modify, WRITE)?.json(json!({ "title": line(title)? })));
            }
            (Self::CreateList { .. }, _) => return None,
            (_, Resource::TaskList(id)) if choosable(id) => id.as_str(),
            _ => return None,
        };
        let placed = |mut route: Route, place: [(&str, &Option<String>); 2]| -> Option<Route> {
            for (name, id) in place {
                let Some(id) = id else { continue };
                if !valid_segment(id) { return None; }
                route = route.query(name, id);
            }
            Some(route)
        };
        match self {
            Self::Create { fields, parent, previous } => {
                fields.title.as_ref()?;
                let route = Route::new(ROOT, &["lists", list, "tasks"], Method::Post, Capability::Modify, WRITE)?.json(fields.body()?);
                placed(route, [("parent", parent), ("previous", previous)])
            }
            Self::Edit { task, fields } => Some(Route::new(ROOT, &["lists", list, "tasks", task], Method::Patch, Capability::Modify, WRITE)?.json(fields.body()?)),
            Self::Move { task, parent, previous, to } => {
                let mut route = placed(Route::new(ROOT, &["lists", list, "tasks", task, "move"], Method::Post, Capability::Modify, WRITE)?, [("parent", parent), ("previous", previous)])?;
                if let Some(to) = to {
                    if !choosable(to) { return None; }
                    route = route.query("destinationTasklist", to);
                }
                Some(route)
            }
            Self::Delete { task } => Route::new(ROOT, &["lists", list, "tasks", task], Method::Delete, Capability::Trash, WRITE),
            Self::RenameList { title } => Some(Route::new(ROOT, &["users", "@me", "lists", list], Method::Patch, Capability::Modify, WRITE)?.json(json!({ "title": line(title)? }))),
            Self::DeleteList {} => Route::new(ROOT, &["users", "@me", "lists", list], Method::Delete, Capability::Trash, WRITE),
            Self::CreateList { .. } => None,
        }
    }
}
