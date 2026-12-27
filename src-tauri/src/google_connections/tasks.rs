//! A chosen Google task list; no account-wide list mutations or bulk actions.
use super::{text, Capability, Method, Route, Scope};
use serde_json::json;

const ROOT: &str = "https://tasks.googleapis.com/tasks/v1/lists/";
const READ: &[Scope] = &[Scope::TasksRead, Scope::TasksWrite];
const WRITE: &[Scope] = &[Scope::TasksWrite];

pub(super) enum Action<'a> {
    List { include_completed: bool },
    Create { title: &'a str },
    Rename { task: &'a str, title: &'a str },
    Complete { task: &'a str, completed: bool },
    Delete { task: &'a str },
}
impl Action<'_> {
    pub(super) fn route(self, list: &str) -> Option<Route> {
        use Action::*;
        if list.eq_ignore_ascii_case("@default") {
            return None;
        }
        Some(match self {
            List { include_completed } => {
                Route::new(ROOT, &[list, "tasks"], Method::Get, Capability::View, READ)?
                    .query("maxResults", "50")
                    .query(
                        "showCompleted",
                        if include_completed { "true" } else { "false" },
                    )
                    .query(
                        "showHidden",
                        if include_completed { "true" } else { "false" },
                    )
                    .query("showDeleted", "false")
                    .query(
                        "fields",
                        "items(id,title,status,due,completed,updated),nextPageToken",
                    )
            }
            Create { title } => Route::new(
                ROOT,
                &[list, "tasks"],
                Method::Post,
                Capability::Modify,
                WRITE,
            )?
            .json(json!({"title": text(title, 1024)?})),
            Rename { task, title } => Route::new(
                ROOT,
                &[list, "tasks", task],
                Method::Patch,
                Capability::Modify,
                WRITE,
            )?
            .json(json!({"title": text(title, 1024)?})),
            Complete { task, completed } => Route::new(
                ROOT,
                &[list, "tasks", task],
                Method::Patch,
                Capability::Modify,
                WRITE,
            )?
            .json(json!({"status": if completed { "completed" } else { "needsAction" }})),
            Delete { task } => Route::new(
                ROOT,
                &[list, "tasks", task],
                Method::Delete,
                Capability::Modify,
                WRITE,
            )?,
        })
    }
}
