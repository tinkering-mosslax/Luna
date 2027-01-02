//! Outlook's addresses for mail beyond the plain inbox. Always the signed-in account's own.
use super::{inbox::{Folder, Mark, View}, valid_segment, Capability, Method, Route, Scope};
use serde_json::json;

const ROOT: &str = "https://graph.microsoft.com/v1.0/me/";
const LIST: &[Scope] = &[Scope::MicrosoftMailBasic, Scope::MicrosoftMailRead, Scope::MicrosoftMailWrite];
const CONTENT: &[Scope] = &[Scope::MicrosoftMailRead, Scope::MicrosoftMailWrite];

pub(super) fn look(view: &View) -> Option<Route> {
    let folder = match &view.folder {
        Folder::Inbox | Folder::Unread => "inbox",
        Folder::Starred => "",
        Folder::Sent => "sentitems",
        Folder::Archive => "archive",
        Folder::Spam => "junkemail",
        Folder::Trash => "deleteditems",
        Folder::Named(id) => id.as_str(),
    };
    let parts = if folder.is_empty() { vec!["messages"] } else { vec!["mailFolders", folder, "messages"] };
    let (capability, scopes) = if view.search.is_some() { (Capability::Search, CONTENT) } else { (Capability::View, LIST) };
    let route = Route::new(ROOT, &parts, Method::Get, capability, scopes)?
        .query("$top", &view.count.to_string())
        .query("$select", "id,subject,from,toRecipients,receivedDateTime,isRead,flag");
    // (a search comes newest first by itself, and takes no order or filter beside it)
    if let Some(search) = &view.search {
        return Some(route.query("$search", &format!("\"{}\"", search.replace(['"', '\\'], " "))));
    }
    // (what it's ordered by has to come first in the filter)
    let filter = match view.folder {
        Folder::Unread => Some("isRead eq false"),
        Folder::Starred => Some("flag/flagStatus eq 'flagged'"),
        _ => None,
    };
    let route = match filter {
        Some(filter) => route.query("$filter", &format!("receivedDateTime ge 1970-01-01T00:00:00Z and {filter}")),
        None => route,
    };
    Some(route.query("$orderby", "receivedDateTime desc"))
}

pub(super) fn folders() -> Option<Route> {
    Some(Route::new(ROOT, &["mailFolders"], Method::Get, Capability::View, LIST)?.query("$top", "100").query("$select", "id,displayName"))
}

pub(super) fn files(message: &str) -> Option<Route> {
    Some(Route::new(ROOT, &["messages", message, "attachments"], Method::Get, Capability::Content, CONTENT)?.query("$select", "id,name,size,isInline"))
}

pub(super) fn file(message: &str, file: &str) -> Option<Route> {
    Route::new(ROOT, &["messages", message, "attachments", file], Method::Get, Capability::Content, CONTENT)
}

pub(super) fn mark(message: &str, mark: &Mark) -> Option<Route> {
    let (to, set) = match mark {
        Mark::Read => ("", json!({ "isRead": true })),
        Mark::Unread => ("", json!({ "isRead": false })),
        Mark::Star => ("", json!({ "flag": { "flagStatus": "flagged" } })),
        Mark::Unstar => ("", json!({ "flag": { "flagStatus": "notFlagged" } })),
        Mark::Archive => ("archive", json!({})),
        Mark::Inbox => ("inbox", json!({})),
        Mark::Spam => ("junkemail", json!({})),
        Mark::Move { to } => (Some(to.as_str()).filter(|id| valid_segment(id))?, json!({})),
    };
    const WRITE: &[Scope] = &[Scope::MicrosoftMailWrite];
    if to.is_empty() { return Some(Route::new(ROOT, &["messages", message], Method::Patch, Capability::Modify, WRITE)?.json(set)); }
    Some(Route::new(ROOT, &["messages", message, "move"], Method::Post, Capability::Modify, WRITE)?.json(json!({ "destinationId": to })))
}
