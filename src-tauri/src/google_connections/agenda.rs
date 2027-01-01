//! Google Calendar: which widget may see which of an account's calendars, and how Google's answers
//! become a list to choose from (for Luna only) and events (for the widget). Reading only.
//! Access is checked before every request, and once more before anything is handed over.
use super::{valid_segment, Account, Broker, Caller, Capability, Key, Plan, Provider, Request, Resource, Scope, Service};
use super::inbox::Get;
use crate::accounts::permissions::{Can, May};
use crate::util::plain_text;
use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::{Mutex, MutexGuard};

/// How far ahead a widget sees, and how much of it.
pub(super) const DAYS: u64 = 30;
pub(super) const AT_ONCE: usize = 100;
/// Google can spread even a short list over several answers.
const PAGES: usize = 5;
const STOPPED: &str = "This calendar can't be read here any more.";

/// A calendar you can choose. Widgets get the title of theirs, never the id or the other ones.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Calendar {
    pub(crate) id: String,
    pub(crate) title: String,
}

/// Everything a widget gets about an event. All-day ones have dates (the end is the day after the
/// last), the others times with their offset.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Event {
    pub(crate) title: String,
    pub(crate) start: String,
    pub(crate) end: String,
    pub(crate) all_day: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Agenda {
    pub(crate) events: Vec<Event>,
    /// There are more than these.
    pub(crate) more: bool,
}

/// A widget (`who`), what it may do, and the calendar you chose for it.
pub(crate) type Part = (String, May, Option<String>);

/// Which widget may see which calendar of which connected Google account.
#[derive(Default)]
pub(crate) struct Calendars(Mutex<Broker>);

impl Calendars {
    fn lock(&self) -> MutexGuard<'_, Broker> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
    /// An account signed in, or what may be done with it changed. What was allowed before no longer
    /// counts, also for what's on its way.
    pub(crate) fn connected(&self, subject: &str, may: May, who: &[Part]) {
        let mut broker = self.lock();
        broker.disconnect(&account(subject));
        if !may.has(Can::CalendarSee) { return; }
        if !broker.connect(account(subject), &[Scope::CalendarList, Scope::CalendarEvents]) { return; }
        for (who, part, calendar) in who {
            grant(&mut broker, subject, who, part.both(may), calendar.as_deref());
        }
    }
    pub(crate) fn disconnected(&self, subject: &str) {
        self.lock().disconnect(&account(subject));
    }
    /// From now on this, and nothing it had before (another calendar, say).
    pub(crate) fn allow(&self, subject: &str, who: &str, may: May, calendar: Option<&str>) {
        let mut broker = self.lock();
        stop(&mut broker, subject, who);
        grant(&mut broker, subject, who, may, calendar);
    }
    pub(crate) fn stop(&self, subject: &str, who: &str) {
        stop(&mut self.lock(), subject, who);
    }
    pub(crate) fn may(&self, subject: &str, who: &str, calendar: &str) -> bool {
        self.lock().plan(&key(subject, who, Resource::Calendar(calendar.into())), Caller::Widget(who), Request::ReadEvents { now: Utc::now(), page: None }).is_some()
    }

    /// The calendars that are yours, for Luna to let you choose one for `who`.
    pub(crate) fn choices(&self, subject: &str, who: &str, get: Get<'_>) -> Result<Vec<Calendar>, String> {
        let mut all = vec![];
        self.pages(&key(subject, who, Resource::Calendars), Caller::Clicked(who), get, |page| Request::ReadCalendars { page }, |reply| {
            all.extend(items(reply).filter_map(calendar));
            true
        })?;
        Ok(all)
    }

    /// What's on in one calendar from `now`, in order.
    pub(crate) fn agenda(&self, subject: &str, who: &str, calendar: &str, now: DateTime<Utc>, get: Get<'_>) -> Result<Agenda, String> {
        let mut events = vec![];
        let left = self.pages(&key(subject, who, Resource::Calendar(calendar.into())), Caller::Widget(who), get, |page| Request::ReadEvents { now, page }, |reply| {
            events.extend(items(reply).filter_map(event));
            events.len() < AT_ONCE
        })?;
        let more = left || events.len() > AT_ONCE;
        events.truncate(AT_ONCE);
        Ok(Agenda { events, more })
    }

