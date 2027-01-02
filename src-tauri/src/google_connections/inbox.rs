//! Mail: which widget may do what with which account's, and how each provider's
//! answer becomes the same few things. Access is checked before every request, and once more
//! before anything is handed over.
use super::{gmail, Method, valid_segment, Account, Broker, Caller, Capability, Key, Provider, Request, Resource, Scope, Service};
use crate::accounts::permissions::{Can, May};
use crate::util::plain_text;
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::{Mutex, MutexGuard};
use tauri::Url;

/// On one page, and the most at once.
pub(crate) const MESSAGES: usize = 25;
const MOST: usize = 200;
const STOPPED: &str = "This account can't be read here any more.";

/// What each permission for mail is here: its right at the provider, and what may be asked with it.
fn mail(provider: Provider, may: May) -> (Vec<Scope>, Vec<Capability>) {
    let google = provider == Provider::Google;
    let (mut scopes, mut can) = (vec![], vec![]);
    for p in may.each() {
        let (scope, some): (Scope, &[Capability]) = match p.can {
            Can::CalendarSee | Can::CalendarChange | Can::CalendarDelete | Can::TasksSee | Can::TasksChange | Can::TasksDelete => continue,
            Can::MailSee => (if google { Scope::GmailHeaders } else { Scope::MicrosoftMailBasic }, &[Capability::View]),
            Can::MailOpen => (if google { Scope::GmailRead } else { Scope::MicrosoftMailRead }, &[Capability::Content, Capability::Search]),
            Can::MailSend => (if google { Scope::GmailSend } else { Scope::MicrosoftMailSend }, &[Capability::Send]),
            Can::MailChange => (if google { Scope::GmailModify } else { Scope::MicrosoftMailWrite }, &[Capability::Modify]),
            Can::MailDelete => (if google { Scope::GmailModify } else { Scope::MicrosoftMailWrite }, &[Capability::Trash]),
        };
        scopes.push(scope);
        can.extend_from_slice(some);
    }
    (scopes, can)
}

/// Where to look. A provider's own folders and labels go by their id ("id:…").
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) enum Folder {
    #[default]
    Inbox,
    Unread,
    Starred,
    Sent,
    /// Gmail's "All Mail", Outlook's "Archive".
    Archive,
    Spam,
    Trash,
    Named(String),
}

/// What a widget shows of your mail.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct View {
    pub(crate) folder: Folder,
    pub(crate) search: Option<String>,
    pub(crate) count: usize,
}
impl Default for View {
    fn default() -> Self { Self { folder: Folder::Inbox, search: None, count: MESSAGES } }
}
impl View {
    /// As a widget asks for it. `pages`: how many, from the newest.
    pub(crate) fn read(folder: Option<&str>, search: Option<&str>, pages: Option<usize>) -> Option<Self> {
        let folder = match folder.unwrap_or("inbox") {
            "inbox" => Folder::Inbox,
            "unread" => Folder::Unread,
            "starred" => Folder::Starred,
            "sent" => Folder::Sent,
            "archive" => Folder::Archive,
            "spam" => Folder::Spam,
            "trash" => Folder::Trash,
            other => Folder::Named(other.strip_prefix("id:").filter(|id| valid_segment(id))?.into()),
        };
        let search = search.map(|s| plain_text(s, 300)).filter(|s| !s.is_empty());
        let count = pages.unwrap_or(1).clamp(1, MOST / MESSAGES) * MESSAGES;
        Some(Self { folder, search, count })
    }
}

/// Something you do to an email that you can undo.
#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "as", rename_all = "lowercase", deny_unknown_fields)]
pub(crate) enum Mark {
    Read, Unread, Star, Unstar, Archive,
    /// Back to the inbox, also out of the trash.
    Inbox,
    Spam,
    /// To a folder, or under a label, by its id.
    Move { to: String },
}

/// How a letter goes with the one it's about.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Kind { Reply, ReplyAll, Forward }

