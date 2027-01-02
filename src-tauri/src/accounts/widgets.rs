//! The line between Luna and a widget that uses your accounts.
//!
//! Luna's side is here: which widget may do what with which account, and doing it. A widget says
//! in its kind.json (`connect`) what it would like; you choose, in the widget, its accounts and
//! what it may do with each. That holds for the exact code it was made for: an update or a
//! Customize change asks again.
//!
//! The widget's side is what you see and write: a list, an email, an answer. It gets no sign-in,
//! no address and no way to ask a provider for anything itself. To send or delete something it
//! asks Luna, and Luna asks you, in her own words, about exactly what she would do. It can't
//! contact websites, open links, save anything or speak over Luna's head meanwhile: agents can
//! read files, and what's in your account would leave.
//!
//! The choices are kept like a sign-in: encrypted, in a file no agent can open.
use super::change::{Outcome, State as Change};
use super::permissions::{Can, May};
use super::{files, letter, mail, new_id};
use crate::google_connections::{agenda::{self, Calendar, Span}, events::Change as EventChange, inbox::{Act, Kind, Mark, View}, task_lists::{self, TaskList}, tasks::Change as TaskChange};
use super::{page::{accounts, lock, own, privately, work, ReadMode}, vault::Sealed};
use crate::{kinds, SharedAgent};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::{AppHandle, State, WebviewWindow};

type R<T> = Result<T, String>;

/// A widget as its page showed it when you chose.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub(crate) struct Asking {
    pub(super) kind: String,
    pub(super) target: String,
    pub(super) code: String,
    /// When you choose: what it may do.
    #[serde(default)]
    pub(super) may: May,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Grant {
    pub(super) kind: String,
    pub(super) target: String,
    pub(super) code: String,
    pub(super) connection: String,
    pub(super) may: May,
    /// The ones it may see, once you chose them.
    #[serde(default, alias = "calendar", deserialize_with = "one_or_more", skip_serializing_if = "Vec::is_empty")]
    pub(super) calendars: Vec<Calendar>,
    #[serde(default, alias = "task_list", deserialize_with = "one_or_more", skip_serializing_if = "Vec::is_empty")]
    pub(super) task_lists: Vec<TaskList>,
    #[serde(default)]
    pub(super) background: bool,
}

/// Each list is a request at every check, and Google counts them for all of Luna together.
const MOST: usize = 10;

/// (an earlier preview kept a single one)
fn one_or_more<'de, D: Deserializer<'de>, T: Deserialize<'de>>(from: D) -> Result<Vec<T>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Kept<T> { One(T), More(Vec<T>) }
    Ok(match Kept::deserialize(from)? { Kept::One(one) => vec![one], Kept::More(all) => all })
}

impl Grant {
    fn is(&self, a: &Asking) -> bool { self.kind == a.kind && self.target == a.target }
    /// As a reader of an account (see google_connections/inbox.rs): this widget, with this code.
    fn reader(&self) -> String { reader(&self.kind, &self.target, &self.code) }
}

fn reader(kind: &str, target: &str, code: &str) -> String { format!("widget\n{kind}\n{target}\n{code}") }

/// `now`, with `who.may` for one account (nothing: it's not used). What was chosen for other code
/// of the widget goes.
pub(super) fn chosen(now: &[Grant], who: &Asking, connection: &str) -> Vec<Grant> {
    // (the calendars and lists you chose stay, for as long as it may see them)
    let calendars = now.iter().find(|g| g.is(who) && g.code == who.code && g.connection == connection)
        .map(|g| g.calendars.clone()).filter(|_| who.may.has(Can::CalendarSee)).unwrap_or_default();
    let task_lists = now.iter().find(|g| g.is(who) && g.code == who.code && g.connection == connection)
        .map(|g| g.task_lists.clone()).filter(|_| who.may.has(Can::TasksSee)).unwrap_or_default();
    let mut next: Vec<Grant> = now.iter().filter(|g| !g.is(who) || (g.code == who.code && g.connection != connection)).cloned().collect();
    if !who.may.none() { next.push(Grant { kind: who.kind.clone(), target: who.target.clone(), code: who.code.clone(), connection: connection.into(), may: who.may, calendars, task_lists, background: now.iter().any(|g| g.background && g.is(who) && g.code == who.code && g.connection == connection) && has_read(who.may) }); }
    next
}

#[test]
fn closed_check_opt_in_never_follows_new_widget_code_or_lost_read_access() {
    let saved: Grant = serde_json::from_value(json!({
        "kind": "test", "target": "test.txt", "code": "first", "connection": "home",
        "may": ["mail.see"]
    })).unwrap();
    assert!(!saved.background);
    let who = Asking { kind: saved.kind.clone(), target: saved.target.clone(), code: saved.code.clone(), may: saved.may };
    let old = [Grant { background: true, ..saved }];
    assert!(chosen(&old, &who, "home")[0].background);
    let changed = chosen(&old, &Asking { code: "new".into(), ..who.clone() }, "home");
    assert!(!changed[0].background);
    let no_read = chosen(&old, &Asking { may: May::of(&[Can::MailSend]), ..who }, "home");
    assert!(!no_read[0].background);
}

/// The old choice is a hint, not a grant for the new code.
fn previous<'a>(saved: &'a [Grant], who: &Asking, connection: &str) -> Option<&'a Grant> {
    saved.iter().find(|g| g.is(who) && g.connection == connection && g.code != who.code)
}

/// Once the user has approved the current code, keep a list they already chose for this account
/// if its read permission was approved again. Do not carry closed-widget checking across.
fn approved(saved: &[Grant], who: &Asking, connection: &str) -> Vec<Grant> {
    let mut next = chosen(saved, who, connection);
    if let Some(old) = previous(saved, who, connection) {
        if let Some(grant) = next.iter_mut().find(|g| g.is(who) && g.code == who.code && g.connection == connection) {
            if grant.calendars.is_empty() && old.may.has(Can::CalendarSee) && who.may.has(Can::CalendarSee) { grant.calendars = old.calendars.clone(); }
            if grant.task_lists.is_empty() && old.may.has(Can::TasksSee) && who.may.has(Can::TasksSee) { grant.task_lists = old.task_lists.clone(); }
        }
    }
    next
}

