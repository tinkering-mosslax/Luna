//! Mail: which widget may do what with which account's, and how each provider's
//! answer becomes the same three things. Access is checked before every request, and once more
//! before anything is handed over.
use super::{gmail, valid_segment, Account, Broker, Caller, Capability, Key, Provider, Request, Resource, Scope, Service};
use crate::accounts::permissions::{Can, May};
use crate::util::plain_text;
use serde_json::Value;
use std::sync::{Mutex, MutexGuard};
use tauri::Url;

const MESSAGES: usize = 25;
const STOPPED: &str = "This account can't be read here any more.";

/// What each permission for mail is here: its right at the provider, and what may be asked with it.
fn mail(provider: Provider, may: May) -> (Vec<Scope>, Vec<Capability>) {
    let google = provider == Provider::Google;
    may.each().filter_map(|p| Some(match p.can {
        Can::CalendarSee => return None, // (see agenda.rs)
        Can::MailSee => (if google { Scope::GmailHeaders } else { Scope::MicrosoftMailBasic }, Capability::View),
        Can::MailOpen => (if google { Scope::GmailRead } else { Scope::MicrosoftMailRead }, Capability::Content),
        Can::MailSend => (if google { Scope::GmailSend } else { Scope::MicrosoftMailSend }, Capability::Send),
        Can::MailDelete => (if google { Scope::GmailModify } else { Scope::MicrosoftMailWrite }, Capability::Trash),
    })).unzip()
}

/// One thing you do in a widget. Emails go by the id they have in the list.
pub(crate) enum Act<'a> {
    Open(&'a str),
    Send { answers: Option<&'a str>, letter: &'a Value },
    Delete(&'a str),
}

/// Everything a widget gets about a message in the list.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Mail {
    pub(crate) id: String,
    pub(crate) from: String,
    pub(crate) subject: String,
    /// When it arrived (milliseconds since 1970).
    pub(crate) at: i64,
}

/// Asks the provider (None: that message is gone meanwhile).
pub(crate) type Get<'a> = &'a (dyn Fn(&Url) -> Result<Option<Value>, String> + Sync);
/// The same for several at once, answered in their order.
pub(crate) type GetAll<'a> = &'a dyn Fn(&[Url]) -> Result<Vec<Option<Value>>, String>;

/// Does what was clicked (with something to send: a change).
pub(crate) type Do<'a> = &'a dyn Fn(&Url, Option<&Value>) -> Result<Option<Value>, String>;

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
            Act::Send { answers, letter } => (Request::SendMail { answers, letter }, Caller::Confirmed(who), false),
            Act::Delete(id) => (Request::TrashMail(id), Caller::Confirmed(who), false),
        };
        let sent = {
            let broker = self.lock();
            broker.plan(&key, caller, request).and_then(|plan| broker.dispatch(plan))
                .ok_or("This widget isn't allowed to do that with this account. You can allow it in Widget Settings.")?
        };
        let got = ask(&sent.0.route.url, sent.0.route.body.as_ref())?;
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
    /// The latest messages, newest first. Nothing is locked while the provider answers, so you
    /// can disconnect at any moment: nothing read before that is handed over then.
    pub(crate) fn read(&self, provider: Provider, subject: &str, who: &str, previous: &[Mail], get: Get<'_>, all: GetAll<'_>) -> Result<Vec<Mail>, String> {
        let mut got = vec![];
        read(&self.0, &key(provider, subject, who), previous, get, all, |_, mail| got = mail)?;
        Ok(got)
    }
}

fn account(provider: Provider, subject: &str) -> Account {
    Account { provider, service: Service::Mail, subject: subject.into() }
}

fn key(provider: Provider, subject: &str, who: &str) -> Key {
    Key { account: account(provider, subject), widget: who.into(), resource: Resource::Inbox }
}

pub(super) fn read(broker: &Mutex<Broker>, key: &Key, previous: &[Mail], get: Get<'_>, all: GetAll<'_>, sink: impl FnOnce(Key, Vec<Mail>)) -> Result<(), String> {
    let lock = || broker.lock().unwrap_or_else(|e| e.into_inner());
    let ask = |request: Request<'_>| {
        let broker = lock();
        broker.plan(key, Caller::Widget(&key.widget), request).and_then(|plan| broker.dispatch(plan)).ok_or_else(|| STOPPED.to_string())
    };
    let list = ask(Request::ReadInbox)?;
    let found = get(&list.0.route.url)?.unwrap_or_default();
    let mut mail: Vec<Mail> = match key.account.provider {
        Provider::Microsoft => found["value"].as_array().into_iter().flatten().take(MESSAGES).filter_map(outlook).collect(),
        Provider::Google => {
            let ids: Vec<&str> = found["messages"].as_array().into_iter().flatten().filter_map(|m| m["id"].as_str())
                .filter(|id| valid_segment(id)).take(MESSAGES).collect();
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
            rows.into_iter().flatten().collect()
        }
    };
    mail.sort_by_key(|m| std::cmp::Reverse(m.at));
    // Every step had this same permission, or the last check fails.
    if lock().deliver(list, mail, sink) { Ok(()) } else { Err(STOPPED.into()) }
}

/// The three things, as plain text. Anything else in the answer stops here.
fn gmail_message(id: &str, message: &Value) -> Option<Mail> {
    let header = |name: &str| {
        let all = message["payload"]["headers"].as_array()?;
        all.iter().find(|h| h["name"].as_str().is_some_and(|n| n.eq_ignore_ascii_case(name)))?["value"].as_str()
    };
    Some(Mail {
        id: id.into(),
        from: plain_text(header("From").unwrap_or(""), 200),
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
        from: if name.is_empty() || name == address { address } else if address.is_empty() { name.into() } else { format!("{name} <{address}>") },
        subject: text(&message["subject"]),
        at: chrono::DateTime::parse_from_rfc3339(message["receivedDateTime"].as_str()?).ok()?.timestamp_millis(),
    })
}
