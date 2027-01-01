//! Who may read or change what, in which connected account, and the exact address for each. No
//! network and no tokens here: accounts/ signs in and asks. Mail is in use (inbox.rs); labels,
//! filters, tasks and files are tested only.
mod drive;
mod gmail;
pub(crate) mod inbox;
mod tasks;
#[cfg(test)]
mod tests;

use crate::accounts::Provider;
use serde_json::Value;
use std::collections::BTreeMap;
use tauri::Url;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum Service {
    Mail,
    Tasks,
    Drive,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Scope {
    GmailHeaders,
    GmailRead,
    GmailModify,
    GmailFilters,
    GmailSend,
    TasksRead,
    TasksWrite,
    DriveFile,
    MicrosoftMailBasic,
    MicrosoftMailRead,
    MicrosoftMailWrite,
    MicrosoftMailSend,
    MicrosoftTasksRead,
}
impl Scope {
    fn provider(self) -> Provider {
        match self {
            // Every scope is named: a new one must say whose it is.
            Self::GmailHeaders
            | Self::GmailRead
            | Self::GmailModify
            | Self::GmailFilters
            | Self::GmailSend
            | Self::TasksRead
            | Self::TasksWrite
            | Self::DriveFile => Provider::Google,
            Self::MicrosoftMailBasic
            | Self::MicrosoftMailRead
            | Self::MicrosoftMailWrite
            | Self::MicrosoftMailSend
            | Self::MicrosoftTasksRead => Provider::Microsoft,
        }
    }
    fn service(self) -> Service {
        match self {
            Self::GmailHeaders
            | Self::GmailRead
            | Self::GmailModify
            | Self::GmailFilters
            | Self::GmailSend
            | Self::MicrosoftMailBasic
            | Self::MicrosoftMailRead
            | Self::MicrosoftMailWrite
            | Self::MicrosoftMailSend => Service::Mail,
            Self::TasksRead | Self::TasksWrite => Service::Tasks,
            Self::DriveFile => Service::Drive,
            Self::MicrosoftTasksRead => Service::Tasks,
        }
    }
    fn name(self) -> &'static str {
        match self {
            Self::GmailHeaders => "https://www.googleapis.com/auth/gmail.metadata",
            Self::GmailRead => "https://www.googleapis.com/auth/gmail.readonly",
            Self::GmailModify => "https://www.googleapis.com/auth/gmail.modify",
            Self::GmailFilters => "https://www.googleapis.com/auth/gmail.settings.basic",
            Self::GmailSend => "https://www.googleapis.com/auth/gmail.send",
            Self::TasksRead => "https://www.googleapis.com/auth/tasks.readonly",
            Self::TasksWrite => "https://www.googleapis.com/auth/tasks",
            Self::DriveFile => "https://www.googleapis.com/auth/drive.file",
            Self::MicrosoftMailBasic => "Mail.ReadBasic",
            Self::MicrosoftMailRead => "Mail.Read",
            Self::MicrosoftMailWrite => "Mail.ReadWrite",
            Self::MicrosoftMailSend => "Mail.Send",
            Self::MicrosoftTasksRead => "Tasks.Read",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Capability {
    View,
    Content,
    Modify,
    Filter,
    Send,
    Trash,
}
#[derive(Clone, Copy)]
enum Caller<'a> {
    /// Resolved by the trusted host, not by deserializing a widget's claimed identity.
    Widget(&'a str),
    /// You clicked in the widget: it may fetch what you let it open, but change nothing.
    Clicked(&'a str),
    /// You said yes to exactly this in Luna's own words (not a widget-controlled event).
    Confirmed(&'a str),
    Untrusted,
}

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum Resource {
    Inbox,
    TaskList(String),
    PickedFile(String),
}
impl Resource {
    fn service(&self) -> Service {
        match self {
            Self::Inbox => Service::Mail,
            Self::TaskList(_) => Service::Tasks,
            Self::PickedFile(_) => Service::Drive,
        }
    }
}

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
struct Account {
    provider: Provider,
    service: Service,
    // The host supplies a verified stable identity (including its issuer/tenant
    // namespace where needed), never an email address or a widget-supplied ID.
    subject: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Method {
    Get,
    Post,
    Patch,
    Delete,
}
struct Route {
    url: Url,
    method: Method,
    body: Option<Value>,
    capability: Capability,
    scopes: &'static [Scope],
}
impl Route {
    fn new(
        root: &str,
        parts: &[&str],
        method: Method,
        capability: Capability,
        scopes: &'static [Scope],
    ) -> Option<Self> {
        let mut url = Url::parse(root).ok()?;
        {
            let mut path = url.path_segments_mut().ok()?;
            path.pop_if_empty();
            for &part in parts {
                if !valid_segment(part) {
                    return None;
                }
                path.push(part);
            }
        }
        Some(Self {
            url,
            method,
            body: None,
            capability,
            scopes,
        })
    }
    fn query(mut self, name: &str, value: &str) -> Self {
        self.url.query_pairs_mut().append_pair(name, value);
        self
    }
    fn json(mut self, value: Value) -> Self {
        self.body = Some(value);
        self
    }
}
pub(crate) fn valid_segment(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 1024
        && id != "."
        && id != ".."
        && !id
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || "/\\?#%".contains(c))
}
fn text(value: &str, max: usize) -> Option<&str> {
    (!value.trim().is_empty() && value.len() <= max && !value.chars().any(char::is_control))
        .then_some(value)
}

struct Connection {
    generation: u64,
    scopes: Vec<Scope>,
}
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
struct Key {
    account: Account,
    widget: String,
    resource: Resource,
}
struct Grant {
    revision: u64,
    generation: u64,
    capabilities: Vec<Capability>,
}
struct Plan {
    key: Key,
    revision: u64,
    generation: u64,
    route: Route,
}
struct Sent(Plan);

#[derive(Default)]
struct Broker {
    sequence: u64,
    connections: BTreeMap<Account, Connection>,
    grants: BTreeMap<Key, Grant>,
}
impl Broker {
    fn next(&mut self) -> u64 {
        self.sequence = self
            .sequence
            .checked_add(1)
            .expect("connection counter exhausted");
        self.sequence
    }
    /// Called only with provider scopes and identity verified by the future native effect owner.
    fn connect(&mut self, account: Account, scopes: &[Scope]) -> bool {
        if account.subject.trim().is_empty()
            || scopes.is_empty()
            || scopes
                .iter()
                .any(|scope| {
                    scope.provider() != account.provider || scope.service() != account.service
                })
        {
            return false;
        }
        self.disconnect(&account);
        let generation = self.next();
        self.connections.insert(
            account,
            Connection {
                generation,
                scopes: scopes.to_vec(),
            },
        );
        true
    }
    fn disconnect(&mut self, account: &Account) {
        self.connections.remove(account);
        self.grants.retain(|key, _| &key.account != account);
    }
    /// Resource is chosen by the host (a verified list ID or a file chosen by the user).
    fn grant(&mut self, key: Key, capabilities: &[Capability]) -> bool {
        let Some(connection) = self.connections.get(&key.account) else {
            return false;
        };
        if key.account.service != key.resource.service()
            || key.widget.trim().is_empty()
            || capabilities.is_empty()
        {
            return false;
        }
        let generation = connection.generation;
        let revision = self.next();
        self.grants.insert(
            key,
            Grant {
                revision,
                generation,
                capabilities: capabilities.to_vec(),
            },
        );
        true
    }
    fn revoke(&mut self, key: &Key) {
        self.grants.remove(key);
    }
    fn plan(&self, key: &Key, caller: Caller<'_>, request: Request<'_>) -> Option<Plan> {
        let route = request.route(key.account.provider, &key.resource)?;
        let widget = match caller {
            Caller::Widget(widget)
                if route.capability == Capability::View && route.method == Method::Get =>
            {
                widget
            }
            Caller::Clicked(widget) if route.method == Method::Get => widget,
            Caller::Confirmed(widget) => widget,
            _ => return None,
        };
        if widget != key.widget {
            return None;
        }
        let conn = self.connections.get(&key.account)?;
        let grant = self.grants.get(key)?;
        if conn.generation != grant.generation
            || !grant.capabilities.contains(&route.capability)
            || !route.scopes.iter().any(|scope| conn.scopes.contains(scope))
        {
            return None;
        }
        Some(Plan {
            key: key.clone(),
            revision: grant.revision,
            generation: conn.generation,
            route,
        })
    }
    fn current(&self, plan: &Plan) -> bool {
        self.connections
            .get(&plan.key.account)
            .is_some_and(|c| c.generation == plan.generation)
            && self
                .grants
                .get(&plan.key)
                .is_some_and(|g| g.revision == plan.revision)
    }
    /// Linear handoff: a plan is consumed and cannot be dispatched again.
    fn dispatch(&self, plan: Plan) -> Option<Sent> {
        self.current(&plan).then_some(Sent(plan))
    }
    /// Deliver a projected reply only to the binding captured at dispatch, never to
    /// the currently selected widget or account. The trusted sink must hand it off
    /// synchronously here; deferring that handoff would need a fresh authorization check.
    fn deliver<T>(&self, sent: Sent, reply: T, sink: impl FnOnce(Key, T)) -> bool {
        if !self.current(&sent.0) {
            return false;
        }
        sink(sent.0.key, reply);
        true
    }
}

enum Request<'a> {
    // Common read requests. The trusted broker chooses the provider and resource.
    ReadInbox,
    ReadTasks,
    OpenMail(&'a str),
    /// `answers`: Outlook sends an answer by the email it answers. Gmail finds that in `letter`.
    SendMail { answers: Option<&'a str>, letter: &'a Value },
    /// Never for good: both providers keep it in their bin for a while.
    TrashMail(&'a str),
    // Existing Google-specific contracts and offline write experiments.
    Gmail(gmail::Action<'a>),
    Tasks(tasks::Action<'a>),
    Drive(drive::Action<'a>),
}
impl Request<'_> {
    fn route(self, provider: Provider, resource: &Resource) -> Option<Route> {
        use Provider::{Google, Microsoft};
        const GRAPH: &str = "https://graph.microsoft.com/v1.0/";
        match (provider, self, resource) {
            (Google, Self::ReadInbox, Resource::Inbox) => {
                gmail::Action::List(gmail::Inbox::Recent).route()
            }
            (Google, Self::ReadTasks, Resource::TaskList(id)) => tasks::Action::List {
                include_completed: true,
            }
            .route(id),
            (Microsoft, Self::ReadInbox, Resource::Inbox) => Some(
                Route::new(
                    GRAPH,
                    &["me", "mailFolders", "inbox", "messages"],
                    Method::Get,
                    Capability::View,
                    &[Scope::MicrosoftMailBasic, Scope::MicrosoftMailRead, Scope::MicrosoftMailWrite],
                )?
                .query("$top", "25")
                .query("$select", "id,subject,from,receivedDateTime")
                .query("$orderby", "receivedDateTime desc"),
            ),
            (Microsoft, Self::ReadTasks, Resource::TaskList(id)) => Some(
                Route::new(
                    GRAPH,
                    &["me", "todo", "lists", id, "tasks"],
                    Method::Get,
                    Capability::View,
                    &[Scope::MicrosoftTasksRead],
                )?
                .query("$top", "50"),
            ),
            (Google, Self::OpenMail(id), Resource::Inbox) => gmail::Action::PlainBody(id).route(),
            (Google, Self::SendMail { answers: None, letter }, Resource::Inbox) => gmail::Action::Send(letter).route(),
            (Google, Self::TrashMail(id), Resource::Inbox) => gmail::Action::Trash(id).route(),
            (Microsoft, Self::OpenMail(id), Resource::Inbox) => Some(
                Route::new(GRAPH, &["me", "messages", id], Method::Get, Capability::Content, &[Scope::MicrosoftMailRead, Scope::MicrosoftMailWrite])?
                    .query("$select", "subject,from,replyTo,body,hasAttachments"),
            ),
            (Microsoft, Self::SendMail { answers, letter }, Resource::Inbox) => {
                let parts = match answers {
                    Some(id) => vec!["me", "messages", id, "reply"],
                    None => vec!["me", "sendMail"],
                };
                Some(Route::new(GRAPH, &parts, Method::Post, Capability::Send, &[Scope::MicrosoftMailSend])?.json(letter.clone()))
            }
            (Microsoft, Self::TrashMail(id), Resource::Inbox) => Some(
                Route::new(GRAPH, &["me", "messages", id, "move"], Method::Post, Capability::Trash, &[Scope::MicrosoftMailWrite])?
                    .json(serde_json::json!({ "destinationId": "deleteditems" })),
            ),
            (Google, Self::Gmail(action), Resource::Inbox) => action.route(),
            (Google, Self::Tasks(action), Resource::TaskList(id)) => action.route(id),
            (Google, Self::Drive(action), Resource::PickedFile(id)) => action.route(id),
            _ => None,
        }
    }
}