#[test]
fn an_updated_widget_can_remember_its_list_only_after_reapproval() {
    let old: Grant = serde_json::from_value(json!({
        "kind": "tasks", "target": "tasks.txt", "code": "old", "connection": "home",
        "may": ["tasks.see"], "task_list": { "id": "list", "title": "My list" }, "background": true
    })).unwrap();
    let saved = [old];
    let ask = Asking { kind: "tasks".into(), target: "tasks.txt".into(), code: "new".into(), may: May::of(&[Can::TasksSee]) };
    assert!(previous(&saved, &ask, "work").is_none());
    assert!(!saved.iter().any(|g| g.code == ask.code));
    let after = approved(&saved, &ask, "home");
    assert_eq!(saved[0].task_lists.iter().map(|l| l.id.as_str()).collect::<Vec<_>>(), ["list"], "one list, as an earlier preview kept it");
    assert_eq!(after[0].task_lists, saved[0].task_lists);
    assert_eq!(serde_json::from_value::<Vec<Grant>>(serde_json::to_value(&after).unwrap()).unwrap(), after);
    assert!(!after[0].background);
    assert!(approved(&saved, &ask, "work")[0].task_lists.is_empty());
    let different = Asking { may: May::of(&[Can::MailSee]), ..ask };
    assert!(approved(&saved, &different, "home")[0].task_lists.is_empty());
}

fn file() -> R<Sealed> { Sealed::new("widgets", "Luna accounts for widgets") }

static KEPT: Mutex<Option<Vec<Grant>>> = Mutex::new(None);

