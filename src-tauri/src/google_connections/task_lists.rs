//! Google Tasks: which widget may see and change which of an account's lists. Luna's own picker
//! chooses them. Access is checked before every request, and once more before anything is handed over.
use super::{Account, Broker, Caller, Capability, Key, Plan, Provider, Request, Resource, Scope, Sent, Service};
use super::inbox::Get;
use super::{tasks::Change, Method};
use crate::accounts::permissions::{Can, May};
use crate::util::plain_text;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::{Mutex, MutexGuard};

pub(super) const AT_ONCE: usize = 100;
/// Google can spread even a short list over several answers.
const PAGES: usize = 5;
const STOPPED: &str = "This list can't be read here any more.";

/// A list you can choose. Widgets get the title of theirs, never the id or the other ones.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct TaskList {
    pub(crate) id: String,
    pub(crate) title: String,
}

/// Everything a widget gets about a task: no links, and nothing about who assigned it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct Task {
    pub(crate) id: String,
    pub(crate) title: String,
    pub(crate) notes: String,
    pub(crate) due: Option<String>,
    pub(crate) completed: bool,
    /// The task it's under.
    pub(crate) parent: Option<String>,
    /// Google's own order among those beside it, as text.
    pub(crate) position: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct TaskView {
    pub(crate) tasks: Vec<Task>,
    /// There are more than these.
    pub(crate) more: bool,
}

/// A widget (`who`), what it may do, and the lists you chose for it.
pub(crate) type Part = (String, May, Vec<String>);

/// Which widget may see and change which lists of which connected Google account.
#[derive(Default)]
pub(crate) struct TaskLists(Mutex<Broker>);

impl TaskLists {
    fn lock(&self) -> MutexGuard<'_, Broker> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
    /// An account signed in, or what may be done with it changed. What was allowed before no longer
    /// counts, also for what's on its way.
    pub(crate) fn connected(&self, subject: &str, may: May, who: &[Part]) {
        let mut broker = self.lock();
        broker.disconnect(&account(subject));
        if !may.has(Can::TasksSee) { return; }
        let scope = if may.has(Can::TasksChange) || may.has(Can::TasksDelete) { Scope::TasksWrite } else { Scope::TasksRead };
        if !broker.connect(account(subject), &[scope]) { return; }
        for (who, part, lists) in who {
            grant(&mut broker, subject, who, part.both(may), lists);
        }
    }
    pub(crate) fn disconnected(&self, subject: &str) {
        self.lock().disconnect(&account(subject));
    }
    /// From now on this, and nothing it had before (another list, say).
    pub(crate) fn allow(&self, subject: &str, who: &str, may: May, lists: &[String]) {
        let mut broker = self.lock();
        stop(&mut broker, subject, who);
        grant(&mut broker, subject, who, may, lists);
    }
    pub(crate) fn stop(&self, subject: &str, who: &str) {
        stop(&mut self.lock(), subject, who);
    }
    pub(crate) fn may(&self, subject: &str, who: &str, list: &str) -> bool {
        self.lock().plan(&key(subject, who, Resource::TaskList(list.into())), Caller::Widget(who), Request::ReadChosenTasks { page: None }).is_some()
    }

    /// The task lists that are yours, for Luna to let you choose one for `who`.
    pub(crate) fn choices(&self, subject: &str, who: &str, get: Get<'_>) -> Result<Vec<TaskList>, String> {
        let mut all = vec![];
        self.pages(&key(subject, who, Resource::TaskLists), Caller::Clicked(who), get, |page| Request::ReadTaskLists { page }, |reply| {
            all.extend(items(reply).filter_map(list));
            true
        })?;
        Ok(all)
    }

    /// Tasks on the selected list, in Google's order.
    pub(crate) fn tasks(&self, subject: &str, who: &str, list: &str, get: Get<'_>) -> Result<TaskView, String> {
        let mut tasks = vec![];
        let left = self.pages(&key(subject, who, Resource::TaskList(list.into())), Caller::Widget(who), get, |page| Request::ReadChosenTasks { page }, |reply| {
            tasks.extend(items(reply).filter_map(task));
            tasks.len() < AT_ONCE
        })?;
        let more = left || tasks.len() > AT_ONCE;
        tasks.truncate(AT_ONCE);
        Ok(TaskView { tasks, more })
    }