    /// Ok: there is more that wasn't read. Nothing is locked while Google answers, so you can take
    /// access away at any moment: nothing read before that is handed over then.
    fn pages(&self, key: &Key, caller: Caller<'_>, get: Get<'_>, ask: impl for<'p> Fn(Option<&'p str>) -> Request<'p>, mut take: impl FnMut(&Value) -> bool) -> Result<bool, String> {
        let (mut page, mut first): (Option<String>, Option<Plan>) = (None, None);
        for _ in 0..PAGES {
            let sent = {
                let broker = self.lock();
                if first.as_ref().is_some_and(|plan| !broker.current(plan)) { return Err(STOPPED.into()); }
                broker.plan(key, caller, ask(page.as_deref())).and_then(|plan| broker.dispatch(plan)).ok_or(STOPPED)?
            };
            let reply = get(&sent.0.route.url)?.ok_or("This calendar isn't there any more. Choose another one.")?;
            if !self.lock().current(&sent.0) { return Err(STOPPED.into()); }
            first.get_or_insert(sent.0);
            let on = take(&reply);
            page = reply["nextPageToken"].as_str().filter(|t| token(t)).map(str::to_string);
            if page.is_none() { return Ok(false); }
            if !on { break; }
        }
        Ok(true)
    }
}

/// Google's own mark for where the next answer begins.
pub(super) fn token(s: &str) -> bool {
    !s.is_empty() && s.len() <= 4096 && !s.chars().any(char::is_control)
}

fn account(subject: &str) -> Account {
    Account { provider: Provider::Google, service: Service::Calendar, subject: subject.into() }
}
fn key(subject: &str, who: &str, resource: Resource) -> Key {
    Key { account: account(subject), widget: who.into(), resource }
}
fn stop(broker: &mut Broker, subject: &str, who: &str) {
    let account = account(subject);
    broker.grants.retain(|key, _| key.account != account || key.widget != who);
}
fn grant(broker: &mut Broker, subject: &str, who: &str, may: May, calendar: Option<&str>) {
    if !may.has(Can::CalendarSee) { return; }
    broker.grant(key(subject, who, Resource::Calendars), &[Capability::Choose]);
    if let Some(id) = calendar.filter(|id| choosable(id)) {
        broker.grant(key(subject, who, Resource::Calendar(id.into())), &[Capability::View]);
    }
}

/// ("primary" means another calendar in another account: a choice has to name one)
fn choosable(id: &str) -> bool { id != "primary" && valid_segment(id) }

fn items(reply: &Value) -> impl Iterator<Item = &Value> {
    reply["items"].as_array().into_iter().flatten()
}

fn calendar(item: &Value) -> Option<Calendar> {
    if item["accessRole"] != "owner" || item["deleted"] == true { return None; }
    let id = item["id"].as_str().filter(|id| choosable(id))?;
    let title = ["summaryOverride", "summary"].into_iter().filter_map(|k| item[k].as_str())
        .map(|s| plain_text(s, 200)).find(|s| !s.is_empty()).unwrap_or_else(|| "Unnamed calendar".into());
    Some(Calendar { id: id.into(), title })
}

/// Title and time. Anything else in the answer stops here.
fn event(item: &Value) -> Option<Event> {
    if item["status"] == "cancelled" { return None; }
    let (start, end) = (&item["start"], &item["end"]);
    let (start, end, all_day) = match (start["date"].as_str(), end["date"].as_str()) {
        (Some(a), Some(b)) => {
            let day = |s: &str| NaiveDate::parse_from_str(s, "%Y-%m-%d").ok().filter(|_| s.len() == 10);
            if day(a)? >= day(b)? { return None; }
            (a, b, true)
        }
        (None, None) => {
            let (a, b) = (start["dateTime"].as_str()?, end["dateTime"].as_str()?);
            let time = |s: &str| DateTime::parse_from_rfc3339(s).ok().filter(|_| s.len() <= 40);
            if time(a)? > time(b)? { return None; }
            (a, b, false)
        }
        _ => return None,
    };
    let title = plain_text(item["summary"].as_str().unwrap_or(""), 200);
    Some(Event { title: if title.is_empty() { "(No title)".into() } else { title }, start: start.into(), end: end.into(), all_day })
}