/// One thing you do in a widget. Emails go by the id they have in the list.
pub(crate) enum Act<'a> {
    Open(&'a str),
    /// What came with it (Outlook says that apart).
    Files(&'a str),
    File { message: &'a str, file: &'a str },
    Folders,
    Mark { message: &'a str, mark: &'a Mark },
    Send { answers: Option<(Kind, &'a str)>, letter: &'a Value },
    Delete(&'a str),
}

/// Everything a widget gets about a message in the list.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Mail {
    pub(crate) id: String,
    pub(crate) from: String,
    pub(crate) to: String,
    pub(crate) subject: String,
    pub(crate) unread: bool,
    pub(crate) starred: bool,
    /// When it arrived (milliseconds since 1970).
    pub(crate) at: i64,
}

/// Asks the provider (None: that message is gone meanwhile).
pub(crate) type Get<'a> = &'a (dyn Fn(&Url) -> Result<Option<Value>, String> + Sync);
/// The same for several at once, answered in their order.
pub(crate) type GetAll<'a> = &'a dyn Fn(&[Url]) -> Result<Vec<Option<Value>>, String>;

/// Does what was clicked (with something to send: a change).
pub(crate) type Do<'a> = &'a dyn Fn(Method, &Url, Option<&Value>) -> Result<Option<Value>, String>;

/// Which widget (`who`) may do what with the mail of which connected account.
#[derive(Default)]
pub(crate) struct Readers(Mutex<Broker>);

impl Readers {
    fn lock(&self) -> MutexGuard<'_, Broker> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
    /// An account signed in, or you changed what may be done with it. Only `who` may do anything,
    /// each its own part and never more than `may`. What was allowed before no longer counts, also
    /// for what's on its way.
    pub(crate) fn connected(&self, provider: Provider, subject: &str, may: May, who: &[(String, May)]) {
        let account = account(provider, subject);
        let mut broker = self.lock();
        broker.disconnect(&account);
        if !broker.connect(account, &mail(provider, may).0) { return; }
        for (who, part) in who {
            broker.grant(key(provider, subject, who), &mail(provider, part.both(may)).1);
        }
    }
    /// The provider isn't asked unless it's allowed at this moment.
    pub(crate) fn act(&self, provider: Provider, subject: &str, who: &str, act: Act<'_>, ask: Do<'_>) -> Result<Value, String> {
        let key = key(provider, subject, who);
        let (request, caller, reads) = match act {
            Act::Open(id) => (Request::OpenMail(id), Caller::Clicked(who), true),
            Act::Files(id) => (Request::MailFiles(id), Caller::Clicked(who), true),
            Act::File { message, file } => (Request::MailFile { message, file }, Caller::Clicked(who), true),
            Act::Folders => (Request::MailFolders, Caller::Widget(who), true),
            Act::Mark { message, mark } => (Request::MarkMail { message, mark }, Caller::Acted(who), false),
            Act::Send { answers, letter } => (Request::SendMail { answers, letter }, Caller::Confirmed(who), false),
            Act::Delete(id) => (Request::TrashMail(id), Caller::Confirmed(who), false),
        };
        let sent = {
            let broker = self.lock();
            broker.plan(&key, caller, request).and_then(|plan| broker.dispatch(plan))
                .ok_or("This widget isn't allowed to do that with this account. You can allow it in Widget Settings.")?
        };
        let got = ask(sent.0.route.method, &sent.0.route.url, sent.0.route.body.as_ref())?;
        let got = if reads { got.ok_or("This email isn't there any more.")? } else { return Ok(Value::Null) };
        let mut given = Value::Null;
        if self.lock().deliver(sent, got, |_, got| given = got) { Ok(given) } else { Err(STOPPED.into()) }
    }
    pub(crate) fn disconnected(&self, provider: Provider, subject: &str) {
        self.lock().disconnect(&account(provider, subject));
    }
    /// `may`: never more than the account allows.
    pub(crate) fn allow(&self, provider: Provider, subject: &str, who: &str, may: May) -> bool {
        self.lock().grant(key(provider, subject, who), &mail(provider, may).1)
    }
    pub(crate) fn stop(&self, provider: Provider, subject: &str, who: &str) {
        self.lock().revoke(&key(provider, subject, who));
    }
    pub(crate) fn may(&self, provider: Provider, subject: &str, who: &str) -> bool {
        self.lock().plan(&key(provider, subject, who), Caller::Widget(who), Request::ReadInbox).is_some()
    }
    pub(crate) fn may_search(&self, provider: Provider, subject: &str, who: &str) -> bool {
        let view = View { search: Some("x".into()), ..View::default() };
        self.lock().plan(&key(provider, subject, who), Caller::Widget(who), Request::LookInMail { view: &view, only: None }).is_some()
    }
    /// The latest messages, newest first. Nothing is locked while the provider answers, so you
    /// can disconnect at any moment: nothing read before that is handed over then.
    /// `previous`: what's known already, so it isn't asked for again.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn read(&self, provider: Provider, subject: &str, who: &str, view: &View, previous: &[Mail], get: Get<'_>, all: GetAll<'_>) -> Result<Vec<Mail>, String> {
        let mut got = vec![];
        read(&self.0, &key(provider, subject, who), view, previous, get, all, |_, mail| got = mail)?;
        Ok(got)
    }
}

fn account(provider: Provider, subject: &str) -> Account {
    Account { provider, service: Service::Mail, subject: subject.into() }
}

fn key(provider: Provider, subject: &str, who: &str) -> Key {
    Key { account: account(provider, subject), widget: who.into(), resource: Resource::Inbox }
}

pub(super) fn read(broker: &Mutex<Broker>, key: &Key, view: &View, previous: &[Mail], get: Get<'_>, all: GetAll<'_>, sink: impl FnOnce(Key, Vec<Mail>)) -> Result<(), String> {
    let lock = || broker.lock().unwrap_or_else(|e| e.into_inner());
    let ask = |request: Request<'_>| {
        let broker = lock();
        broker.plan(key, Caller::Widget(&key.widget), request).and_then(|plan| broker.dispatch(plan)).ok_or_else(|| STOPPED.to_string())
    };
    let list = ask(Request::LookInMail { view, only: None })?;
    let mut mail: Vec<Mail> = match key.account.provider {
        Provider::Microsoft => {
            let found = get(&list.0.route.url)?.unwrap_or_default();
            // (a search can't say these too, so they're picked out here)
            let wanted = |m: &Mail| match view.folder { Folder::Unread => m.unread, Folder::Starred => m.starred, _ => true };
            found["value"].as_array().into_iter().flatten().take(view.count).filter_map(outlook).filter(wanted).collect()
        }
        Provider::Google => {
            // Which of them are unread or starred can change at any time, and Gmail's list says it of
            // none. The first ones marked so are in the same order: asked for beside the list.
            let marked = ["UNREAD", "STARRED"].map(|label| ask(Request::LookInMail { view, only: Some(label) }));
            let [unread, starred] = marked;
            let (unread, starred) = (unread?, starred?);
            let (found, unread, starred) = std::thread::scope(|s| {
                let (unread, starred) = (&unread.0.route.url, &starred.0.route.url);
                let (unread, starred) = (s.spawn(move || get(unread)), s.spawn(move || get(starred)));
                let found = get(&list.0.route.url);
                let end = |t: std::thread::ScopedJoinHandle<'_, Result<Option<Value>, String>>| t.join().unwrap_or_else(|_| Err("It couldn't be read.".into()));
                (found, end(unread), end(starred))
            });
            let (found, unread, starred) = (found?.unwrap_or_default(), unread?.unwrap_or_default(), starred?.unwrap_or_default());
            let has = |some: &Value, id: &str| some["messages"].as_array().into_iter().flatten().any(|m| m["id"] == id);
            let ids: Vec<&str> = found["messages"].as_array().into_iter().flatten().filter_map(|m| m["id"].as_str())
                .filter(|id| valid_segment(id)).take(view.count).collect();
            // The new inbox list decides membership and order. The headers and arrival time
            // belong to a message ID, so only messages we haven't seen need another request.
            let mut rows: Vec<_> = ids.iter().map(|id| previous.iter().find(|m| m.id == *id).cloned()).collect();
            let missing: Vec<_> = rows.iter_mut().zip(ids).filter(|(row, _)| row.is_none()).collect();
            let urls = missing.iter().map(|(_, id)| {
                let broker = lock();
                if !broker.current(&list.0) { return Err(STOPPED.into()); }
                broker.plan(key, Caller::Widget(&key.widget), Request::Gmail(gmail::Action::Headers(id)))
                    .and_then(|plan| broker.dispatch(plan)).map(|sent| sent.0.route.url).ok_or_else(|| STOPPED.to_string())
            }).collect::<Result<Vec<_>, String>>()?;
            // (Gmail gives one message at a time, and each takes a moment: all in one go)
            let got = if urls.is_empty() { vec![] } else { all(&urls)? };
            for ((row, id), message) in missing.into_iter().zip(&got) {
                *row = message.as_ref().and_then(|message| gmail_message(id, message));
            }
            rows.into_iter().flatten().map(|m| Mail { unread: has(&unread, &m.id), starred: has(&starred, &m.id), ..m }).collect()
        }
    };
    mail.sort_by_key(|m| std::cmp::Reverse(m.at));
    // Every step had this same permission, or the last check fails.
    if lock().deliver(list, mail, sink) { Ok(()) } else { Err(STOPPED.into()) }
}