    /// One change you made in `who`. `confirmed`: you said yes to it in Luna's own words, which
    /// removing something takes. `send` is asked once at most, and only when it's allowed now.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn change<E>(&self, subject: &str, who: &str, list: &str, change: &Change, confirmed: bool, refused: E,
        send: impl FnOnce(Method, &tauri::Url, Option<&Value>) -> Result<(), E>) -> Result<(), E> {
        let resource = if matches!(change, Change::CreateList { .. }) { Resource::TaskLists } else { Resource::TaskList(list.into()) };
        let caller = if confirmed { Caller::Confirmed(who) } else { Caller::Acted(who) };
        let sent = {
            let broker = self.lock();
            let there = |to: &str| broker.grants.get(&key(subject, who, Resource::TaskList(to.into()))).is_some_and(|g| g.capabilities.contains(&Capability::Modify));
            if change.destination().is_some_and(|to| !there(to)) { None }
            else { broker.plan(&key(subject, who, resource), caller, Request::ChangeTasks(change)).and_then(|plan| broker.dispatch(plan)) }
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
            let reply = get(&sent.0.route.url)?.ok_or("This list isn't there any more. Choose another one.")?;
            if !self.lock().current(&sent.0) { return Err(STOPPED.into()); }
            first.get_or_insert(sent.0);
            let on = take(&reply);
            page = reply["nextPageToken"].as_str().filter(|t| super::agenda::token(t)).map(str::to_string);
            if page.is_none() { return Ok(false); }
            if !on { break; }
        }
        Ok(true)
    }
}

fn account(subject: &str) -> Account {
    Account { provider: Provider::Google, service: Service::Tasks, subject: subject.into() }
}
fn key(subject: &str, who: &str, resource: Resource) -> Key {
    Key { account: account(subject), widget: who.into(), resource }
}
fn stop(broker: &mut Broker, subject: &str, who: &str) {
    let account = account(subject);
    broker.grants.retain(|key, _| key.account != account || key.widget != who);
}
fn grant(broker: &mut Broker, subject: &str, who: &str, may: May, lists: &[String]) {
    if !may.has(Can::TasksSee) { return; }
    let change = may.has(Can::TasksChange).then_some(Capability::Modify);
    let delete = may.has(Can::TasksDelete).then_some(Capability::Trash);
    let with = |first| std::iter::once(first).chain(change).chain(delete).collect::<Vec<_>>();
    broker.grant(key(subject, who, Resource::TaskLists), &with(Capability::Choose));
    for id in lists.iter().filter(|id| super::tasks::choosable(id)) {
        broker.grant(key(subject, who, Resource::TaskList(id.clone())), &with(Capability::View));
    }
}
fn items(reply: &Value) -> impl Iterator<Item = &Value> {
    reply["items"].as_array().into_iter().flatten()
}
fn list(item: &Value) -> Option<TaskList> {
    let id = item["id"].as_str().filter(|id| super::tasks::choosable(id))?;
    Some(TaskList { id: id.into(), title: title(item, "Unnamed list") })
}
fn title(item: &Value, fallback: &str) -> String {
    let text = plain_text(item["title"].as_str().unwrap_or(""), 1024);
    if text.is_empty() { fallback.into() } else { text }
}
fn task(item: &Value) -> Option<Task> {
    if item["deleted"] == true { return None; }
    let id = |name: &str| item[name].as_str().filter(|id| super::valid_segment(id)).map(str::to_string);
    let notes = item["notes"].as_str().unwrap_or("").split('\n').map(|l| plain_text(l, 8192)).collect::<Vec<_>>().join("\n");
    let completed = match item["status"].as_str()? {
        "completed" => true,
        "needsAction" => false,
        _ => return None,
    };
    // Google's due date is a civil date. Do not convert it to the local time zone.
    let due = item["due"].as_str().and_then(|s| {
        chrono::DateTime::parse_from_rfc3339(s).ok()?;
        let day = s.get(..10)?;
        chrono::NaiveDate::parse_from_str(day, "%Y-%m-%d").ok()?;
        Some(day.to_owned())
    });
    Some(Task { id: id("id")?, title: title(item, "(No title)"), notes, due, completed, parent: id("parent"), position: plain_text(item["position"].as_str().unwrap_or(""), 64) })
}
