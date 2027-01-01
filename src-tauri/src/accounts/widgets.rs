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
use super::{letter, mail, new_id};
use crate::google_connections::{agenda::{Calendar, Part}, inbox::Act};
use super::{page::{accounts, lock, own, privately, work}, vault::Sealed};
use crate::{kinds, SharedAgent};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::Mutex;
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
    /// The one it may see, once you chose it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) calendar: Option<Calendar>,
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
    // (the calendar you chose stays, for as long as it may see one)
    let calendar = now.iter().find(|g| g.is(who) && g.code == who.code && g.connection == connection)
        .and_then(|g| g.calendar.clone()).filter(|_| who.may.has(Can::CalendarSee));
    let mut next: Vec<Grant> = now.iter().filter(|g| !g.is(who) || (g.code == who.code && g.connection != connection)).cloned().collect();
    if !who.may.none() { next.push(Grant { kind: who.kind.clone(), target: who.target.clone(), code: who.code.clone(), connection: connection.into(), may: who.may, calendar }); }
    next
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

pub(super) fn calendars_of(connection: &str) -> Vec<Part> {
    kept().iter().filter(|g| g.connection == connection).map(|g| (g.reader(), g.may, g.calendar.as_ref().map(|c| c.id.clone()))).collect()
}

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
        if this.provider == super::Provider::Google { all.calendars.stop(&account.id, &g.reader()); }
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
    let kept = keep(|now| chosen(now, who, connection))?;
    if let Some(account) = this.account() {
        let reader = reader(&who.kind, &who.target, &who.code);
        accounts().readers.allow(this.provider, &account.id, &reader, who.may);
        if this.provider == super::Provider::Google {
            let calendar = kept.iter().find(|g| g.is(who) && g.connection == connection).and_then(|g| g.calendar.as_ref());
            accounts().calendars.allow(&account.id, &reader, who.may, calendar.map(|c| c.id.as_str()));
        }
    }
    Ok(())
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
        let asks = asks(&kind).services;
        let who = Asking { code: code(&kind)?, kind, target, may: May::default() };
        let list: Vec<_> = accounts().all().iter().filter(|s| asks.iter().any(|a| a == s.provider.id()))
            .filter_map(|s| Some(json!({ "id": s.id, "provider": s.provider.id(), "email": s.account()?.email, "may": now_may(&who, s),
                "calendar": now(&who, s).and_then(|g| g.calendar).map(|c| c.title) }))).collect();
        // (chosen before, for other code: said, so asking again makes sense)
        let changed = kept().iter().any(|g| g.is(&who) && g.code != who.code);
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
        stop(&Grant { kind: widget.kind.clone(), target: widget.target.clone(), code: widget.code.clone(), connection: id.clone(), may: May::default(), calendar: None });
        keep(|now| chosen(now, &widget, &id)).map(|_| ())
    }).await
}

/// The latest emails in every account it may see, and what it may do with each.
#[tauri::command]
pub(crate) async fn widget_mail(window: WebviewWindow, app: AppHandle, agent: State<'_, SharedAgent>, widget: Asking) -> R<Value> {
    own(window.label())?;
    let agent = agent.inner().clone();
    work(move || {
        wanting(&app, &widget.kind, &widget.target)?;
        same_code(&widget)?;
        let all = accounts();
        let mine: Vec<_> = all.all().into_iter().map(|s| (now_may(&widget, &s), s)).filter(|(may, _)| may.each().any(|p| p.can != Can::CalendarSee)).collect();
        if mine.is_empty() { return Err("Choose an account for this widget first.".into()); }
        noted("mail", &agent, || {
            let seen: Vec<_> = mine.iter().filter(|(may, _)| may.has(Can::MailSee)).map(|(_, s)| s.clone()).collect();
            let mut answer = all.mail_of(&seen, &reader(&widget.kind, &widget.target, &widget.code));
            answer["accounts"] = mine.iter().filter_map(|(may, s)| Some(json!({ "id": s.id, "email": s.account()?.email, "service": s.provider.id(), "can": may }))).collect();
            Ok(answer)
        })
    }).await
}

/// Your calendars in one account, for Luna's own list to choose one from. The widget never gets it.
#[tauri::command]
pub(crate) async fn widget_calendars(window: WebviewWindow, app: AppHandle, agent: State<'_, SharedAgent>, widget: Asking, id: String) -> R<Vec<Calendar>> {
    own(window.label())?;
    let agent = agent.inner().clone();
    work(move || {
        wanting(&app, &widget.kind, &widget.target)?;
        same_code(&widget)?;
        let this = accounts().find(&id)?;
        if !now_may(&widget, &this).has(Can::CalendarSee) { return Err("This widget may not see your events with this account.".into()); }
        privately(&agent, || accounts().calendars(&this, &reader(&widget.kind, &widget.target, &widget.code)))
    }).await
}

