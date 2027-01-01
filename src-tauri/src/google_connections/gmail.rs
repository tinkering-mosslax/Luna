//! Gmail account operations. Always use `me`; account routing belongs to the host.
use super::{text, valid_segment, Capability, Method, Route, Scope};
use serde_json::json;

const ROOT: &str = "https://gmail.googleapis.com/gmail/v1/users/me/";
const HEADERS: &[Scope] = &[Scope::GmailHeaders, Scope::GmailRead, Scope::GmailModify];

#[derive(Clone, Copy)]
pub(super) enum Inbox {
    Recent,
    Unread,
    Important,
    Starred,
}

pub(super) enum Action<'a> {
    List(Inbox),
    Headers(&'a str),
    /// One email you clicked, with the parts it's made of. Files in it aren't fetched.
    PlainBody(&'a str),
    /// `raw`: a whole email, and the conversation it belongs to.
    Send(&'a serde_json::Value),
    Trash(&'a str),
    ApplyLabel {
        message: &'a str,
        label: &'a str,
        apply: bool,
    },
    CreateSenderFilter {
        sender: &'a str,
        label: &'a str,
    },
}

impl Action<'_> {
    pub(super) fn route(self) -> Option<Route> {
        use Action::*;
        Some(match self {
            List(inbox) => {
                let route =
                    Route::new(ROOT, &["messages"], Method::Get, Capability::View, HEADERS)?
                        .query("labelIds", "INBOX")
                        .query("maxResults", "40")
                        .query("fields", "messages(id,threadId),nextPageToken");
                match inbox {
                    Inbox::Recent => route,
                    Inbox::Unread => route.query("labelIds", "UNREAD"),
                    Inbox::Important => route.query("labelIds", "IMPORTANT"),
                    Inbox::Starred => route.query("labelIds", "STARRED"),
                }
            }
            Headers(message) => Route::new(
                ROOT,
                &["messages", message],
                Method::Get,
                Capability::View,
                HEADERS,
            )?
            .query("format", "metadata")
            .query("metadataHeaders", "From")
            .query("metadataHeaders", "Subject")
            .query(
                "fields",
                "id,threadId,labelIds,internalDate,payload(headers)",
            ),
            PlainBody(message) => Route::new(
                ROOT,
                &["messages", message],
                Method::Get,
                Capability::Content,
                &[Scope::GmailRead, Scope::GmailModify],
            )?
            .query("format", "full")
            .query("fields", "id,threadId,payload(mimeType,filename,headers,body(data),parts)"),
            Send(letter) => Route::new(ROOT, &["messages", "send"], Method::Post, Capability::Send, &[Scope::GmailSend, Scope::GmailModify])?
                .json(letter.clone()),
            Trash(message) => Route::new(ROOT, &["messages", message, "trash"], Method::Post, Capability::Trash, &[Scope::GmailModify])?
                .json(json!({})),
            ApplyLabel {
                message,
                label,
                apply,
            } => {
                // Existing user-created labels or these explicit system labels only.
                if !is_readable_label(label) {
                    return None;
                }
                Route::new(
                    ROOT,
                    &["messages", message, "modify"],
                    Method::Post,
                    Capability::Modify,
                    &[Scope::GmailModify],
                )?
                .json(if apply {
                    json!({"addLabelIds": [label]})
                } else {
                    json!({"removeLabelIds": [label]})
                })
            }
            CreateSenderFilter { sender, label } => {
                let sender = text(sender, 254)?;
                // This narrow operation only applies a label; no forwarding, deletion or archiving.
                let (local, host) = sender.split_once('@')?;
                if local.is_empty()
                    || host.is_empty()
                    || !local
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"._+-".contains(&b))
                    || !host
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b".-".contains(&b))
                    || !user_label(label)
                {
                    return None;
                }
                Route::new(
                    ROOT,
                    &["settings", "filters"],
                    Method::Post,
                    Capability::Filter,
                    &[Scope::GmailFilters],
                )?
                .json(json!({"criteria": {"from": sender}, "action": {"addLabelIds": [label]}}))
            }
        })
    }
}

fn user_label(label: &str) -> bool {
    valid_segment(label)
        && label
            .strip_prefix("Label_")
            .is_some_and(|id| !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()))
}
fn is_readable_label(label: &str) -> bool {
    user_label(label) || matches!(label, "IMPORTANT" | "STARRED" | "UNREAD")
}
