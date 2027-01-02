//! Luna's part of accounts: signing in, and what each may be used for. What to do with them is a
//! widget's part (widgets.rs is where it asks): Luna shows no mail of her own.
//! They answer to Luna's own bubble, on your click; agents, chats and websites can't call them.
use super::change::{Changes, Outcome};
use super::permissions::{catalogue, Can, May};
use super::{letter, mail, new_id, proof, provider::{Client, Endpoints}, vault::Vault, widgets, Claims, Provider, SignIn, Store};
use crate::accounts::connection::State as Stage;
use crate::google_connections::{agenda::{Agenda, Calendar, Calendars, Event, Span}, inbox::{self, Act, Mail, Mark, Readers, View}};
use crate::google_connections::task_lists::{Task, TaskList, TaskLists, TaskView};
use crate::google_connections::{events, tasks::Change, Method};
use crate::SharedAgent;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, Weak};
use std::time::{Duration, Instant};
use tauri::{AppHandle, WebviewWindow};

type R<T> = Result<T, String>;
/// Only where Luna can keep her agents away from what she shows.
const OFFERED: bool = cfg!(all(windows, feature = "local-build"));
/// Mail and events read this recently are shown again instead of asking for it again.
const FRESH: Duration = Duration::from_secs(45);
/// How often a task list is checked while its widget is open, and while it's closed.
const TASKS_SHOWN: Duration = Duration::from_secs(30);
const TASKS_CLOSED: Duration = Duration::from_secs(5 * 60);

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ReadMode { Open, Visible, Background, Refresh }

impl ReadMode {
    pub(super) fn shown(refresh: Option<bool>, visible: Option<bool>) -> Self {
        if refresh == Some(true) { Self::Refresh }
        else if visible == Some(true) { Self::Visible }
        else { Self::Open }
    }
    fn recent(self, elapsed: Duration) -> bool {
        elapsed < match self {
            Self::Open => FRESH,
            Self::Visible => Duration::from_secs(5),
            Self::Background => Duration::from_secs(15),
            Self::Refresh => Duration::ZERO,
        }
    }
    /// The same for tasks, asked for less often: Google counts every Luna's requests together, and
    /// allows 50,000 a day (see docs/google-tasks.md). `ready`: Luna checks this list while its widget
    /// is closed, so opening shows what she last read; the widget's own check follows at once.
    fn recent_tasks(self, elapsed: Duration, ready: bool) -> bool {
        match self {
            Self::Open if ready => elapsed < TASKS_CLOSED + Duration::from_secs(30), // (her checks come in rounds)
            Self::Visible => elapsed < TASKS_SHOWN,
            Self::Background => elapsed < TASKS_CLOSED,
            _ => self.recent(elapsed),
        }
    }
    fn check(self, connection: &str, who: &str) -> R<()> {
        if self != Self::Background || widgets::background_allowed(connection, who) { Ok(()) }
        else { Err("Background checking is off.".into()) }
    }
}

#[test]
fn explicit_refresh_ignores_even_a_recent_result() {
    assert!(ReadMode::Open.recent(Duration::ZERO));
    assert!(!ReadMode::Refresh.recent(Duration::ZERO));
    assert!(!ReadMode::Open.recent(FRESH));
    assert!(!ReadMode::Visible.recent(Duration::from_secs(5)));
    assert!(ReadMode::Background.recent(Duration::from_secs(5)));
    assert!(!ReadMode::Background.recent(Duration::from_secs(15)));
}

#[test]
fn tasks_are_checked_less_often_but_open_at_once_when_kept_ready() {
    let s = Duration::from_secs;
    assert!(ReadMode::Visible.recent_tasks(s(29), false) && !ReadMode::Visible.recent_tasks(s(30), true));
    assert!(ReadMode::Background.recent_tasks(s(299), true) && !ReadMode::Background.recent_tasks(s(300), true));
    assert!(ReadMode::Open.recent_tasks(s(315), true), "still there just before the next closed check");
    assert!(!ReadMode::Open.recent_tasks(s(330), true), "her checks stopped working: ask");
    assert!(!ReadMode::Open.recent_tasks(FRESH, false), "not kept ready: as for mail and events");
    assert!(!ReadMode::Refresh.recent_tasks(Duration::ZERO, true), "Refresh always asks");
    assert!(24 * 3600 / TASKS_CLOSED.as_secs() <= 288, "a list checked while closed, in a day");
}

#[test]
fn automatic_checks_for_the_same_resource_share_a_read_lock() {
    let all = Accounts::default();
    let tasks = all.read_lock("home", "tasks", "chosen");
    assert!(Arc::ptr_eq(&tasks, &all.read_lock("home", "tasks", "chosen")));
    assert!(!Arc::ptr_eq(&tasks, &all.read_lock("home", "tasks", "other")));
    assert!(!Arc::ptr_eq(&tasks, &all.read_lock("work", "tasks", "chosen")));
    assert!(!Arc::ptr_eq(&tasks, &all.read_lock("home", "calendar", "chosen")));
}