/// (a damaged file means choosing again, never access)
fn read() -> Vec<Grant> {
    file().and_then(|f| f.read()).ok().flatten().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn kept() -> Vec<Grant> { lock(&KEPT).get_or_insert_with(read).clone() }

/// Saved before it counts.
fn keep(change: impl FnOnce(&[Grant]) -> Vec<Grant>) -> R<Vec<Grant>> {
    let mut kept = lock(&KEPT);
    let now = kept.get_or_insert_with(read);
    let next = change(now);
    if next == *now { return Ok(next); }
    file()?.write(&serde_json::to_vec(&next).map_err(|e| e.to_string())?)?;
    *kept = Some(next.clone());
    Ok(next)
}

pub(super) fn readers_of(connection: &str) -> Vec<(String, May)> {
    kept().iter().filter(|g| g.connection == connection).map(|g| (g.reader(), g.may)).collect()
}

pub(super) fn calendars_of(connection: &str) -> Vec<agenda::Part> {
    kept().iter().filter(|g| g.connection == connection).map(|g| (g.reader(), g.may, calendar_ids(&g.calendars))).collect()
}
fn calendar_ids(calendars: &[Calendar]) -> Vec<String> { calendars.iter().map(|c| c.id.clone()).collect() }

pub(super) fn task_lists_of(connection: &str) -> Vec<task_lists::Part> {
    kept().iter().filter(|g| g.connection == connection).map(|g| (g.reader(), g.may, ids(&g.task_lists))).collect()
}
fn ids(lists: &[TaskList]) -> Vec<String> { lists.iter().map(|l| l.id.clone()).collect() }

/// The widgets that use an account, to show beside it.
pub(super) fn of(connection: &str) -> Vec<Value> {
    kept().iter().filter(|g| g.connection == connection).map(|g| json!({ "kind": g.kind, "target": g.target })).collect()
}

pub(super) fn disconnected(connection: &str) -> R<()> {
    keep(|now| now.iter().filter(|g| g.connection != connection).cloned().collect()).map(|_| ())
}

/// Widgets were taken off Luna for good: what you chose for them goes too.
pub(crate) fn forget(gone: Vec<(String, String)>) {
    std::thread::spawn(move || {
        if !crate::write_scope::guarded() { return; }
        let now = kept();
        let theirs = |g: &Grant| gone.iter().any(|(kind, target)| g.kind == *kind && g.target == *target);
        if !now.iter().any(theirs) { return; }
        for g in now.iter().filter(|g| theirs(g)) { stop(g); }
        if let Err(e) = keep(|now| now.iter().filter(|g| !theirs(g)).cloned().collect()) {
            crate::util::log(&format!("A removed widget's accounts couldn't be cleared: {e}"));
        }
    });
}

fn stop(g: &Grant) {
    let all = accounts();
    let Ok(this) = all.find(&g.connection) else { return };
    if let Some(account) = this.account() {
        all.readers.stop(this.provider, &account.id, &g.reader());
        if this.provider == super::Provider::Google {
            all.calendars.stop(&account.id, &g.reader());
            all.task_lists.stop(&account.id, &g.reader());
        }
    }
}

/// The widget as installed, if its bubble is on Luna and it asks for your accounts.
fn wanting(app: &AppHandle, kind: &str, target: &str) -> R<()> {
    crate::widget_host::kept_file(app, kind, target)?;
    let manifest = kinds::find(kind).ok_or("That widget isn't installed.")?;
    if kinds::uses_accounts(&manifest) { Ok(()) } else { Err("This widget doesn't ask for your accounts.".into()) }
}

/// A slow answer is noted in Luna's log: how long, and where it went. Nothing of what was read.
fn noted<T>(what: &str, agent: &SharedAgent, read: impl FnOnce() -> R<T>) -> R<T> {
    let started = std::time::Instant::now();
    let mut paused = started;
    let result = privately(agent, || { paused = std::time::Instant::now(); read() });
    let (all, pausing) = (started.elapsed().as_millis(), (paused - started).as_millis());
    if all >= 700 { crate::util::log(&format!("slow widget read: {what} took {all} ms (pausing agents {pausing} ms, sign-in and provider {} ms)", all - pausing.min(all))); }
    result
}

fn asks(kind: &str) -> kinds::KindConnect { kinds::find(kind).and_then(|k| k.connect).unwrap_or_default() }

/// What you allow a widget: something, and only of what it asks for.
pub(super) fn part(app: &AppHandle, who: &Asking, provider: super::Provider) -> R<May> {
    wanting(app, &who.kind, &who.target)?;
    same_code(who)?;
    let asks = asks(&who.kind);
    if !asks.services.iter().any(|s| s == provider.id()) { return Err(format!("This widget doesn't use {} accounts.", provider.name())); }
    let may = who.may.sound();
    if may.none() { return Err("Choose what the widget may do first.".into()); }
    if !may.within(May::from(asks.uses).sound()) { return Err("This widget doesn't ask for that.".into()); }
    if may.each().any(|p| p.rights(provider).is_empty()) { return Err("That service isn't available with this account.".into()); }
    Ok(may)
}

/// Every file of an installed widget, as one fingerprint.
fn code(kind: &str) -> R<String> {
    let mut files = crate::widget_workspace::read_files(&kinds::dir().join(kind))?;
    if files.is_empty() { return Err("That widget isn't installed.".into()); }
    files.sort();
    let mut all = vec![];
    for (name, bytes) in &files {
        all.extend_from_slice(format!("{}:{name}:{}:", name.len(), bytes.len()).as_bytes());
        all.extend_from_slice(bytes);
    }
    Ok(super::url_text(&super::sha256(&all)))
}

fn same_code(who: &Asking) -> R<()> {
    if code(&who.kind)? == who.code { Ok(()) } else { Err("This widget changed. Close it and open it again.".into()) }
}

/// Let a widget use an account, for what `who.may` says. The account must allow that already.
pub(super) fn allow(app: &AppHandle, who: &Asking, connection: &str) -> R<()> {
    let this = accounts().find(connection)?;
    let who = &Asking { may: part(app, who, this.provider)?, ..who.clone() };
    if !who.may.within(this.may()) { return Err("This account doesn't allow that yet.".into()); }
    let kept = keep(|now| approved(now, who, connection))?;
    if let Some(grant) = kept.iter().find(|g| g.is(who) && g.connection == connection) { register(grant); }
    Ok(())
}

/// The shared readers hear what a widget may see now.
fn register(g: &Grant) {
    let all = accounts();
    let Ok(this) = all.find(&g.connection) else { return };
    let Some(account) = this.account() else { return };
    all.readers.allow(this.provider, &account.id, &g.reader(), g.may);
    if this.provider == super::Provider::Google {
        all.calendars.allow(&account.id, &g.reader(), g.may, &calendar_ids(&g.calendars));
        all.task_lists.allow(&account.id, &g.reader(), g.may, &ids(&g.task_lists));
    }
}

/// The code of an installed widget that uses your accounts, just before it's updated.
pub(crate) fn before_update(kind: &str) -> Option<String> {
    kinds::find(kind).filter(kinds::uses_accounts).and_then(|_| code(kind).ok())
}

/// You pressed Update for this widget, which said that it keeps its access: what you allowed
/// the code it replaces goes on for the new one. Anything the new one asks for besides stays off.
/// (Changed any other way, by an agent or by hand, it has to ask: see `previous`.)
pub(crate) fn updated(kind: &str, before: &str) -> R<()> {
    if !crate::write_scope::guarded() { return Ok(()); }
    let after = code(kind)?;
    let manifest = kinds::find(kind).filter(kinds::uses_accounts);
    if after == before || manifest.is_none() { return Ok(()); }
    let asks = asks(kind);
    let (declared, old) = (May::from(asks.uses).sound(), kept());
    let served: BTreeSet<_> = accounts().all().iter().filter(|s| asks.services.iter().any(|a| a == s.provider.id())).map(|s| s.id.clone()).collect();
    let next = keep(|now| carried(now, kind, (before, &after), declared, |connection| served.contains(connection)))?;
    for g in old.iter().filter(|g| g.kind == kind && g.code == before) { stop(g); }
    for g in next.iter().filter(|g| g.kind == kind && g.code == after) { register(g); }
    Ok(())
}

fn carried(now: &[Grant], kind: &str, (before, after): (&str, &str), declared: May, served: impl Fn(&str) -> bool) -> Vec<Grant> {
    now.iter().filter_map(|g| {
        if g.kind != kind || g.code != before { return Some(g.clone()); }
        let may = g.may.both(declared);
        if may.none() || !served(&g.connection) { return None; }
        let mut g = Grant { code: after.into(), may, background: g.background && has_read(may), ..g.clone() };
        if !may.has(Can::CalendarSee) { g.calendars.clear(); }
        if !may.has(Can::TasksSee) { g.task_lists.clear(); }
        Some(g)
    }).collect()
}

#[test]
fn an_update_you_press_keeps_what_you_allowed_and_nothing_more() {
    let grant = |code: &str, connection: &str, may: &[&str]| -> Grant { serde_json::from_value(json!({
        "kind": "tasks", "target": "tasks.txt", "code": code, "connection": connection, "may": may,
        "task_lists": [{ "id": "list", "title": "My list" }], "background": true })).unwrap() };
    let other = Grant { kind: "mail".into(), ..grant("1", "home", &["mail.see"]) };
    let now = [grant("1", "home", &["tasks.see", "tasks.change"]), grant("1", "work", &["tasks.see"]), grant("0", "old", &["tasks.see"]), other.clone()];
    let all = May::of(&[Can::TasksSee, Can::TasksChange, Can::TasksDelete]);
    let next = carried(&now, "tasks", ("1", "2"), all, |c| c != "work");
    assert_eq!(next, [grant("2", "home", &["tasks.see", "tasks.change"]), grant("0", "old", &["tasks.see"]), other], "never more, never for code you hadn't allowed");
    // what it no longer asks for goes, with what belonged to it
    assert!(carried(&now[..1], "tasks", ("1", "2"), May::of(&[Can::MailSee]), |_| true).is_empty());
}

fn now(who: &Asking, this: &super::SignIn) -> Option<Grant> {
    kept().into_iter().find(|g| g.is(who) && g.code == who.code && g.connection == this.id)
}

/// What a widget may do with an account now: its part, within what the account allows.
fn now_may(who: &Asking, this: &super::SignIn) -> May {
    now(who, this).map(|g| g.may).unwrap_or_default().both(this.may())
}

/// For Luna's page around a widget: what it asks for, and what you allow it with each account
/// that would do.
#[tauri::command]
pub(crate) async fn accounts_widget(window: WebviewWindow, app: AppHandle, kind: String, target: String) -> R<Value> {
    own(window.label())?;
    work(move || {
        wanting(&app, &kind, &target)?;
        let asks = asks(&kind);
        let declared = May::from(asks.uses).sound();
        let who = Asking { code: code(&kind)?, kind, target, may: May::default() };
        let saved = kept();
        let list: Vec<_> = accounts().all().iter().filter(|s| asks.services.iter().any(|a| a == s.provider.id()))
            .filter_map(|s| {
                let effective = s.may();
                let grant = saved.iter().find(|g| g.is(&who) && g.code == who.code && g.connection == s.id);
                let suggestion = previous(&saved, &who, &s.id).map_or_else(May::default, |g| g.may.both(declared).both(effective));
                Some(json!({ "id": s.id, "provider": s.provider.id(), "email": s.account()?.email,
                    "may": grant.map_or_else(May::default, |g| g.may.both(effective)), "previousMay": suggestion,
                    "calendars": grant.map(|g| g.calendars.iter().map(|c| c.title.as_str()).collect::<Vec<_>>()).unwrap_or_default(),
                    "taskLists": grant.map(|g| g.task_lists.iter().map(|l| l.title.as_str()).collect::<Vec<_>>()).unwrap_or_default(),
                    "background": grant.is_some_and(|g| g.background) }))
            }).collect();
        let changed = saved.iter().any(|g| g.is(&who) && g.code != who.code);
        Ok(json!({ "code": who.code, "accounts": list, "changed": changed }))
    }).await
}

/// What a widget may do with one account from now on: `widget.may`, or nothing.
#[tauri::command]
pub(crate) async fn accounts_widget_use(window: WebviewWindow, app: AppHandle, widget: Asking, id: String) -> R<()> {
    own(window.label())?;
    work(move || {
        if !widget.may.none() { return allow(&app, &widget, &id); }
        wanting(&app, &widget.kind, &widget.target)?;
        same_code(&widget)?;
        stop(&Grant { kind: widget.kind.clone(), target: widget.target.clone(), code: widget.code.clone(), connection: id.clone(), may: May::default(), calendars: vec![], task_lists: vec![], background: false });
        keep(|now| chosen(now, &widget, &id)).map(|_| ())
    }).await
}

fn has_read(may: May) -> bool { [Can::MailSee, Can::CalendarSee, Can::TasksSee].into_iter().any(|can| may.has(can)) }

pub(super) fn background_allowed(connection: &str, who: &str) -> bool {
    lock(&KEPT).as_ref().is_some_and(|saved| saved.iter().any(|g| g.background && g.connection == connection && g.reader() == who))
}

/// Only Luna's trusted account UI can permit reads while a widget is closed.
#[tauri::command]
pub(crate) async fn accounts_widget_background(window: WebviewWindow, app: AppHandle, widget: Asking, id: String, enabled: bool) -> R<()> {
    own(window.label())?;
    work(move || {
        wanting(&app, &widget.kind, &widget.target)?;
        same_code(&widget)?;
        let this = accounts().find(&id)?;
        if enabled && !has_read(now_may(&widget, &this)) { return Err("Allow read access first.".into()); }
        let saved = keep(|now| now.iter().cloned().map(|mut g| {
            if g.is(&widget) && g.code == widget.code && g.connection == id && (!enabled || has_read(g.may)) { g.background = enabled; }
            g
        }).collect())?;
        if enabled && !saved.iter().any(|g| g.is(&widget) && g.code == widget.code && g.connection == id && g.background) {
            return Err("That widget no longer has access.".into());
        }
        Ok(())
    }).await
}

/// One native loop: no widget frame, no credentials or lists sent to a page, no disk cache.
/// Each resource is visited at most once per cycle, even if several widgets opt in.
pub(crate) fn start_background(app: AppHandle) {
    if !cfg!(all(windows, feature = "local-build")) { return; }
    std::thread::spawn(move || {
        let mut backoff = BTreeMap::new();
        loop {
            std::thread::sleep(Duration::from_secs(15));
            if !crate::write_scope::guarded() { continue; }
            let opted: Vec<_> = lock(&KEPT).get_or_insert_with(read).iter().filter(|g| g.background).cloned().collect();
            let mut visited = BTreeSet::new();
            for g in opted {
                if wanting(&app, &g.kind, &g.target).is_err() || code(&g.kind).ok().as_ref() != Some(&g.code) { continue; }
                let all = accounts();
                let Ok(this) = all.find(&g.connection) else { continue };
                let may = g.may.both(this.may());
                let who = g.reader();
                let choices = std::iter::once((Can::MailSee, ""))
                    .chain(g.calendars.iter().map(|c| (Can::CalendarSee, c.id.as_str())))
                    .chain(g.task_lists.iter().map(|l| (Can::TasksSee, l.id.as_str())));
                for (service, resource) in choices {
                    if !may.has(service) { continue; }
                    if !background_allowed(&this.id, &who) { break; }
                    let kind = match service { Can::MailSee => "mail", Can::CalendarSee => "calendar", _ => "tasks" };
                    let key = (this.id.clone(), kind, resource.to_owned());
                    if !visited.insert(key.clone()) { continue; }
                    let (fails, after) = backoff.get(&key).copied().unwrap_or((0u32, Instant::now()));
                    if Instant::now() < after { continue; }
                    let mode = ReadMode::Background;
                    let result = match service {
                        Can::MailSee => all.mail(&this, &who, &View::default(), mode).map(|_| ()),
                        Can::CalendarSee => all.agenda(&this, &who, resource, None, mode).map(|_| ()),
                        _ => all.tasks(&this, &who, resource, mode).map(|_| ()),
                    };
                    if result.is_ok() { backoff.remove(&key); }
                    else {
                        let fails = (fails + 1).min(4);
                        backoff.insert(key, (fails, Instant::now() + Duration::from_secs(15 << fails)));
                    }
                }
            }
            backoff.retain(|key, _| visited.contains(key));
        }
    });
}

/// The latest emails in every account it may see, and what it may do with each. `folder`, `search`
/// and `pages`: see `View::read`. `account`: only that one's (a folder of your own is in one account).
#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub(crate) async fn widget_mail(window: WebviewWindow, app: AppHandle, agent: State<'_, SharedAgent>, widget: Asking, refresh: Option<bool>, visible: Option<bool>,
    folder: Option<String>, search: Option<String>, pages: Option<usize>, account: Option<String>) -> R<Value> {
    own(window.label())?;
    let agent = agent.inner().clone();
    work(move || {
        let view = View::read(folder.as_deref(), search.as_deref(), pages).ok_or("Luna doesn't know that folder.")?;
        wanting(&app, &widget.kind, &widget.target)?;
        same_code(&widget)?;
        let all = accounts();
        let mine: Vec<_> = all.all().into_iter().map(|s| (now_may(&widget, &s), s)).filter(|(may, _)| may.each().any(|p| matches!(p.can, Can::MailSee | Can::MailOpen | Can::MailSend | Can::MailChange | Can::MailDelete))).collect();
        if mine.is_empty() { return Err("Choose an account for this widget first.".into()); }
        noted("mail", &agent, || {
            // (a search looks through what's in the emails)
            let can = |may: &May| may.has(Can::MailSee) && (view.search.is_none() || may.has(Can::MailOpen));
            let asked = |s: &super::SignIn| account.as_ref().is_none_or(|id| *id == s.id);
            let seen: Vec<_> = mine.iter().filter(|(may, s)| can(may) && asked(s)).map(|(_, s)| s.clone()).collect();
            let mut answer = all.mail_of(&seen, &reader(&widget.kind, &widget.target, &widget.code), &view, ReadMode::shown(refresh, visible));
            if let Some(problems) = answer["problems"].as_array_mut() {
                problems.extend(mine.iter().filter(|(may, s)| may.has(Can::MailSee) && !can(may) && asked(s))
                    .map(|(_, s)| json!({ "account": s.id, "why": "Turn on “Open emails” under Accounts to search here." })));
            }
            answer["accounts"] = mine.iter().filter_map(|(may, s)| Some(json!({ "id": s.id, "email": s.account()?.email, "service": s.provider.id(), "can": may }))).collect();
            Ok(answer)
        })
    }).await
}

