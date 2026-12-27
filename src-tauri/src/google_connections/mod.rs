//! Offline Google service contracts. No Tauri commands, network, tokens, or widget surfaces.
mod drive;
mod gmail;
mod tasks;
#[cfg(test)]
mod tests;

use serde_json::Value;
use std::collections::BTreeMap;
use tauri::Url;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum Service {
    Gmail,
    Tasks,
    Drive,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Scope {
    GmailHeaders,
    GmailRead,
    GmailModify,
    GmailFilters,
    TasksRead,
    TasksWrite,
    DriveFile,
}
impl Scope {
    fn service(self) -> Service {
        match self {
            Self::GmailHeaders | Self::GmailRead | Self::GmailModify | Self::GmailFilters => {
                Service::Gmail
            }
            Self::TasksRead | Self::TasksWrite => Service::Tasks,
            Self::DriveFile => Service::Drive,
        }
    }
    fn name(self) -> &'static str {
        match self {
            Self::GmailHeaders => "https://www.googleapis.com/auth/gmail.metadata",
            Self::GmailRead => "https://www.googleapis.com/auth/gmail.readonly",
            Self::GmailModify => "https://www.googleapis.com/auth/gmail.modify",
            Self::GmailFilters => "https://www.googleapis.com/auth/gmail.settings.basic",
            Self::TasksRead => "https://www.googleapis.com/auth/tasks.readonly",
            Self::TasksWrite => "https://www.googleapis.com/auth/tasks",
            Self::DriveFile => "https://www.googleapis.com/auth/drive.file",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Capability {
    View,
    Content,
    Modify,
    Filter,
}
#[derive(Clone, Copy)]
enum Caller<'a> {
    /// Resolved by the trusted host, not by deserializing a widget's claimed identity.
    Widget(&'a str),
    /// An exact action selected or confirmed in Luna (not a widget-controlled event).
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
            Self::Inbox => Service::Gmail,
            Self::TaskList(_) => Service::Tasks,
            Self::PickedFile(_) => Service::Drive,
        }
    }
}

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
struct Account {
    service: Service,
    // The live host must supply a verified provider account ID, not a widget string.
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
fn valid_segment(id: &str) -> bool {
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
            .expect("Google connection counter exhausted");
        self.sequence
    }
    /// Called only with OAuth scopes and identity verified by the future native effect owner.
    fn connect(&mut self, account: Account, scopes: &[Scope]) -> bool {
        if account.subject.trim().is_empty()
            || scopes.is_empty()
            || scopes
                .iter()
                .any(|scope| scope.service() != account.service)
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
        let route = request.route(&key.resource)?;
        let widget = match caller {
            Caller::Widget(widget)
                if route.capability == Capability::View && route.method == Method::Get =>
            {
                widget
            }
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
    fn may_deliver(&self, sent: Sent) -> bool {
        self.current(&sent.0)
    }
}

enum Request<'a> {
    Gmail(gmail::Action<'a>),
    Tasks(tasks::Action<'a>),
    Drive(drive::Action<'a>),
}
impl Request<'_> {
    fn route(self, resource: &Resource) -> Option<Route> {
        match (self, resource) {
            (Self::Gmail(action), Resource::Inbox) => action.route(),
            (Self::Tasks(action), Resource::TaskList(id)) => action.route(id),
            (Self::Drive(action), Resource::PickedFile(id)) => action.route(id),
            _ => None,
        }
    }
}