/// Report only elapsed time for an uncached read. No account or request data goes in the log.
fn note_read(kind: &str, started: Instant, sign_in: Duration, list: Duration, details: Duration) {
    let total = started.elapsed();
    if total < Duration::from_millis(450) { return; }
    let local = total.saturating_sub(sign_in + list + details);
    crate::util::log(&format!("widget read timing: {kind} {} ms (sign-in {} ms, provider list {} ms, provider details {} ms, other Luna work {} ms)",
        total.as_millis(), sign_in.as_millis(), list.as_millis(), details.as_millis(), local.as_millis()));
}

fn timed<T>(spent: &Mutex<Duration>, work: impl FnOnce() -> T) -> T {
    let start = Instant::now();
    let result = work();
    *lock(spent) += start.elapsed();
    result
}

type ReadLocks = Mutex<BTreeMap<(String, &'static str, String), Weak<Mutex<()>>>>;

#[derive(Default)]
pub(super) struct Accounts {
    read_locks: ReadLocks,
    claims: Arc<Claims>,
    list: Mutex<Vec<Arc<SignIn>>>,
    /// The one waiting for you in the browser.
    pending: Mutex<Option<Arc<SignIn>>>,
    pub(super) readers: Readers,
    pub(super) calendars: Calendars,
    pub(super) task_lists: TaskLists,
    task_views: Mutex<BTreeMap<(String, String), (Instant, TaskView)>>,
    task_choices: Mutex<BTreeMap<(String, String), Vec<TaskList>>>,
    /// What became of the letters that went out, by their mark (see letter.rs).
    pub(super) sent: Mutex<Changes>,
    /// By connection and view (see `seen`). In memory only, and gone with the connection. No time:
    /// something changed since, so it's only good for what an email says.
    read: Mutex<BTreeMap<(String, String), (Option<Instant>, Vec<Mail>)>>,
    /// The same, by connection, calendar and days (none: what's coming up).
    agendas: Mutex<BTreeMap<(String, String, String), (Instant, Agenda)>>,
    /// The calendars Luna last let you choose from, by connection.
    choices: Mutex<BTreeMap<String, Vec<Calendar>>>,
}

pub(super) fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Reads the saved sign-ins the first time. Never on the main thread.
pub(super) fn accounts() -> &'static Accounts {
    static ACCOUNTS: OnceLock<Accounts> = OnceLock::new();
    ACCOUNTS.get_or_init(|| {
        let all = Accounts::default();
        if OFFERED && crate::write_scope::guarded() {
            for (provider, id) in Vault::list().unwrap_or_default() {
                let Ok(vault) = Vault::new(provider, &id) else { continue };
                // (one that can't be read is still listed, so it can be removed)
                // (signing in again is as today's Luna; staying signed in is as the one you signed in to)
                let client = registered(provider).or_else(|| Some(vault.load().ok()??.client)).unwrap_or_default();
                let this = sign_in(&all, id, provider, client, vault);
                all.admit(&this);
                lock(&all.list).push(Arc::new(this));
            }
        }
        all
    })
}

fn sign_in(all: &Accounts, id: String, provider: Provider, client: Client, vault: Vault) -> SignIn {
    let signer = if provider == Provider::Google { signer() } else { None };
    SignIn::new(id, all.claims.clone(), provider, client, Endpoints::real(provider), Box::new(vault), signer)
}

/// Ties a Google sign-in to this computer, where it has a security chip.
fn signer() -> Option<Box<dyn proof::Signer>> {
    #[cfg(windows)]
    match proof::Chip::open("Luna account sign-in") {
        Ok(chip) => return Some(Box::new(chip)),
        Err(e) => crate::util::log(&format!("Google sign-ins can't be tied to this computer's security chip ({e}).")),
    }
    None
}

impl Accounts {
    fn read_lock(&self, connection: &str, service: &'static str, resource: &str) -> Arc<Mutex<()>> {
        let mut locks = lock(&self.read_locks);
        locks.retain(|_, gate| gate.strong_count() > 0);
        let gate = locks.entry((connection.into(), service, resource.into())).or_default();
        if let Some(active) = gate.upgrade() { return active; }
        let fresh = Arc::new(Mutex::new(()));
        *gate = Arc::downgrade(&fresh);
        fresh
    }

    pub(super) fn find(&self, id: &str) -> R<Arc<SignIn>> {
        lock(&self.list).iter().find(|s| s.id == id).cloned().ok_or_else(|| "That account isn't connected any more.".into())
    }
    pub(super) fn all(&self) -> Vec<Arc<SignIn>> { lock(&self.list).clone() }

    /// One browser page at a time.
    fn wait_for(&self, this: &Arc<SignIn>) -> R<()> {
        let mut pending = lock(&self.pending);
        if pending.is_some() { return Err("Finish or cancel the other sign-in first.".into()); }
        *pending = Some(this.clone());
        Ok(())
    }