/// Your calendars in one account, for Luna's own list to choose from. The widget never gets it.
#[tauri::command]
pub(crate) async fn widget_calendars(window: WebviewWindow, app: AppHandle, agent: State<'_, SharedAgent>, widget: Asking, id: String) -> R<Vec<Value>> {
    own(window.label())?;
    let agent = agent.inner().clone();
    work(move || {
        wanting(&app, &widget.kind, &widget.target)?;
        same_code(&widget)?;
        let this = accounts().find(&id)?;
        if !now_may(&widget, &this).has(Can::CalendarSee) { return Err("This widget may not see your events with this account.".into()); }
        let chosen = now(&widget, &this).map(|g| calendar_ids(&g.calendars)).unwrap_or_default();
        let all = privately(&agent, || accounts().calendars(&this, &reader(&widget.kind, &widget.target, &widget.code)))?;
        Ok(all.into_iter().map(|c| json!({ "chosen": chosen.contains(&c.id), "id": c.id, "title": c.title })).collect())
    }).await
}

/// The calendars a widget may see from now on, of those Luna just listed.
#[tauri::command]
pub(crate) async fn widget_calendar_use(window: WebviewWindow, app: AppHandle, widget: Asking, id: String, calendars: Vec<String>) -> R<()> {
    own(window.label())?;
    work(move || {
        wanting(&app, &widget.kind, &widget.target)?;
        same_code(&widget)?;
        let all = accounts();
        let this = all.find(&id)?;
        if !now_may(&widget, &this).has(Can::CalendarSee) { return Err("This widget may not see your events with this account.".into()); }
        if calendars.is_empty() { return Err("Choose at least one calendar.".into()); }
        if calendars.len() > MOST { return Err(format!("Choose up to {MOST} calendars.")); }
        let mut some: Vec<Calendar> = vec![];
        for calendar in &calendars {
            let calendar = all.choice(&id, calendar).ok_or("Choose from the calendars again.")?;
            if !some.contains(&calendar) { some.push(calendar); }
        }
        let mut may = None;
        keep(|now| now.iter().cloned().map(|mut g| {
            if g.is(&widget) && g.code == widget.code && g.connection == id {
                may = Some(g.may);
                g.calendars = some.clone();
            }
            g
        }).collect())?;
        // (its access was taken away in this very moment)
        let may = may.ok_or("This widget may not see your events with this account.")?.both(this.may());
        let account = this.account().ok_or("That account isn't connected any more.")?;
        all.calendars.allow(&account.id, &reader(&widget.kind, &widget.target, &widget.code), may, &calendar_ids(&some));
        Ok(())
    }).await
}

