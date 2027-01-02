//! Google Calendar: which widget may see and change which of an account's calendars, and how Google's
//! answers become a list to choose from (for Luna only) and events (for the widget).
//! Access is checked before every request, and once more before anything is handed over.
use super::{valid_segment, Account, Broker, Caller, Capability, Key, Plan, Provider, Request, Resource, Scope, Sent, Service};
use super::inbox::Get;
use super::{events::Change, Method};
use crate::accounts::permissions::{Can, May};
use crate::util::plain_text;
use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::{Mutex, MutexGuard};

/// How far ahead a widget sees unless it asks for other days, and how much of it.
const DAYS: i64 = 30;
/// The most days at once.
const MOST_DAYS: i64 = 366;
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
    pub(crate) id: String,
    pub(crate) title: String,
    pub(crate) start: String,
    pub(crate) end: String,
    pub(crate) all_day: bool,
    pub(crate) location: String,
    pub(crate) notes: String,
    /// The series it's one of, if it repeats.
    #[serde(skip)]
    pub(crate) series: Option<String>,
    /// You made it, and it's an ordinary one: what it says can be changed.
    pub(crate) yours: bool,
    /// How many people were invited (you don't count).
    pub(crate) guests: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Agenda {
    pub(crate) events: Vec<Event>,
    /// There are more than these.
    pub(crate) more: bool,
}

/// The days to show: from one moment to another.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Span { pub(crate) from: DateTime<Utc>, pub(crate) to: DateTime<Utc> }

impl Span {
    pub(crate) fn coming(now: DateTime<Utc>) -> Self { Self { from: now, to: now + chrono::Duration::days(DAYS) } }
    /// As a widget asks for it.
    pub(crate) fn read(from: &str, to: &str) -> Option<Self> {
        let time = |s: &str| DateTime::parse_from_rfc3339(s).ok().filter(|_| s.len() <= 40).map(|t| t.to_utc());
        let span = Self { from: time(from)?, to: time(to)? };
        (span.from < span.to && span.to - span.from <= chrono::Duration::days(MOST_DAYS)).then_some(span)
    }
}

/// A widget (`who`), what it may do, and the calendars you chose for it.
pub(crate) type Part = (String, May, Vec<String>);

/// Which widget may see and change which calendars of which connected Google account.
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
        if !broker.connect(account(subject), &[Scope::CalendarList, if may.has(Can::CalendarChange) || may.has(Can::CalendarDelete) { Scope::CalendarWrite } else { Scope::CalendarEvents }]) { return; }
        for (who, part, calendars) in who {
            grant(&mut broker, subject, who, part.both(may), calendars);
        }
    }
    pub(crate) fn disconnected(&self, subject: &str) {
        self.lock().disconnect(&account(subject));
    }
    /// From now on this, and nothing it had before (another calendar, say).
    pub(crate) fn allow(&self, subject: &str, who: &str, may: May, calendars: &[String]) {
        let mut broker = self.lock();
        stop(&mut broker, subject, who);
        grant(&mut broker, subject, who, may, calendars);
    }
    pub(crate) fn stop(&self, subject: &str, who: &str) {
        stop(&mut self.lock(), subject, who);
    }
    pub(crate) fn may(&self, subject: &str, who: &str, calendar: &str) -> bool {
        let Span { from, to } = Span::coming(Utc::now());
        self.lock().plan(&key(subject, who, Resource::Calendar(calendar.into())), Caller::Widget(who), Request::ReadEvents { from, to, page: None }).is_some()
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

    /// What's on in one calendar, in order.
    pub(crate) fn agenda(&self, subject: &str, who: &str, calendar: &str, Span { from, to }: Span, get: Get<'_>) -> Result<Agenda, String> {
        let mut events = vec![];
        let left = self.pages(&key(subject, who, Resource::Calendar(calendar.into())), Caller::Widget(who), get, |page| Request::ReadEvents { from, to, page }, |reply| {
            events.extend(items(reply).filter_map(event));
            events.len() < AT_ONCE
        })?;
        let more = left || events.len() > AT_ONCE;
        events.truncate(AT_ONCE);
        Ok(Agenda { events, more })
    }

    /// One change you made in `who`. `confirmed`: you said yes to it in Luna's own words, which
    /// deleting takes. `send` is asked once at most, and only when it's allowed now.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn change<E>(&self, subject: &str, who: &str, calendar: &str, change: &Change, confirmed: bool, refused: E,
        send: impl FnOnce(Method, &tauri::Url, Option<&Value>) -> Result<(), E>) -> Result<(), E> {
        let caller = if confirmed { Caller::Confirmed(who) } else { Caller::Acted(who) };
        let of = |id: &str| key(subject, who, Resource::Calendar(id.into()));
        let sent = {
            let broker = self.lock();
            let there = |to: &str| broker.grants.get(&of(to)).is_some_and(|g| g.capabilities.contains(&Capability::Modify));
            if change.destination().is_some_and(|to| !there(to)) { None }
            else { broker.plan(&of(calendar), caller, Request::ChangeEvents(change)).and_then(|plan| broker.dispatch(plan)) }
        };
        let Some(Sent(plan)) = sent else { return Err(refused) };
        send(plan.route.method, &plan.route.url, plan.route.body.as_ref())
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
fn grant(broker: &mut Broker, subject: &str, who: &str, may: May, calendars: &[String]) {
    if !may.has(Can::CalendarSee) { return; }
    let change = may.has(Can::CalendarChange).then_some(Capability::Modify);
    let delete = may.has(Can::CalendarDelete).then_some(Capability::Trash);
    broker.grant(key(subject, who, Resource::Calendars), &[Capability::Choose]);
    for id in calendars.iter().filter(|id| choosable(id)) {
        let with: Vec<_> = std::iter::once(Capability::View).chain(change).chain(delete).collect();
        broker.grant(key(subject, who, Resource::Calendar(id.clone())), &with);
    }
}

/// ("primary" means another calendar in another account: a choice has to name one)
pub(super) fn choosable(id: &str) -> bool { id != "primary" && valid_segment(id) }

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

/// What an event says. Anything else in the answer (who was invited, links) stops here.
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
    let id = |name: &str| item[name].as_str().filter(|id| valid_segment(id)).map(str::to_string);
    let text = |name: &str| plain_text(item[name].as_str().unwrap_or(""), 1024);
    let title = text("summary");
    let ordinary = item["eventType"].as_str().is_none_or(|t| t == "default");
    Some(Event {
        id: id("id")?, title: if title.is_empty() { "(No title)".into() } else { title }, start: start.into(), end: end.into(), all_day,
        location: text("location"), notes: crate::accounts::words_of(item["description"].as_str().unwrap_or("")), series: id("recurringEventId"),
        yours: ordinary && item["organizer"]["self"] == true,
        guests: item["attendees"].as_array().map_or(0, |all| all.iter().filter(|a| a["self"] != true).count()),
    })
}
