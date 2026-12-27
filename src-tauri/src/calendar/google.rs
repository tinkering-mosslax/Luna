//! Fixed Google Calendar targets for the offline adapter. No transport or credentials.
use super::sync::{Operation, Request};

pub(super) const SCOPE: &str = "https://www.googleapis.com/auth/calendar.events.owned";
const EVENTS_ROOT: &str = "https://www.googleapis.com/calendar/v3/calendars/";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Method {
    Get,
    Post,
    Patch,
    Delete,
}

pub(super) struct Target {
    pub(super) url: String,
    pub(super) method: Method,
}

/// Encode IDs as one segment, never as a URL, query, fragment, or second path component.
fn segment(id: &str) -> Option<String> {
    if id.is_empty()
        || id == "."
        || id == ".."
        || id.len() > 1024
        || id
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || "/\\?#%".contains(c))
    {
        return None;
    }
    use std::fmt::Write;
    let mut out = String::new();
    for byte in id.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else {
            write!(out, "%{byte:02X}").expect("formatting to a string cannot fail");
        }
    }
    Some(out)
}

pub(super) fn target(request: &Request) -> Option<Target> {
    let mut url = format!("{EVENTS_ROOT}{}/events", segment(request.calendar())?);
    let method = match request.operation() {
        Operation::ListEventsIn { start, end } => {
            let mut target = tauri::Url::parse(&url).ok()?;
            target
                .query_pairs_mut()
                .append_pair("timeMin", start)
                .append_pair("timeMax", end)
                .append_pair("singleEvents", "true")
                .append_pair("maxResults", "100");
            url = target.to_string();
            Method::Get
        }
        Operation::CreateEvent { event_id } => {
            segment(event_id)?;
            Method::Post
        }
        Operation::EditEvent { event_id, .. } | Operation::DeleteEvent { event_id, .. } => {
            url.push('/');
            url.push_str(&segment(event_id)?);
            if matches!(request.operation(), Operation::EditEvent { .. }) {
                Method::Patch
            } else {
                Method::Delete
            }
        }
    };
    Some(Target { url, method })
}