/// The one a widget may see from now on, of those Luna just listed.
#[tauri::command]
pub(crate) async fn widget_calendar_use(window: WebviewWindow, app: AppHandle, widget: Asking, id: String, calendar: String) -> R<()> {
    own(window.label())?;
    work(move || {
        wanting(&app, &widget.kind, &widget.target)?;
        same_code(&widget)?;
        let all = accounts();
        let this = all.find(&id)?;
        if !now_may(&widget, &this).has(Can::CalendarSee) { return Err("This widget may not see your events with this account.".into()); }
        let calendar = all.choice(&id, &calendar).ok_or("Choose a calendar from the list again.")?;
        let mut may = None;
        keep(|now| now.iter().cloned().map(|mut g| {
            if g.is(&widget) && g.code == widget.code && g.connection == id {
                may = Some(g.may);
                g.calendar = Some(calendar.clone());
            }
            g
        }).collect())?;
        // (its access was taken away in this very moment)
        let may = may.ok_or("This widget may not see your events with this account.")?.both(this.may());
        let account = this.account().ok_or("That account isn't connected any more.")?;
        all.calendars.allow(&account.id, &reader(&widget.kind, &widget.target, &widget.code), may, Some(&calendar.id));
        Ok(())
    }).await
}

/// What's coming up in the calendar you chose in each account it may see.
#[tauri::command]
pub(crate) async fn widget_calendar(window: WebviewWindow, app: AppHandle, agent: State<'_, SharedAgent>, widget: Asking) -> R<Value> {
    own(window.label())?;
    let agent = agent.inner().clone();
    work(move || {
        wanting(&app, &widget.kind, &widget.target)?;
        same_code(&widget)?;
        let all = accounts();
        let mine: Vec<_> = all.all().into_iter().filter(|s| now_may(&widget, s).has(Can::CalendarSee))
            .filter_map(|s| { let calendar = now(&widget, &s)?.calendar?; Some((s, calendar)) }).collect();
        if mine.is_empty() { return Err("Choose a calendar for this widget first.".into()); }
        noted("calendar", &agent, || {
            let some: Vec<_> = mine.iter().map(|(s, c)| (s.clone(), c.id.clone())).collect();
            let mut answer = all.agenda_of(&some, &reader(&widget.kind, &widget.target, &widget.code));
            answer["accounts"] = mine.iter().filter_map(|(s, c)| Some(json!({ "id": s.id, "email": s.account()?.email, "service": s.provider.id(), "calendar": c.title }))).collect();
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
        Ok(json!({ "text": got.text, "files": got.files, "to": got.back.to.join(", "), "subject": got.back.subject }))
    }).await
}

/// What a widget wants done. Nothing happens before you say yes to it.
#[derive(Deserialize)]
#[serde(tag = "do", rename_all = "lowercase")]
pub(crate) enum Ask {
    /// `answers`: the email it answers. Then it goes where that email says, whatever `to` holds.
    Send { account: String, #[serde(default)] to: String, #[serde(default)] subject: String, text: String, #[serde(default)] answers: Option<String> },
    Delete { account: String, id: String },
}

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
}
/// One question at a time: a newer one takes its place.
static ASKED: Mutex<Option<Asked>> = Mutex::new(None);

pub(super) fn cancel_mail_question() {
    *lock(&ASKED) = None;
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
        let (account, needs) = match &ask { Ask::Send { account, .. } => (account.clone(), Can::MailSend), Ask::Delete { account, .. } => (account.clone(), Can::MailDelete) };
        let this = all.find(&account)?;
        if !now_may(&widget, &this).has(needs) { return Err("This widget isn't allowed to do that with this account. You can allow it in Widget Settings.".into()); }
        if !crate::write_scope::private_view_open() { return Err("Open the widget first.".into()); }
        let identity = this.account().ok_or("That account isn’t connected.")?;
        let (what, mut shown) = match ask {
            Ask::Send { to, subject, text, answers, .. } => {
                let back = match &answers {
                    Some(id) if all.listed(&account, id).is_some() => Some(all.letter(&this, &who, id)?.back),
                    Some(_) => return Err("Open that email from your inbox first.".into()),
                    None => None,
                };
                let letter = letter::ready(this.provider, &letter::Letter { to: &to, subject: &subject, text: &text, answers: answers.as_deref().zip(back.as_ref()) })?;
                let mark = letter.mark(&format!("{}:{}", this.provider.id(), identity.id));
                let saved = record(&mark)?.read()?;
                let before = match lock(&all.sent).restore(&mark, saved.as_deref())? {
                    Change::Applied => return Err("This email was already sent.".into()),
                    Change::Unknown => Some("unknown"),
                    Change::Sending(_) => return Err("This email is being sent.".into()),
                    Change::Idle | Change::Failed => None,
                };
                let shown = json!({ "do": "send", "to": letter.to.join(", "), "subject": letter.subject, "text": text, "before": before });
                (What::Send { letter, mark, uncertain: before.is_some() }, shown)
            }
            Ask::Delete { id, .. } => {
                let one = all.listed(&account, &id).ok_or("That email isn't in the list any more. Look again first.")?;
                (What::Delete(id), json!({ "do": "delete", "sender": one.from, "subject": one.subject }))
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
        let required = match &asked.what { What::Send { .. } => Can::MailSend, What::Delete(_) => Can::MailDelete };
        if !now_may(&asked.who, &this).has(required) { return Err("This widget no longer has access to do that.".into()); }
        let result: Result<Value, mail::Unfinished> = match &asked.what {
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
        let (state, why) = match result {
            Ok(_) => ("applied", String::new()),
            Err((Outcome::Unknown, why)) => ("unknown", why),
            Err((_, why)) => ("failed", why),
        };
        Ok(json!({ "state": state, "why": why }))
    }).await
}