/// An event you added, changed or moved in the widget. Deleting one is asked about first (see
/// `widget_mail_ask`).
#[tauri::command]
pub(crate) async fn widget_event_change(window: WebviewWindow, app: AppHandle, widget: Asking, account: String, calendar: String, change: EventChange) -> R<Value> {
    own(window.label())?;
    work(move || {
        wanting(&app, &widget.kind, &widget.target)?;
        same_code(&widget)?;
        let all = accounts();
        let this = all.find(&account)?;
        if change.needs() != Can::CalendarChange { return Err("Luna asks you about that first.".into()); }
        if !now_may(&widget, &this).has(Can::CalendarChange) { return Err("This widget isn't allowed to change your events with this account. You can allow it under Accounts.".into()); }
        Ok(done(all.change_events(&this, &reader(&widget.kind, &widget.target, &widget.code), &calendar, &change, false)))
    }).await
}

/// What's on in the calendars you chose in each account it may see. Without `from` and `to`: what's
/// coming up.
#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub(crate) async fn widget_calendar(window: WebviewWindow, app: AppHandle, agent: State<'_, SharedAgent>, widget: Asking, refresh: Option<bool>, visible: Option<bool>, from: Option<String>, to: Option<String>) -> R<Value> {
    own(window.label())?;
    let agent = agent.inner().clone();
    work(move || {
        wanting(&app, &widget.kind, &widget.target)?;
        same_code(&widget)?;
        let all = accounts();
        let mine: Vec<_> = all.all().into_iter().filter(|s| now_may(&widget, s).has(Can::CalendarSee))
            .filter_map(|s| { let g = now(&widget, &s)?; (!g.calendars.is_empty()).then(|| (now_may(&widget, &s), s, g.calendars)) }).collect();
        let span = match (from, to) {
            (None, None) => None,
            (from, to) => Some(Span::read(&from.unwrap_or_default(), &to.unwrap_or_default()).ok_or("Luna can't show those days.")?),
        };
        if mine.is_empty() { return Err("Choose a calendar for this widget first.".into()); }
        noted("calendar", &agent, || {
            let some: Vec<_> = mine.iter().flat_map(|(_, s, all)| all.iter().map(move |c| (s.clone(), c.id.clone()))).collect();
            let mut answer = all.agenda_of(&some, &reader(&widget.kind, &widget.target, &widget.code), span, ReadMode::shown(refresh, visible));
            answer["accounts"] = mine.iter().filter_map(|(may, s, all)| Some(json!({ "id": s.id, "email": s.account()?.email, "service": s.provider.id(), "can": may, "calendars": all }))).collect();
            Ok(answer)
        })
    }).await
}

/// Your task lists in one account, for Luna's own list to choose from. The widget never gets it.
#[tauri::command]
pub(crate) async fn widget_task_lists(window: WebviewWindow, app: AppHandle, agent: State<'_, SharedAgent>, widget: Asking, id: String) -> R<Vec<Value>> {
    own(window.label())?;
    let agent = agent.inner().clone();
    work(move || {
        wanting(&app, &widget.kind, &widget.target)?;
        same_code(&widget)?;
        let this = accounts().find(&id)?;
        if !now_may(&widget, &this).has(Can::TasksSee) { return Err("This widget may not see your tasks with this account.".into()); }
        let chosen = now(&widget, &this).map(|g| ids(&g.task_lists)).unwrap_or_default();
        let all = privately(&agent, || accounts().task_lists(&this, &reader(&widget.kind, &widget.target, &widget.code)))?;
        Ok(all.into_iter().map(|l| json!({ "chosen": chosen.contains(&l.id), "id": l.id, "title": l.title })).collect())
    }).await
}