    /// Signed in, or its permissions changed: each widget may do its part, within what the account
    /// allows. Luna reads nothing for herself.
    fn admit(&self, this: &SignIn) {
        if !matches!(this.state(), Stage::Connected(_) | Stage::Refreshing { .. }) { return; }
        let Some(account) = this.account() else { return };
        self.readers.connected(this.provider, &account.id, this.may(), &widgets::readers_of(&this.id));
        if this.provider == Provider::Google {
            self.calendars.connected(&account.id, this.may(), &widgets::calendars_of(&this.id));
            self.task_lists.connected(&account.id, this.may(), &widgets::task_lists_of(&this.id));
        }
    }

    /// Nothing read from this connection is kept.
    fn forget(&self, connection: &str) {
        lock(&self.read).retain(|(id, _), _| id != connection);
        lock(&self.agendas).retain(|(id, ..), _| id != connection);
        lock(&self.choices).remove(connection);
        lock(&self.task_views).retain(|(id, _), _| id != connection);
        lock(&self.task_choices).retain(|(id, _), _| id != connection);
    }

    /// Your calendars in one account, for Luna to let you choose one for `who`.
    pub(super) fn calendars(&self, this: &SignIn, who: &str) -> R<Vec<Calendar>> {
        let account = this.account().ok_or("That account isn't connected any more.")?;
        let access = this.access()?;
        let all = self.calendars.choices(&account.id, who, &|url: &tauri::Url| mail::get(this.provider, url, &access))?;
        let mut choices = lock(&self.choices);
        if self.find(&this.id).is_ok() { choices.insert(this.id.clone(), all.clone()); }
        Ok(all)
    }
    /// One of those, by its id.
    pub(super) fn choice(&self, connection: &str, id: &str) -> Option<Calendar> {
        lock(&self.choices).get(connection)?.iter().find(|c| c.id == id).cloned()
    }

    /// What's on in a calendar you chose for `who`: what's coming up, unless it asks for other days.
    pub(super) fn agenda(&self, this: &SignIn, who: &str, calendar: &str, span: Option<Span>, mode: ReadMode) -> R<Agenda> {
        let started = Instant::now();
        let account = this.account().ok_or("That account isn't connected any more.")?;
        let place = (this.id.clone(), calendar.to_string(), span.map(|s| format!("{} {}", s.from, s.to)).unwrap_or_default());
        let recent = || {
            let saved = lock(&self.agendas).get(&place).filter(|(at, _)| mode.recent(at.elapsed())).map(|(_, agenda)| agenda.clone());
            saved.filter(|_| self.calendars.may(&account.id, who, calendar))
        };
        if let Some(saved) = recent() { return Ok(saved); }
        let gate = self.read_lock(&this.id, "calendar", calendar);
        let _reading = lock(&gate);
        if let Some(saved) = recent() { return Ok(saved); }
        mode.check(&this.id, who)?;
        let sign_in = Mutex::new(Duration::ZERO);
        let list = Mutex::new(Duration::ZERO);
        let result = (|| {
            let access = timed(&sign_in, || this.access())?;
            let agenda = self.calendars.agenda(&account.id, who, calendar, span.unwrap_or_else(|| Span::coming(chrono::Utc::now())), &|url: &tauri::Url| timed(&list, || {
                mode.check(&this.id, who)?;
                mail::get(this.provider, url, &access)
            }))?;
            mode.check(&this.id, who)?;
            let mut agendas = lock(&self.agendas);
            agendas.retain(|(_, _, days), (at, _)| days.is_empty() || at.elapsed() < FRESH * 80);
            if self.find(&this.id).is_ok() { agendas.insert(place, (Instant::now(), agenda.clone())); }
            Ok(agenda)
        })();
        note_read("calendar", started, *lock(&sign_in), *lock(&list), Duration::ZERO);
        result
    }

    /// An event in a calendar as a widget was last given it.
    pub(super) fn event_listed(&self, connection: &str, calendar: &str, id: &str) -> Option<Event> {
        lock(&self.agendas).iter().filter(|((c, k, _), _)| c == connection && k == calendar)
            .flat_map(|(_, (_, agenda))| &agenda.events).find(|e| e.id == id).cloned()
    }

    /// One change to your events that you made in the widget `who`. `confirmed`: Luna asked you.
    pub(super) fn change_events(&self, this: &SignIn, who: &str, calendar: &str, change: &events::Change, confirmed: bool) -> Result<(), mail::Unfinished> {
        let failed = |why: &str| (Outcome::Failed, why.to_string());
        if !crate::write_scope::private_view_open() { return Err(failed("Open the widget first.")); }
        let account = this.account().ok_or_else(|| failed("That account isn't connected any more."))?;
        let change = match change.names() {
            None => change.clone(),
            Some((id, all)) => {
                let one = self.event_listed(&this.id, calendar, id).ok_or_else(|| failed("That event isn't in the calendar any more. Refresh first."))?;
                if !one.yours && !matches!(change, events::Change::Delete { .. }) { return Err(failed("Someone else made this event, so only they can change it.")); }
                match (all, one.series) {
                    (true, Some(series)) => change.to(&series),
                    (true, None) => return Err(failed("This event doesn't repeat.")),
                    (false, Some(_)) if change.destination().is_some() => return Err(failed("One event of a series can't move to another calendar.")),
                    (false, _) => change.clone(),
                }
            }
        };
        let access = this.access().map_err(|why| failed(&why))?;
        let done = self.calendars.change(&account.id, who, calendar, &change, confirmed, failed("Luna can't save that. Check the title and the times, and that this widget may change this calendar."),
            |method, url, body| mail::send(this.provider, method, url, body, &access));
        if matches!(done, Err((Outcome::Failed, _))) { return done; }
        // Nothing keeps showing what was there before. (A read that's under way ends first.)
        for calendar in std::iter::once(calendar).chain(change.destination()) {
            let gate = self.read_lock(&this.id, "calendar", calendar);
            let _reading = lock(&gate);
            lock(&self.agendas).retain(|(c, k, _), _| *c != this.id || k != calendar);
        }
        done
    }