/// What the provider calls your own folders: their ids, and names to show.
pub(crate) fn named(provider: Provider, answer: &Value) -> Vec<Value> {
    let (list, name) = if provider == Provider::Google { ("labels", "name") } else { ("value", "displayName") };
    // (Outlook's own are there under their everyday names; those Luna offers anyway)
    const THEIRS: &[&str] = &["Inbox", "Archive", "Deleted Items", "Drafts", "Junk Email", "Outbox", "Sent Items", "Conversation History", "Sync Issues"];
    answer[list].as_array().into_iter().flatten().take(200).filter_map(|f| {
        let (id, name) = (f["id"].as_str().filter(|id| valid_segment(id))?, plain_text(f[name].as_str()?, 200));
        let own = if provider == Provider::Google { f["type"] == "user" } else { !THEIRS.contains(&name.as_str()) };
        (own && !name.is_empty()).then(|| json!({ "id": format!("id:{id}"), "name": name }))
    }).collect()
}

/// What a list shows, as plain text. Anything else in the answer stops here.
fn gmail_message(id: &str, message: &Value) -> Option<Mail> {
    let header = |name: &str| {
        let all = message["payload"]["headers"].as_array()?;
        all.iter().find(|h| h["name"].as_str().is_some_and(|n| n.eq_ignore_ascii_case(name)))?["value"].as_str()
    };
    Some(Mail {
        id: id.into(),
        from: plain_text(header("From").unwrap_or(""), 200),
        to: plain_text(header("To").unwrap_or(""), 200),
        unread: false,
        starred: false,
        subject: plain_text(header("Subject").unwrap_or(""), 200),
        at: message["internalDate"].as_str()?.parse().ok()?,
    })
}

fn outlook(message: &Value) -> Option<Mail> {
    let who = &message["from"]["emailAddress"];
    let text = |v: &Value| plain_text(v.as_str().unwrap_or(""), 200);
    // (written as an email writes it, so it reads the same as Gmail's)
    let (name, address) = (text(&who["name"]).replace(['<', '>', '"'], " "), text(&who["address"]));
    let name = name.trim();
    Some(Mail {
        id: message["id"].as_str().filter(|id| valid_segment(id)).unwrap_or("").into(),
        to: message["toRecipients"].as_array().into_iter().flatten().take(20).map(|to| text(&to["emailAddress"]["address"])).collect::<Vec<_>>().join(", "),
        unread: message["isRead"] == false,
        starred: message["flag"]["flagStatus"] == "flagged",
        from: if name.is_empty() || name == address { address } else if address.is_empty() { name.into() } else { format!("{name} <{address}>") },
        subject: text(&message["subject"]),
        at: chrono::DateTime::parse_from_rfc3339(message["receivedDateTime"].as_str()?).ok()?.timestamp_millis(),
    })
}