/// The ones a widget may see from now on, of those Luna just listed.
#[tauri::command]
pub(crate) async fn widget_task_list_use(window: WebviewWindow, app: AppHandle, widget: Asking, id: String, lists: Vec<String>) -> R<()> {
    own(window.label())?;
    work(move || {
        wanting(&app, &widget.kind, &widget.target)?;
        same_code(&widget)?;
        let all = accounts();
        let this = all.find(&id)?;
        if !now_may(&widget, &this).has(Can::TasksSee) { return Err("This widget may not see your tasks with this account.".into()); }
        if lists.is_empty() { return Err("Choose at least one list.".into()); }
        if lists.len() > MOST { return Err(format!("Choose up to {MOST} lists.")); }
        let who = reader(&widget.kind, &widget.target, &widget.code);
        let mut some: Vec<TaskList> = vec![];
        for list in &lists {
            let list = all.task_choice(&id, &who, list).ok_or("Choose from the lists again.")?;
            if !some.contains(&list) { some.push(list); }
        }
        let mut may = None;
        keep(|now| now.iter().cloned().map(|mut g| {
            if g.is(&widget) && g.code == widget.code && g.connection == id && g.may.has(Can::TasksSee) {
                may = Some(g.may);
                g.task_lists = some.clone();
            }
            g
        }).collect())?;
        // (its access was taken away in this very moment)
        let may = may.ok_or("This widget may not see your tasks with this account.")?.both(this.may());
        let account = this.account().ok_or("That account isn't connected any more.")?;
        all.task_lists.allow(&account.id, &who, may, &ids(&some));
        Ok(())
    }).await
}

/// A list got another name, or is gone: so it is for every widget that had it.
fn list_changed(this: &super::SignIn, list: &str, title: Option<&str>) {
    let saved = keep(|now| now.iter().cloned().map(|mut g| {
        if g.connection == this.id {
            match title {
                Some(title) => for l in g.task_lists.iter_mut().filter(|l| l.id == list) { l.title = crate::util::plain_text(title, 200); },
                None => g.task_lists.retain(|l| l.id != list),
            }
        }
        g
    }).collect());
    // (not saved: Google says that the list is gone, and it can be chosen again)
    if let (Ok(saved), None, Some(account)) = (saved, title, this.account()) {
        for g in saved.iter().filter(|g| g.connection == this.id && g.may.has(Can::TasksSee)) {
            accounts().task_lists.allow(&account.id, &g.reader(), g.may.both(this.may()), &ids(&g.task_lists));
        }
    }
}

fn done(result: Result<(), mail::Unfinished>) -> Value {
    let (state, why) = match result {
        Ok(()) => ("applied", String::new()),
        Err((Outcome::Unknown, why)) => ("unknown", why),
        Err((_, why)) => ("failed", why),
    };
    json!({ "state": state, "why": why })
}

/// Something you changed in the widget that you can change back: a task added, edited, completed
/// or moved. Removing one is asked about first (see `widget_mail_ask`).
#[tauri::command]
pub(crate) async fn widget_task_change(window: WebviewWindow, app: AppHandle, widget: Asking, account: String, list: String, change: TaskChange) -> R<Value> {
    own(window.label())?;
    work(move || {
        wanting(&app, &widget.kind, &widget.target)?;
        same_code(&widget)?;
        let all = accounts();
        let this = all.find(&account)?;
        if change.needs() != Can::TasksChange { return Err("Luna asks you about that first.".into()); }
        if !now_may(&widget, &this).has(Can::TasksChange) { return Err("This widget isn't allowed to change your tasks with this account. You can allow it under Accounts.".into()); }
        let result = all.change_tasks(&this, &reader(&widget.kind, &widget.target, &widget.code), &list, &change, false);
        if let (Ok(()), TaskChange::RenameList { title }) = (&result, &change) { list_changed(&this, &list, Some(title)); }
        Ok(done(result))
    }).await
}

/// Tasks in the lists you chose in each account it may see.
#[tauri::command]
pub(crate) async fn widget_tasks(window: WebviewWindow, app: AppHandle, agent: State<'_, SharedAgent>, widget: Asking, refresh: Option<bool>, visible: Option<bool>) -> R<Value> {
    own(window.label())?;
    let agent = agent.inner().clone();
    work(move || {
        wanting(&app, &widget.kind, &widget.target)?;
        same_code(&widget)?;
        let all = accounts();
        let mine: Vec<_> = all.all().into_iter().filter(|s| now_may(&widget, s).has(Can::TasksSee))
            .filter_map(|s| { let g = now(&widget, &s)?; (!g.task_lists.is_empty()).then(|| (now_may(&widget, &s), s, g.task_lists)) }).collect();
        if mine.is_empty() { return Err("Choose a list for this widget first.".into()); }
        noted("tasks", &agent, || {
            let some: Vec<_> = mine.iter().flat_map(|(_, s, lists)| lists.iter().map(move |l| (s.clone(), l.id.clone()))).collect();
            let mut answer = all.tasks_of(&some, &reader(&widget.kind, &widget.target, &widget.code), ReadMode::shown(refresh, visible));
            answer["accounts"] = mine.iter().filter_map(|(may, s, lists)| Some(json!({ "id": s.id, "email": s.account()?.email, "service": s.provider.id(), "can": may, "lists": lists }))).collect();
            Ok(answer)
        })
    }).await
}

/// The text of one email you clicked, and where an answer to it goes.
#[tauri::command]
pub(crate) async fn widget_mail_open(window: WebviewWindow, app: AppHandle, widget: Asking, account: String, id: String) -> R<Value> {
    own(window.label())?;
    work(move || {
        wanting(&app, &widget.kind, &widget.target)?;
        same_code(&widget)?;
        let all = accounts();
        let this = all.find(&account)?;
        if !now_may(&widget, &this).has(Can::MailOpen) || all.listed(&account, &id).is_none() { return Err("That email isn’t available in this widget.".into()); }
        let got = all.letter(&this, &reader(&widget.kind, &widget.target, &widget.code), &id)?;
        let files: Vec<_> = got.files.iter().map(|f| json!({ "name": f.name, "size": f.size })).collect();
        Ok(json!({ "text": got.text, "files": files, "to": got.back.to.join(", "), "others": got.back.others.map(|o| o.join(", ")), "subject": got.back.subject }))
    }).await
}

/// Your own folders or labels, in each account it may see.
#[tauri::command]
pub(crate) async fn widget_mail_folders(window: WebviewWindow, app: AppHandle, widget: Asking) -> R<Value> {
    own(window.label())?;
    work(move || {
        wanting(&app, &widget.kind, &widget.target)?;
        same_code(&widget)?;
        let all = accounts();
        let who = reader(&widget.kind, &widget.target, &widget.code);
        let list: Vec<_> = all.all().into_iter().filter(|s| now_may(&widget, s).has(Can::MailSee))
            .filter_map(|s| Some(json!({ "account": s.id, "email": s.account()?.email, "folders": all.mail_folders(&s, &who).ok()? }))).collect();
        Ok(json!(list))
    }).await
}

/// Something you did to an email that you can undo: marked, starred or moved it.
#[tauri::command]
pub(crate) async fn widget_mail_mark(window: WebviewWindow, app: AppHandle, widget: Asking, account: String, id: String, mark: Mark) -> R<Value> {
    own(window.label())?;
    work(move || {
        wanting(&app, &widget.kind, &widget.target)?;
        same_code(&widget)?;
        let all = accounts();
        let this = all.find(&account)?;
        if !now_may(&widget, &this).has(Can::MailChange) { return Err("This widget isn't allowed to sort emails with this account. You can allow it under Accounts.".into()); }
        Ok(done(all.mark_mail(&this, &reader(&widget.kind, &widget.target, &widget.code), &id, &mark)))
    }).await
}

