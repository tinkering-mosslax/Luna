//! User-selected Drive files only. No drive-wide search, sharing or permanent deletion.
use super::{text, Capability, Method, Route, Scope};
use serde_json::json;

const ROOT: &str = "https://www.googleapis.com/drive/v3/files/";
const FILE: &[Scope] = &[Scope::DriveFile];

pub(super) enum Action<'a> {
    Metadata,
    Download,
    ExportText,
    Rename { name: &'a str },
}
impl Action<'_> {
    pub(super) fn route(self, file: &str) -> Option<Route> {
        use Action::*;
        Some(match self {
            Metadata => Route::new(ROOT, &[file], Method::Get, Capability::View, FILE)?
                .query("fields", "id,name,mimeType,modifiedTime,size"),
            Download => Route::new(ROOT, &[file], Method::Get, Capability::Content, FILE)?
                .query("alt", "media"),
            ExportText => Route::new(
                ROOT,
                &[file, "export"],
                Method::Get,
                Capability::Content,
                FILE,
            )?
            .query("mimeType", "text/plain"),
            Rename { name } => Route::new(ROOT, &[file], Method::Patch, Capability::Modify, FILE)?
                .query("fields", "id,name")
                .json(json!({"name": text(name, 255)?})),
        })
    }
}