    /// Several calendars side by side, of one account or more: their events, and what went wrong.
    pub(super) fn agenda_of(&self, some: &[(Arc<SignIn>, String)], who: &str, span: Option<Span>, mode: ReadMode) -> Value {
        let answers: Vec<_> = std::thread::scope(|s| {
            let asked: Vec<_> = some.iter().map(|(this, calendar)| s.spawn(move || self.agenda(this, who, calendar, span, mode))).collect();
            asked.into_iter().map(|a| a.join().unwrap_or_else(|_| Err("It couldn't be read.".into()))).collect()
        });
        let (mut events, mut problems, mut more) = (vec![], vec![], false);
        for ((this, calendar), answer) in some.iter().zip(answers) {
            match answer {
                Ok(agenda) => {
                    more |= agenda.more;
                    events.extend(agenda.events.into_iter().map(|e| {
                        let mut one = json!(e);
                        one["account"] = this.id.clone().into();
                        one["calendar"] = calendar.clone().into();
                        one["repeats"] = e.series.is_some().into();
                        one
                    }));
                }
                Err(why) => problems.push(json!({ "account": this.id, "calendar": calendar, "why": why })),
            }
        }
        json!({ "events": events, "problems": problems, "more": more })
    }

    /// Task lists for this widget's trusted picker.
    pub(super) fn task_lists(&self, this: &SignIn, who: &str) -> R<Vec<TaskList>> {
        let account = this.account().ok_or("That account isn't connected any more.")?;
        let access = this.access()?;
        let all = self.task_lists.choices(&account.id, who, &|url: &tauri::Url| mail::get(this.provider, url, &access))?;
        let mut choices = lock(&self.task_choices);
        if self.find(&this.id).is_ok() { choices.insert((this.id.clone(), who.into()), all.clone()); }
        Ok(all)
    }
    /// One of those, by its id.
    pub(super) fn task_choice(&self, connection: &str, who: &str, id: &str) -> Option<TaskList> {
        lock(&self.task_choices).get(&(connection.into(), who.into()))?.iter().find(|c| c.id == id).cloned()
    }

    /// Tasks in the list you chose for `who`.
    pub(super) fn tasks(&self, this: &SignIn, who: &str, list_id: &str, mode: ReadMode) -> R<TaskView> {
        let started = Instant::now();
        let account = this.account().ok_or("That account isn't connected any more.")?;
        let place = (this.id.clone(), list_id.to_string());
        let ready = mode == ReadMode::Open && widgets::background_allowed(&this.id, who);
        let recent = || {
            let saved = lock(&self.task_views).get(&place).filter(|(at, _)| mode.recent_tasks(at.elapsed(), ready)).map(|(_, tasks)| tasks.clone());
            saved.filter(|_| self.task_lists.may(&account.id, who, list_id))
        };
        if let Some(saved) = recent() { return Ok(saved); }
        let gate = self.read_lock(&this.id, "tasks", list_id);
        let _reading = lock(&gate);
        if let Some(saved) = recent() { return Ok(saved); }
        mode.check(&this.id, who)?;
        let sign_in = Mutex::new(Duration::ZERO);
        let list = Mutex::new(Duration::ZERO);
        let result = (|| {
            let access = timed(&sign_in, || this.access())?;
            let tasks = self.task_lists.tasks(&account.id, who, list_id, &|url: &tauri::Url| timed(&list, || {
                mode.check(&this.id, who)?;
                mail::get(this.provider, url, &access)
            }))?;
            mode.check(&this.id, who)?;
            let mut task_views = lock(&self.task_views);
            if self.find(&this.id).is_ok() { task_views.insert(place, (Instant::now(), tasks.clone())); }
            Ok(tasks)
        })();
        note_read("tasks", started, *lock(&sign_in), *lock(&list), Duration::ZERO);
        result
    }

    /// A task in a list as a widget was last given it.
    pub(super) fn task_listed(&self, connection: &str, list: &str, id: &str) -> Option<Task> {
        lock(&self.task_views).get(&(connection.into(), list.into()))?.1.tasks.iter().find(|t| t.id == id).cloned()
    }