/// Windows' own window, for you to pick files to send. Luna keeps them: the widget hears names.
#[tauri::command]
pub(crate) async fn widget_mail_attach(window: WebviewWindow, app: AppHandle, widget: Asking) -> R<Value> {
    own(window.label())?;
    let who = reader(&widget.kind, &widget.target, &widget.code);
    work(move || {
        wanting(&app, &widget.kind, &widget.target)?;
        same_code(&widget)?;
        if !crate::write_scope::private_view_open() { return Err("Open the widget first.".into()); }
        if accounts().all().iter().any(|s| now_may(&widget, s).has(Can::MailSend)) { Ok(()) } else { Err("This widget isn't allowed to send emails.".into()) }
    }).await?;
    #[cfg(windows)]
    let paths: Vec<std::path::PathBuf> = rfd::AsyncFileDialog::new().set_title("Attach to your email").pick_files().await
        .unwrap_or_default().iter().map(|f| f.path().to_owned()).collect();
    #[cfg(not(windows))]
    let paths: Vec<std::path::PathBuf> = vec![];
    work(move || {
        // (put away while you were choosing)
        if !crate::write_scope::private_view_open() { return Err("Open the widget first.".into()); }
        Ok(json!(files::picked(&who, &paths)?.into_iter().map(|(id, name, size)| json!({ "id": id, "name": name, "size": size })).collect::<Vec<_>>()))
    }).await
}

/// What a widget wants done. Nothing happens before you say yes to it.
#[derive(Deserialize)]
#[serde(tag = "do", rename_all = "lowercase")]
pub(crate) enum Ask {
    /// `about`: the email it answers or passes on, by `how`. An answer goes where that email says,
    /// whatever `to` holds. `files`: what `widget_mail_attach` called them.
    Send {
        account: String,
        #[serde(default)] to: String,
        #[serde(default)] cc: String,
        #[serde(default)] bcc: String,
        #[serde(default)] subject: String,
        text: String,
        #[serde(default)] about: Option<String>,
        #[serde(default)] how: How,
        #[serde(default)] files: Vec<String>,
    },
    /// One of the files that came with an email, by its place in the list, to Downloads.
    Save { account: String, id: String, file: usize },
    Delete { account: String, id: String },
    /// Removing a task, or a list with all its tasks.
    Tasks { account: String, list: String, change: TaskChange },
    /// Removing an event, or all of a series.
    Events { account: String, calendar: String, change: EventChange },
}

#[derive(Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum How { #[default] Reply, All, Forward }

/// Ready to be done exactly like this, once you say yes.
struct Asked {
    token: String,
    who: Asking,
    account: String,
    what: What,
}
enum What {
    /// `uncertain`: Luna needs the user to check Sent before trying again.
    Send { letter: letter::Ready, mark: String, uncertain: bool },
    Delete(String),
    Save { id: String, file: letter::File },
    Tasks { list: String, change: TaskChange },
    Events { calendar: String, change: EventChange },
}
/// One question at a time: a newer one takes its place.
static ASKED: Mutex<Option<Asked>> = Mutex::new(None);

pub(super) fn cancel_mail_question() {
    *lock(&ASKED) = None;
    files::put_away();
}

/// One durable outcome for an exact message from a provider account; never a draft or message body.
pub(super) fn record(mark: &str) -> R<Sealed> { Sealed::new(&format!("send-{mark}"), "Luna mail send journal") }

/// Get something ready, and say what Luna has to show you about it: her own reading of it, not
/// the widget's. `before: "unknown"` means Luna must ask the user to check Sent first.
#[tauri::command]
pub(crate) async fn widget_mail_ask(window: WebviewWindow, app: AppHandle, widget: Asking, ask: Ask) -> R<Value> {
    own(window.label())?;
    work(move || {
        wanting(&app, &widget.kind, &widget.target)?;
        same_code(&widget)?;
        let all = accounts();
        let who = reader(&widget.kind, &widget.target, &widget.code);
        let (account, needs) = match &ask { Ask::Send { account, .. } => (account.clone(), Can::MailSend), Ask::Delete { account, .. } => (account.clone(), Can::MailDelete),
            Ask::Save { account, .. } => (account.clone(), Can::MailOpen),
            Ask::Tasks { account, .. } => (account.clone(), Can::TasksDelete),
            Ask::Events { account, .. } => (account.clone(), Can::CalendarDelete) };
        let this = all.find(&account)?;
        if !now_may(&widget, &this).has(needs) { return Err("This widget isn't allowed to do that with this account. You can allow it in Widget Settings.".into()); }
        if !crate::write_scope::private_view_open() { return Err("Open the widget first.".into()); }
        let identity = this.account().ok_or("That account isn’t connected.")?;
        let (what, mut shown) = match ask {
            Ask::Send { to, cc, bcc, subject, text, about, how, files, .. } => {
                let how = match how { How::Reply => Kind::Reply, How::All => Kind::ReplyAll, How::Forward => Kind::Forward };
                let opened = match &about {
                    Some(id) if all.listed(&account, id).is_some() => Some(all.letter(&this, &who, id)?),
                    Some(_) => return Err("Open that email from your inbox first.".into()),
                    None => None,
                };
                let mut with = files::take(&who, &files)?;
                let mut named: Vec<String> = with.iter().map(|f| f.name.clone()).collect();
                if let (Kind::Forward, Some(id), Some(opened)) = (how, &about, &opened) {
                    named.extend(opened.files.iter().map(|f| f.name.clone()));
                    // (Outlook takes them along itself)
                    if this.provider == super::Provider::Google {
                        if opened.files.iter().map(|f| f.size).sum::<u64>() > files::room(this.provider) as u64 { return Err("The files in that email are too big to pass on from Luna.".into()); }
                        for f in &opened.files {
                            with.push(files::Attached { name: f.name.clone(), bytes: std::sync::Arc::new(all.mail_file(&this, &who, id, f)?) });
                        }
                    }
                }
                let letter = letter::ready(this.provider, &letter::Letter { to: &to, cc: &cc, bcc: &bcc, subject: &subject, text: &text,
                    about: about.as_deref().zip(opened.as_ref()).map(|(id, opened)| (how, id, opened)), files: with })?;
                let mark = letter.mark(&format!("{}:{}", this.provider.id(), identity.id));
                let saved = record(&mark)?.read()?;
                let before = match lock(&all.sent).restore(&mark, saved.as_deref())? {
                    Change::Applied => return Err("This email was already sent.".into()),
                    Change::Unknown => Some("unknown"),
                    Change::Sending(_) => return Err("This email is being sent.".into()),
                    Change::Idle | Change::Failed => None,
                };
                let shown = json!({ "do": "send", "to": letter.to.join(", "), "cc": letter.cc.join(", "), "bcc": letter.bcc.join(", "), "subject": letter.subject, "text": text,
                    "files": named, "forward": about.is_some() && how == Kind::Forward, "before": before });
                (What::Send { letter, mark, uncertain: before.is_some() }, shown)
            }
            Ask::Delete { id, .. } => {
                let one = all.listed(&account, &id).ok_or("That email isn't in the list any more. Look again first.")?;
                (What::Delete(id), json!({ "do": "delete", "sender": one.from, "subject": one.subject }))
            }
            Ask::Save { id, file, .. } => {
                let one = all.listed(&account, &id).ok_or("That email isn't in the list any more. Look again first.")?;
                let file = all.letter(&this, &who, &id)?.files.into_iter().nth(file).ok_or("That file isn't in the email any more.")?;
                let shown = json!({ "do": "save-file", "file": file.name, "size": file.size, "sender": one.from });
                (What::Save { id, file }, shown)
            }
            Ask::Tasks { list, change, .. } => {
                let named = now(&widget, &this).and_then(|g| g.task_lists.into_iter().find(|l| l.id == list)).ok_or("That list isn't in this widget any more.")?.title;
                let shown = match &change {
                    TaskChange::Delete { task } => {
                        let one = all.task_listed(&account, &list, task).ok_or("That task isn't in the list any more. Refresh first.")?;
                        json!({ "do": "delete-task", "task": one.title, "list": named })
                    }
                    TaskChange::DeleteList {} => json!({ "do": "delete-list", "list": named }),
                    _ => return Err("That doesn't need asking.".into()),
                };
                (What::Tasks { list, change }, shown)
            }
            Ask::Events { calendar, change, .. } => {
                let named = now(&widget, &this).and_then(|g| g.calendars.into_iter().find(|c| c.id == calendar)).ok_or("That calendar isn't in this widget any more.")?.title;
                let EventChange::Delete { event, all: series } = &change else { return Err("That doesn't need asking.".into()) };
                let one = all.event_listed(&account, &calendar, event).ok_or("That event isn't in the calendar any more. Refresh first.")?;
                let shown = json!({ "do": "delete-event", "event": one.title, "start": one.start, "allDay": one.all_day, "calendar": named, "series": *series, "guests": one.guests });
                (What::Events { calendar, change }, shown)
            }
        };
        let token = new_id()?;
        shown["token"] = token.clone().into();
        shown["account"] = this.account().map(|a| a.email).into();
        shown["service"] = this.provider.id().into();
        *lock(&ASKED) = Some(Asked { token, who: widget, account, what });
        Ok(shown)
    }).await
}

