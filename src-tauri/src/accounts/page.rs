//! Luna's part of accounts: signing in, and what each may be used for. What to do with them is a
//! widget's part (widgets.rs is where it asks): Luna shows no mail of her own.
//! They answer to Luna's own bubble, on your click; agents, chats and websites can't call them.
use super::change::{Changes, Outcome};
use super::permissions::{catalogue, Can, May};
use super::{letter, mail, new_id, proof, provider::{Client, Endpoints}, vault::Vault, widgets, Claims, Provider, SignIn, Store};
use crate::accounts::connection::State as Stage;
use crate::google_connections::inbox::{Act, Mail, Readers};
use crate::SharedAgent;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};
use tauri::{AppHandle, State, WebviewWindow};

type R<T> = Result<T, String>;
/// Only where Luna can keep her agents away from what she shows.
const OFFERED: bool = cfg!(all(windows, feature = "local-build"));
/// Mail read this recently is shown again instead of asking for it again.
const FRESH: Duration = Duration::from_secs(45);

#[derive(Default)]
pub(super) struct Accounts {
    claims: Arc<Claims>,
    list: Mutex<Vec<Arc<SignIn>>>,
    /// The one waiting for you in the browser.
    pending: Mutex<Option<Arc<SignIn>>>,
    pub(super) readers: Readers,
    /// What became of the letters that went out, by their mark (see letter.rs).
    pub(super) sent: Mutex<Changes>,
    /// By connection. In memory only, and gone with the connection.
    read: Mutex<BTreeMap<String, (Instant, Vec<Mail>)>>,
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
    }

    /// One account's latest mail, for `who`.
    pub(super) fn mail(&self, this: &SignIn, who: &str) -> R<Vec<Mail>> {
        let account = this.account().ok_or("That account isn't connected any more.")?;
        if !this.may().has(Can::MailSee) { return Err("Nobody may see these emails. You can allow it in Settings → Accounts.".into()); }
        let fresh = lock(&self.read).get(&this.id).filter(|(at, _)| at.elapsed() < FRESH).map(|(_, mail)| mail.clone());
        if let Some(mail) = fresh {
            if self.readers.may(this.provider, &account.id, who) { return Ok(mail); }
        }
        let access = this.access()?;
        let mail = self.readers.read(this.provider, &account.id, who, &|url: &tauri::Url| mail::get(this.provider, url, &access))?;
        let mut read = lock(&self.read);
        // (disconnected in this very moment: nothing of it stays)
        if self.find(&this.id).is_ok() { read.insert(this.id.clone(), (Instant::now(), mail.clone())); }
        Ok(mail)
    }

    /// One thing you did in the widget `who`.
    pub(super) fn act(&self, this: &SignIn, who: &str, act: Act<'_>) -> Result<Value, mail::Unfinished> {
        let failed = |why: String| (Outcome::Failed, why);
        if !crate::write_scope::private_view_open() { return Err(failed("Open the widget first.".into())); }
        let account = this.account().ok_or_else(|| failed("That account isn't connected any more.".into()))?;
        let access = this.access().map_err(failed)?;
        let outcome = std::cell::Cell::new(Outcome::Failed);
        self.readers.act(this.provider, &account.id, who, act, &|url, body| match body {
            Some(body) => match mail::change(this.provider, url, body, &access) {
                Ok(()) => Ok(None),
                Err((how, why)) => { outcome.set(how); Err(why) }
            },
            None => mail::get(this.provider, url, &access),
        }).map_err(|why| (outcome.get(), why))
    }

    /// An email you opened, taken apart.
    pub(super) fn letter(&self, this: &SignIn, who: &str, id: &str) -> R<letter::Opened> {
        let got = self.act(this, who, Act::Open(id)).map_err(|(_, why)| why)?;
        Ok(letter::opened(this.provider, &got))
    }

    /// An email in the list a widget was last given. For what Luna tells you about it.
    pub(super) fn listed(&self, connection: &str, id: &str) -> Option<Mail> {
        lock(&self.read).get(connection)?.1.iter().find(|m| m.id == id).cloned()
    }
    /// Ask again next time.
    pub(super) fn stale(&self, connection: &str) { lock(&self.read).remove(connection); }

    /// Several accounts side by side: their mail together, newest first, and what went wrong.
    pub(super) fn mail_of(&self, some: &[Arc<SignIn>], who: &str) -> Value {
        let answers: Vec<_> = std::thread::scope(|s| {
            let asked: Vec<_> = some.iter().map(|this| s.spawn(move || self.mail(this, who))).collect();
            asked.into_iter().map(|a| a.join().unwrap_or_else(|_| Err("It couldn't be read.".into()))).collect()
        });
        let (mut mail, mut problems) = (vec![], vec![]);
        for (this, answer) in some.iter().zip(answers) {
            match answer {
                Ok(some) => mail.extend(some.into_iter().map(|m| (m.at, json!({ "account": this.id, "id": m.id, "from": m.from, "subject": m.subject, "at": m.at })))),
                Err(why) => problems.push(json!({ "account": this.id, "why": why })),
            }
        }
        mail.sort_by_key(|(at, _)| std::cmp::Reverse(*at));
        json!({ "mail": mail.into_iter().map(|(_, m)| m).collect::<Vec<_>>(), "problems": problems })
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
        lock(&all.read).remove(&this.id);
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
        lock(&all.read).remove(&this.id);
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
        if let Some(account) = this.account() { all.readers.disconnected(this.provider, &account.id); }
        widgets::disconnected(&id)?;
        let told = this.disconnect();
        lock(&all.read).remove(&id);
        let told = told?;
        lock(&all.list).retain(|s| s.id != id);
        lock(&all.read).remove(&id);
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