    /// One change to your tasks that you made in the widget `who`. `confirmed`: Luna asked you.
    /// Once it's done the lists are read again, so nothing shows what was there before.
    pub(super) fn change_tasks(&self, this: &SignIn, who: &str, list: &str, change: &Change, confirmed: bool) -> Result<(), mail::Unfinished> {
        let failed = |why: &str| (Outcome::Failed, why.to_string());
        if !crate::write_scope::private_view_open() { return Err(failed("Open the widget first.")); }
        let account = this.account().ok_or_else(|| failed("That account isn't connected any more."))?;
        if change.names(list).into_iter().any(|(list, id)| self.task_listed(&this.id, list, id).is_none()) {
            return Err(failed("That task isn't in the list any more. Refresh first."));
        }
        let access = this.access().map_err(|why| failed(&why))?;
        let done = self.task_lists.change(&account.id, who, list, change, confirmed, failed("This widget isn't allowed to do that with this list. You can allow it under Accounts."),
            |method, url, body| mail::send(this.provider, method, url, body, &access));
        if matches!(done, Err((Outcome::Failed, _))) || matches!(change, Change::CreateList { .. }) { return done; }
        for list in std::iter::once(list).chain(change.destination()) {
            let again = done.is_ok() && !matches!(change, Change::DeleteList {}) && self.tasks(this, who, list, ReadMode::Refresh).is_ok();
            if !again { lock(&self.task_views).remove(&(this.id.clone(), list.to_string())); }
        }
        done
    }

    /// Several lists side by side, of one account or more: their tasks, and what went wrong.
    pub(super) fn tasks_of(&self, some: &[(Arc<SignIn>, String)], who: &str, mode: ReadMode) -> Value {
        let answers: Vec<_> = std::thread::scope(|s| {
            let asked: Vec<_> = some.iter().map(|(this, list)| s.spawn(move || self.tasks(this, who, list, mode))).collect();
            asked.into_iter().map(|a| a.join().unwrap_or_else(|_| Err("It couldn't be read.".into()))).collect()
        });
        let (mut items, mut problems, mut more) = (vec![], vec![], false);
        for ((this, list), answer) in some.iter().zip(answers) {
            match answer {
                Ok(tasks) => {
                    more |= tasks.more;
                    items.extend(tasks.tasks.into_iter().map(|e| json!({ "account": this.id, "list": list, "id": e.id, "title": e.title, "notes": e.notes,
                        "due": e.due, "completed": e.completed, "parent": e.parent, "position": e.position })));
                }
                Err(why) => problems.push(json!({ "account": this.id, "list": list, "why": why })),
            }
        }
        json!({ "tasks": items, "problems": problems, "more": more })
    }

    /// One account's mail, for `who`.
    pub(super) fn mail(&self, this: &SignIn, who: &str, view: &View, mode: ReadMode) -> R<Vec<Mail>> {
        let started = Instant::now();
        let account = this.account().ok_or("That account isn't connected any more.")?;
        if !this.may().has(Can::MailSee) { return Err("Nobody may see these emails. You can allow it in Settings → Accounts.".into()); }
        let place = (this.id.clone(), format!("{view:?}"));
        let recent = || {
            let saved = lock(&self.read).get(&place).filter(|(at, _)| at.is_some_and(|at| mode.recent(at.elapsed()))).map(|(_, mail)| mail.clone());
            saved.filter(|_| if view.search.is_some() { self.readers.may_search(this.provider, &account.id, who) } else { self.readers.may(this.provider, &account.id, who) })
        };
        if let Some(saved) = recent() { return Ok(saved); }
        let gate = self.read_lock(&this.id, "mail", "");
        let _reading = lock(&gate);
        if let Some(saved) = recent() { return Ok(saved); }
        mode.check(&this.id, who)?;
        let mut previous = Vec::new();
        if this.provider == Provider::Google && self.readers.may(this.provider, &account.id, who) {
            // (what's in this view first: it's looked through in this order)
            let read = lock(&self.read);
            previous = read.get(&place).into_iter().chain(read.iter().filter(|(at, _)| at.0 == this.id && **at != place).map(|(_, kept)| kept))
                .flat_map(|(_, mail)| mail.iter().cloned()).collect();
        }
        let sign_in = Mutex::new(Duration::ZERO);
        let list = Mutex::new(Duration::ZERO);
        let details = Mutex::new(Duration::ZERO);
        let result = (|| {
            let access = timed(&sign_in, || this.access())?;
            let begun = Instant::now();
            let mail = self.readers.read(this.provider, &account.id, who, view, &previous,
                &|url: &tauri::Url| {
                    mode.check(&this.id, who)?;
                    let answer = mail::get(this.provider, url, &access);
                    // (several are asked side by side: the last one counts)
                    let mut list = lock(&list);
                    *list = (*list).max(begun.elapsed());
                    answer
                },
                &|urls: &[tauri::Url]| timed(&details, || mail::get_all(this.provider, urls, &access, || mode.check(&this.id, who))))?;
            mode.check(&this.id, who)?;
            let mut read = lock(&self.read);
            // (disconnected in this very moment: nothing of it stays)
            if self.find(&this.id).is_ok() {
                // (the inbox stays; of everything else you looked at, a few)
                let inbox = format!("{:?}", View::default());
                if read.keys().filter(|(id, _)| *id == this.id).count() > 6 { read.retain(|(id, seen), _| *id != this.id || *seen == inbox); }
                read.insert(place.clone(), (Some(Instant::now()), mail.clone()));
            }
            Ok(mail)
        })();
        note_read("mail", started, *lock(&sign_in), *lock(&list), *lock(&details));
        result
    }