/// What you said to it. Ok's `state`: "applied", "failed", "unknown" (the provider never
/// answered) or "cancelled", and `why`.
#[tauri::command]
pub(crate) async fn widget_mail_answer(window: WebviewWindow, app: AppHandle, token: String, yes: bool, checked_sent: Option<bool>) -> R<Value> {
    own(window.label())?;
    work(move || {
        let asked = {
            let mut asked = lock(&ASKED);
            if asked.as_ref().is_none_or(|a| a.token != token) { return Err("Luna isn't asking that any more.".into()); }
            asked.take().ok_or("Luna isn't asking that any more.")?
        };
        if !yes { return Ok(json!({ "state": "cancelled", "why": "" })); }
        wanting(&app, &asked.who.kind, &asked.who.target)?;
        same_code(&asked.who)?;
        let all = accounts();
        let this = all.find(&asked.account)?;
        let who = reader(&asked.who.kind, &asked.who.target, &asked.who.code);
        let required = match &asked.what { What::Send { .. } => Can::MailSend, What::Delete(_) => Can::MailDelete, What::Save { .. } => Can::MailOpen, What::Tasks { .. } => Can::TasksDelete, What::Events { .. } => Can::CalendarDelete };
        if !now_may(&asked.who, &this).has(required) { return Err("This widget no longer has access to do that.".into()); }
        let result: Result<Value, mail::Unfinished> = match &asked.what {
            What::Save { id, file } => {
                let folder = crate::kind_package::downloads_dir().ok_or("Couldn't locate Downloads.")?;
                let name = files::save(&folder, &file.name, &all.mail_file(&this, &who, id, file)?)?;
                return Ok(json!({ "state": "applied", "why": "", "name": name }));
            }
            What::Events { calendar, change } => all.change_events(&this, &who, calendar, change, true).map(|()| Value::Null),
            What::Tasks { list, change } => {
                let result = all.change_tasks(&this, &who, list, change, true);
                if result.is_ok() && matches!(change, TaskChange::DeleteList {}) { list_changed(&this, list, None); }
                result.map(|()| Value::Null)
            }
            // (twice is the same as once, so nothing needs remembering)
            What::Delete(id) => {
                let done = all.act(&this, &who, Act::Delete(id));
                all.stale(&asked.account);
                done
            }
            What::Send { letter, mark, uncertain } => {
                let checked = *uncertain && checked_sent == Some(true);
                if *uncertain && !checked { return Err("Check Sent before trying again. Luna couldn't confirm whether this email went out.".into()); }
                let identity = this.account().ok_or("That account isn’t connected.")?;
                if letter.mark(&format!("{}:{}", this.provider.id(), identity.id)) != *mark {
                    return Err("The sending account changed. Review the email again.".into());
                }
                let record = record(mark)?;
                let attempt = {
                    let mut sent = lock(&all.sent);
                    let previous = sent.state(mark);
                    let attempt = sent.begin(mark, checked).map_err(|_| "This email went out already, or is on its way.")?;
                    if record.write(b"pending").is_err() {
                        let previous = if previous == Change::Unknown { Outcome::Unknown } else { Outcome::Failed };
                        sent.finished(mark, attempt, previous);
                        return Err("Luna couldn’t save the send status. No email was sent by this attempt.".into());
                    }
                    attempt
                };
                let done = all.act(&this, &who, letter.act());
                let outcome = match &done { Ok(_) => Outcome::Applied, Err((how, _)) => *how };
                let mut sent = lock(&all.sent);
                if sent.finished(mark, attempt, outcome) {
                    // If final persistence fails, the earlier "pending" record still requires a
                    // check after restart; the in-memory state remains authoritative for now.
                    match outcome {
                        Outcome::Applied => { let _ = record.write(b"applied"); }
                        Outcome::Failed => { let _ = record.write(b"failed"); }
                        Outcome::Unknown => {}
                    }
                }
                done
            }
        };
        Ok(done(result.map(|_| ())))
    }).await
}