    /// One thing you did in the widget `who`.
    pub(super) fn act(&self, this: &SignIn, who: &str, act: Act<'_>) -> Result<Value, mail::Unfinished> {
        let failed = |why: String| (Outcome::Failed, why);
        if !crate::write_scope::private_view_open() { return Err(failed("Open the widget first.".into())); }
        let account = this.account().ok_or_else(|| failed("That account isn't connected any more.".into()))?;
        let access = this.access().map_err(failed)?;
        let outcome = std::cell::Cell::new(Outcome::Failed);
        self.readers.act(this.provider, &account.id, who, act, &|method, url, body| {
            let done = match (method, body) {
                (Method::Get, _) => return mail::get(this.provider, url, &access),
                (Method::Post, Some(body)) => mail::change(this.provider, url, body, &access),
                (method, body) => mail::send(this.provider, method, url, body, &access),
            };
            done.map(|()| None).map_err(|(how, why)| { outcome.set(how); why })
        }).map_err(|why| (outcome.get(), why))
    }

    /// Mark or move an email in a list the widget was given.
    pub(super) fn mark_mail(&self, this: &SignIn, who: &str, id: &str, mark: &Mark) -> Result<(), mail::Unfinished> {
        if self.listed(&this.id, id).is_none() { return Err((Outcome::Failed, "That email isn't in the list any more. Refresh first.".into())); }
        let done = self.act(this, who, Act::Mark { message: id, mark }).map(|_| ());
        if !matches!(done, Err((Outcome::Failed, _))) { self.stale(&this.id); }
        done
    }

    /// Your own folders or labels in one account.
    pub(super) fn mail_folders(&self, this: &SignIn, who: &str) -> R<Vec<Value>> {
        Ok(inbox::named(this.provider, &self.act(this, who, Act::Folders).map_err(|(_, why)| why)?))
    }

    /// One file that came with an email you opened, whole.
    pub(super) fn mail_file(&self, this: &SignIn, who: &str, id: &str, file: &letter::File) -> R<Vec<u8>> {
        if let Some(data) = &file.data { return Ok(data.clone()); }
        let got = self.act(this, who, Act::File { message: id, file: &file.id }).map_err(|(_, why)| why)?;
        letter::contents(this.provider, &got).ok_or_else(|| format!("“{}” couldn't be read.", file.name))
    }

    /// An email you opened, taken apart.
    pub(super) fn letter(&self, this: &SignIn, who: &str, id: &str) -> R<letter::Opened> {
        let got = self.act(this, who, Act::Open(id)).map_err(|(_, why)| why)?;
        let me = this.account().map(|a| a.email).unwrap_or_default();
        let mut opened = letter::opened(this.provider, &got, &me);
        if opened.more_files {
            opened.files = letter::outlook_files(&self.act(this, who, Act::Files(id)).map_err(|(_, why)| why)?);
        }
        Ok(opened)
    }

    /// An email in the list a widget was last given. For what Luna tells you about it.
    pub(super) fn listed(&self, connection: &str, id: &str) -> Option<Mail> {
        lock(&self.read).iter().filter(|((c, _), _)| c == connection).flat_map(|(_, (_, mail))| mail).find(|m| m.id == id).cloned()
    }
    /// Ask again next time.
    pub(super) fn stale(&self, connection: &str) {
        // Wait out a read already underway so it cannot repopulate the old inbox after a change.
        let gate = self.read_lock(connection, "mail", "");
        let _reading = lock(&gate);
        for (_, (at, _)) in lock(&self.read).iter_mut().filter(|((id, _), _)| id == connection) { *at = None; }
    }

    /// Several accounts side by side: their mail together, newest first, and what went wrong.
    pub(super) fn mail_of(&self, some: &[Arc<SignIn>], who: &str, view: &View, mode: ReadMode) -> Value {
        let answers: Vec<_> = std::thread::scope(|s| {
            let asked: Vec<_> = some.iter().map(|this| s.spawn(move || self.mail(this, who, view, mode))).collect();
            asked.into_iter().map(|a| a.join().unwrap_or_else(|_| Err("It couldn't be read.".into()))).collect()
        });
        let (mut mail, mut problems, mut more) = (vec![], vec![], false);
        for (this, answer) in some.iter().zip(answers) {
            match answer {
                Ok(some) => {
                    more |= some.len() >= view.count;
                    mail.extend(some.into_iter().map(|m| (m.at, json!({ "account": this.id, "id": m.id, "from": m.from, "to": m.to, "subject": m.subject, "at": m.at, "unread": m.unread, "starred": m.starred }))));
                }
                Err(why) => problems.push(json!({ "account": this.id, "why": why })),
            }
        }
        mail.sort_by_key(|(at, _)| std::cmp::Reverse(*at));
        json!({ "mail": mail.into_iter().map(|(_, m)| m).collect::<Vec<_>>(), "problems": problems, "more": more })
    }

    fn status(&self) -> Value {
        let list: Vec<_> = lock(&self.list).iter().map(|s| json!({
            "id": s.id, "provider": s.provider.id(), "email": s.account().map(|a| a.email),
            "signedIn": matches!(s.state(), Stage::Connected(_) | Stage::Refreshing { .. }),
            "may": s.may(), "holds": s.holds(), "widgets": widgets::of(&s.id),
        })).collect();
        json!({ "offered": true, "permissions": catalogue(), "protected": crate::write_scope::guarded(),
            "providers": Provider::ALL.map(|p| json!({ "id": p.id(), "name": p.name(), "ready": registered(p).is_some() })),
            "connecting": lock(&self.pending).as_ref().map(|s| s.provider.id()), "accounts": list })
    }
}

/// A maintainer may explicitly point an isolated preview at a desktop registration.
/// This is a launch-only input, not a setting or an IPC command. Keep the contents
/// and the source path out of logs and never copy the file into the preview.
#[cfg(any(test, all(windows, feature = "local-build")))]
pub(super) fn isolated_google(profile: Option<&std::path::Path>, file: Option<&std::path::Path>) -> Option<Client> {
    use std::io::Read;
    let _isolated = profile.filter(|p| p.is_absolute())?;
    let file = file.filter(|p| p.is_absolute())?;
    let info = std::fs::symlink_metadata(file).ok()?;
    const MAX: u64 = 16 * 1024;
    if !info.is_file() || info.len() > MAX { return None; }
    let mut text = String::new();
    std::fs::File::open(file).ok()?.take(MAX + 1).read_to_string(&mut text).ok()?;
    if text.len() as u64 > MAX { return None; }
    Client::from_google_file(&text).ok()
}

/// Packaged registration takes priority. Ordinary launches never use a maintainer's
/// file, even if the launcher variable was inherited.
pub(super) fn registered(provider: Provider) -> Option<Client> {
    if let Some(client) = embedded_registration(provider) { return Some(client); }
    #[cfg(all(windows, feature = "local-build"))]
    if provider == Provider::Google {
        static GOOGLE: OnceLock<Option<Client>> = OnceLock::new();
        return GOOGLE.get_or_init(|| {
            let profile = std::env::var_os("LUNA_ISOLATED_PROFILE");
            let file = std::env::var_os("LUNA_TEST_GOOGLE_REGISTRATION");
            isolated_google(profile.as_deref().map(std::path::Path::new), file.as_deref().map(std::path::Path::new))
        }).clone();
    }
    None
}

pub(super) fn embedded_registration(provider: Provider) -> Option<Client> {
    let made = match provider {
        Provider::Google => Client::from_google_file(include_str!(concat!(env!("OUT_DIR"), "/google.json"))),
        Provider::Microsoft => Client::from_microsoft_id(include_str!(concat!(env!("OUT_DIR"), "/microsoft.txt"))),
    };
    made.ok()
}

/// Providers end a sign-in that nobody uses for months, so each is renewed while Luna runs, also
/// when you never look at your mail. This reads no mail.
pub(crate) fn stay_signed_in() {
    if !OFFERED { return; }
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_secs(120)); // (starting comes first)
        loop {
            if Vault::list().is_ok_and(|kept| !kept.is_empty()) {
                for this in accounts().all() { this.renew(); }
            }
            std::thread::sleep(Duration::from_secs(12 * 3600));
        }
    });
}

/// Her menu came out, so a widget may open next: the sign-ins widgets use are renewed if they're
/// about to run out (once an hour at most). This reads no mail and no events.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn get_ready() {
    if !OFFERED { return; }
    std::thread::spawn(|| {
        if !Vault::list().is_ok_and(|kept| !kept.is_empty()) { return; }
        for this in accounts().all() {
            if !widgets::of(&this.id).is_empty() { std::thread::spawn(move || this.renew()); }
        }
    });
}

pub(super) fn own(label: &str) -> R<()> {
    if label != "chat" { return Err("Only Luna's own bubble can do that.".into()); }
    if !OFFERED { return Err("This version of Luna can't connect accounts.".into()); }
    if !crate::write_scope::guarded() { return Err("Luna can't keep her agents away from your accounts on this computer, so she won't connect any.".into()); }
    Ok(())
}

pub(super) async fn work<T: Send + 'static>(what: impl FnOnce() -> R<T> + Send + 'static) -> R<T> {
    tauri::async_runtime::spawn_blocking(what).await.map_err(|e| e.to_string())?
}

fn provider(id: &str) -> R<Provider> { Provider::from_id(id).ok_or_else(|| "Luna doesn't know that service.".into()) }

#[tauri::command]
pub(crate) async fn accounts_status(window: WebviewWindow) -> R<Value> {
    if !OFFERED || window.label() != "chat" { return Ok(json!({ "offered": false })); }
    work(|| Ok(accounts().status())).await
}

/// Sign in to one more account, or again to one you have (`id`). It waits for you in your
/// browser. A new one has no permissions or widget grant. Ok: its id.
#[tauri::command]
pub(crate) async fn accounts_connect(window: WebviewWindow, provider: String, id: Option<String>) -> R<String> {
    own(window.label())?;
    let provider = self::provider(&provider)?;
    work(move || {
        let all = accounts();
        let (this, new) = match id {
            Some(id) => (all.find(&id)?, false),
            None => {
                let client = registered(provider).ok_or_else(|| format!("This Luna was built without {} sign-in.", provider.name()))?;
                let id = new_id()?;
                let vault = Vault::new(provider, &id)?;
                let this = sign_in(all, id, provider, client, vault);
                (Arc::new(this), true)
            }
        };
        all.wait_for(&this)?;
        let result = this.connect(open);
        *lock(&all.pending) = None;
        result?;
        if new { lock(&all.list).push(this.clone()); }
        all.forget(&this.id);
        all.admit(&this);
        Ok(this.id.clone())
    }).await
}

/// The most any widget may do with an account from now on. More than before may need your yes in
/// the browser. `widget`: that, and what the account allows already; then it's allowed its part.
#[tauri::command]
pub(crate) async fn accounts_permit(window: WebviewWindow, app: AppHandle, id: String, may: May, widget: Option<widgets::Asking>) -> R<()> {
    own(window.label())?;
    work(move || {
        let all = accounts();
        let this = all.find(&id)?;
        let may = match &widget { Some(widget) => this.may().or(widgets::part(&app, widget, this.provider)?), None => may.sound() };
        let asks = !may.within(this.holds());
        if asks { all.wait_for(&this)?; }
        let result = this.permit(may, open);
        if asks { *lock(&all.pending) = None; }
        // (also after a problem: whatever is off now counts)
        all.forget(&this.id);
        all.admit(&this);
        result?;
        if let Some(widget) = widget { widgets::allow(&app, &widget, &this.id)?; }
        Ok(())
    }).await
}

#[tauri::command]
pub(crate) async fn accounts_cancel(window: WebviewWindow) -> R<()> {
    own(window.label())?;
    work(|| {
        let waiting = lock(&accounts().pending).clone();
        if let Some(waiting) = waiting { waiting.cancel(); }
        Ok(())
    }).await
}

/// Ok's `told`: whether the provider knows too.
#[tauri::command]
pub(crate) async fn accounts_disconnect(window: WebviewWindow, id: String) -> R<Value> {
    own(window.label())?;
    work(move || {
        let all = accounts();
        let this = all.find(&id)?;
        // no reader first, then no sign-in
        if let Some(account) = this.account() {
            all.readers.disconnected(this.provider, &account.id);
            if this.provider == Provider::Google {
                all.calendars.disconnected(&account.id);
                all.task_lists.disconnected(&account.id);
            }
        }
        widgets::disconnected(&id)?;
        let told = this.disconnect();
        all.forget(&id);
        let told = told?;
        lock(&all.list).retain(|s| s.id != id);
        all.forget(&id);
        Ok(json!({ "told": told }))
    }).await
}

/// Bring Settings back after you signed in, in your browser.
#[tauri::command]
pub(crate) fn show_accounts(window: WebviewWindow, app: AppHandle) -> R<()> {
    own(window.label())?;
    crate::open_bubble(&app, "settings")
}

/// Pause Luna's agents, then do something that puts private things on the screen. They stay paused
/// until `accounts_put_away`, or go on at once if it fails.
pub(super) fn privately<T>(agent: &SharedAgent, what: impl FnOnce() -> R<T>) -> R<T> {
    let already = crate::write_scope::private_view_open();
    crate::write_scope::open_private_view(|| agent.rest_for_private_view())?;
    let result = what();
    if result.is_err() && !already { crate::write_scope::close_private_view()?; }
    result
}

/// The widget's page is gone, and everything private with it.
#[tauri::command]
pub(crate) async fn accounts_put_away(window: WebviewWindow) -> R<()> {
    own(window.label())?;
    work(|| {
        widgets::cancel_mail_question();
        crate::write_scope::close_private_view()
    }).await
}

/// Luna's page is gone or was loaded afresh, and the widget in it too. (Not on this thread: one
/// may be opening, which takes a few seconds.)
pub(crate) fn page_gone() {
    std::thread::spawn(|| {
        widgets::cancel_mail_question();
        if let Err(e) = crate::write_scope::close_private_view() {
            crate::util::log(&format!("agent starts stay paused: {e}"));
        }
    });
}

/// Your default browser. (Not by way of Explorer, which can trip over long addresses.)
fn open(url: &str) -> R<()> {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};
        let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
        let done = unsafe { ShellExecuteW(std::ptr::null_mut(), wide("open").as_ptr(), wide(url).as_ptr(), std::ptr::null(), std::ptr::null(), SW_SHOWNORMAL) };
        if done as usize > 32 { Ok(()) } else { Err("Your browser couldn't be opened.".into()) }
    }
    #[cfg(not(windows))]
    {
        crate::util::open_with_windows(url)
    }
}
