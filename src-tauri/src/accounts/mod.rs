//! Your accounts at Google and Microsoft: signing in with your ordinary browser, staying signed
//! in, and doing only what you allow for each: nothing at first.
//!
//! A connection is one account. Several can be connected, also at one provider; each has a
//! saved sign-in and a disconnect of its own. The commands in page.rs answer to Luna's own pages
//! only. A widget has one, for mail in the accounts you chose for it (widgets.rs). Chats and
//! agents have none, and no token leaves as text except to its own provider.
mod callback;
mod change;
mod files;
pub(crate) mod connection;
mod letter;
mod mail;
pub(crate) mod page;
pub(crate) mod permissions;
mod proof;
mod provider;
#[cfg(all(windows, not(test)))]
mod tab;
#[cfg(test)]
mod tests;
mod vault;
pub(crate) mod widgets;

use connection::{Attempt, Connection, Consent, EffectResult, State, Widening};
use permissions::May;
pub(crate) use letter::words_of;
pub(crate) use provider::Provider;
use provider::{Asks, Client, Endpoints, Refused, Tokens};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

const SIGN_IN_AGAIN: &str = "This sign-in has ended. Sign in again.";
/// How long the browser page may stay unanswered.
const PATIENCE: Duration = Duration::from_secs(5 * 60);
/// How long to wait for a renewal that's under way.
const RENEWING: Duration = Duration::from_secs(20);

/// Something that must never be shown, logged or saved as it is.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Secret(String);
impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("(secret)")
    }
}

/// Whose data a connection reads. `id` is the provider's own and never changes; an address can.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Account {
    id: String,
    email: String,
}

/// Which connection has which account, so none is connected twice. Google ends
/// all of an account's sign-ins to one project together: ending a second would end the first.
#[derive(Default)]
struct Claims(Mutex<BTreeMap<(Provider, String), String>>);
impl Claims {
    fn lock(&self) -> MutexGuard<'_, BTreeMap<(Provider, String), String>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
    fn claim(&self, provider: Provider, account: &Account, connection: &str) -> bool {
        self.lock().entry((provider, account.id.clone())).or_insert_with(|| connection.into()) == connection
    }
    /// Does another connection have this account (or, not knowing which it is, any)?
    fn elsewhere(&self, provider: Provider, account: Option<&Account>, connection: &str) -> bool {
        self.lock().iter().any(|((s, id), by)| *s == provider && by != connection && account.is_none_or(|a| a.id == *id))
    }
    fn release(&self, connection: &str) {
        self.lock().retain(|_, by| by != connection);
    }
}

/// What is kept so you stay signed in.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Saved {
    client: Client,
    account: Account,
    /// None: it was ended there. The account stays listed until you reconnect or disconnect it.
    refresh: Option<Secret>,
    scopes: Vec<String>,
    /// What you allow. The rights above can be wider: turning something off counts here at once.
    may: May,
    /// Google accepts it only with a proof from this computer's security chip.
    bound: bool,
}

trait Store: Send + Sync {
    fn load(&self) -> Result<Option<Saved>, String>;
    fn save(&self, saved: &Saved) -> Result<(), String>;
    fn clear(&self) -> Result<(), String>;
}

struct Inner {
    connection: Connection,
    access: Option<(Secret, Instant)>,
    account: Option<Account>,
    may: May,
    /// What the provider gave (see `Saved::scopes`).
    given: Vec<String>,
}

impl Inner {
    /// You didn't sign in: back to nothing, or to an account that still needs it.
    fn give_up(&mut self, attempt: Attempt) {
        if self.account.is_none() {
            self.connection.consent(attempt, Consent::Denied);
        } else if self.connection.consent(attempt, Consent::Verified) {
            self.connection.exchange_finished(attempt, EffectResult::Unusable);
        }
    }
}

/// One connection. `client`: what it signs in as; staying signed in goes by the one it was made with.
pub(crate) struct SignIn {
    id: String,
    provider: Provider,
    claims: Arc<Claims>,
    client: Client,
    endpoints: Endpoints,
    store: Box<dyn Store>,
    signer: Option<Box<dyn proof::Signer>>,
    inner: Mutex<Inner>,
}

impl SignIn {
    /// Picks up where Luna left off: signed in, if a credential for exactly what this version
    /// asks for was kept. One for anything else needs you to connect again.
    fn new(id: String, claims: Arc<Claims>, provider: Provider, client: Client, endpoints: Endpoints, store: Box<dyn Store>, signer: Option<Box<dyn proof::Signer>>) -> Self {
        let mut connection = Connection::default();
        let (mut account, mut may, mut given) = (None, May::default(), vec![]);
        let kept = store.load();
        if kept.is_err() {
            // It can't be read, only removed.
            if let Some(attempt) = connection.start() {
                connection.consent(attempt, Consent::Verified);
                connection.exchange_finished(attempt, EffectResult::Unusable);
            }
        }
        if let Ok(Some(saved)) = kept {
            let usable = claims.claim(provider, &saved.account, &id) && saved.refresh.is_some()
                && provider.covers(&saved.scopes, saved.may) && (!saved.bound || signer.is_some());
            (account, may, given) = (Some(saved.account), saved.may, saved.scopes);
            if let Some(attempt) = connection.start() {
                connection.consent(attempt, Consent::Verified);
                connection.exchange_finished(attempt, if usable { EffectResult::Ok } else { EffectResult::Unusable });
            }
        }
        Self { id, provider, claims, client, endpoints, store, signer, inner: Mutex::new(Inner { connection, access: None, account, may, given }) }
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Whose it is, to show beside it and to choose from for a widget.
    fn account(&self) -> Option<Account> {
        self.lock().account.clone()
    }

    fn state(&self) -> State {
        self.lock().connection.state()
    }

    /// What you let Luna do with it.
    fn may(&self) -> May {
        self.lock().may
    }

    /// What you could allow without the browser: the provider gave it already.
    fn holds(&self) -> May {
        self.provider.holds(&self.lock().given).unwrap_or_default()
    }

    /// Before its first sign-in in a test: what to ask for with it.
    #[cfg(test)]
    fn wants(&self, may: May) {
        self.lock().may = may;
    }

    /// Sign in, or again to the same account: a widget that uses this connection never finds
    /// itself reading another one. `open` shows a web address in your browser. Waits for you, so never call it
    /// on the main thread. `disconnect` ends the wait.
    fn connect(&self, open: impl FnOnce(&str) -> Result<(), String>) -> Result<(), String> {
        let (attempt, may) = {
            let mut g = self.lock();
            (g.connection.start().ok_or("Already connected or connecting.")?, g.may)
        };
        let waiting = || self.state() == State::AwaitingConsent(attempt);
        let (code, verifier, redirect) = match self.ask(may, false, &waiting, open) {
            Ok(answer) => answer,
            Err(e) => {
                self.lock().give_up(attempt);
                return Err(e);
            }
        };
        if !self.lock().connection.consent(attempt, Consent::Verified) {
            return Err("Sign-in was cancelled.".into());
        }
        let result = self.endpoints.exchange(&self.client, self.signer.as_deref(), &code, &verifier, &redirect);
        let unusable = |why: String| {
            self.lock().connection.exchange_finished(attempt, EffectResult::Unusable);
            Err(why)
        };
        let Tokens { access, lasts, refresh, scopes, account } = match result {
            Ok(tokens) => tokens,
            Err(e) => return unusable(e.to_string()),
        };
        // Give back what isn't kept, unless that would end another connection (see Claims).
        let give_back = |token: &Secret, account: Option<&Account>| {
            if !self.claims.elsewhere(self.provider, account, &self.id) {
                let _ = self.endpoints.revoke(token);
            }
        };
        let Some(account) = account else {
            give_back(&access, None);
            return unusable(format!("{} didn't say which account this is. Try again.", self.provider.name()));
        };
        if let Some(before) = self.account().filter(|a| a.id != account.id) {
            give_back(&access, Some(&account));
            return unusable(format!("This is the sign-in for {}. To use {}, add it as a new account.", before.email, account.email));
        }
        if !self.claims.claim(self.provider, &account, &self.id) {
            return unusable(format!("{} is already connected here.", account.email));
        }
        let unusable = |why: String| {
            let r = unusable(why);
            self.forget_claim();
            r
        };
        let Some(refresh) = refresh else {
            give_back(&access, Some(&account));
            return unusable(format!("{} didn't let Luna stay signed in. Try again.", self.provider.name()));
        };
        if !self.provider.accepts(&scopes, may) {
            give_back(&refresh, Some(&account));
            return unusable(format!("{} didn't give exactly the access Luna asked for. Try again and leave every box ticked.", self.provider.name()));
        }
        let saved = Saved { client: self.client.clone(), account: account.clone(), refresh: Some(refresh.clone()), scopes, may, bound: self.signer.is_some() };
        let failed = {
            // Saving and disconnecting take turns: a late answer can't bring a connection back.
            let mut g = self.lock();
            if g.connection.state() != State::Exchanging(attempt) {
                Some("Sign-in was cancelled.".to_string())
            } else if let Err(e) = self.store.save(&saved) {
                let _ = self.store.clear();
                g.connection.exchange_finished(attempt, EffectResult::Unusable);
                Some(e)
            } else {
                g.connection.exchange_finished(attempt, EffectResult::Ok);
                g.access = Some((access, Instant::now() + lasts));
                g.account = Some(account.clone());
                g.given = saved.scopes;
                None
            }
        };
        match failed {
            None => Ok(()),
            Some(why) => {
                give_back(&refresh, Some(&account));
                self.forget_claim();
                Err(why)
            }
        }
    }

    /// Let Luna do this with the account from now on, and nothing else. Turning something off
    /// counts at once. More needs your yes in the browser, unless the provider gave it already.
    /// Whatever goes wrong there, the sign-in in use stays as it was.
    fn permit(&self, may: May, open: impl FnOnce(&str) -> Result<(), String>) -> Result<(), String> {
        let attempt = {
            let mut g = self.lock();
            if g.connection.current_session().is_none() { return Err(SIGN_IN_AGAIN.into()); }
            g.connection.stop_widening();
            if self.provider.covers(&g.given, may) {
                // (off counts even if it can't be written down)
                g.may = g.may.both(may);
                let saved = self.store.load()?.ok_or(SIGN_IN_AGAIN)?;
                self.store.save(&Saved { may, ..saved })?;
                g.may = may;
                return Ok(());
            }
            g.connection.widen().ok_or(SIGN_IN_AGAIN)?
        };
        let result = self.ask_for_more(attempt, may, open);
        if result.is_err() {
            let mut g = self.lock();
            g.connection.widen_consent(attempt, Consent::Denied);
            g.connection.widen_finished(attempt, EffectResult::Unusable);
        }
        result
    }

    fn ask_for_more(&self, attempt: Attempt, may: May, open: impl FnOnce(&str) -> Result<(), String>) -> Result<(), String> {
        let name = self.provider.name();
        let waiting = || self.lock().connection.widening() == Widening::AwaitingConsent(attempt);
        let (code, verifier, redirect) = self.ask(may, true, &waiting, open)?;
        if !self.lock().connection.widen_consent(attempt, Consent::Verified) { return Err("Sign-in was cancelled.".into()); }
        let tokens = self.endpoints.exchange(&self.client, self.signer.as_deref(), &code, &verifier, &redirect).map_err(|e| e.to_string())?;
        // What isn't kept isn't given back either: at Google, that would end the sign-in in use.
        let account = tokens.account.ok_or_else(|| format!("{name} didn't say which account this is. Try again."))?;
        if let Some(mine) = self.account().filter(|mine| mine.id != account.id) {
            if !self.claims.elsewhere(self.provider, Some(&account), &self.id) { let _ = self.endpoints.revoke(&tokens.access); }
            return Err(format!("That was {}. To allow this for {}, choose that account.", account.email, mine.email));
        }
        let refresh = tokens.refresh.ok_or_else(|| format!("{name} didn't let Luna stay signed in. Nothing changed. Try again."))?;
        if !self.provider.accepts(&tokens.scopes, may) {
            return Err(format!("{name} didn't give exactly that permission, so nothing changed. Try again and leave every box ticked."));
        }
        let saved = Saved { client: self.client.clone(), account, refresh: Some(refresh.clone()), scopes: tokens.scopes, may, bound: self.signer.is_some() };
        let mut g = self.lock();
        if g.connection.widening() != Widening::Exchanging(attempt) {
            // (disconnected meanwhile: this must not stay behind)
            let gone = g.account.is_none();
            drop(g);
            if gone { let _ = self.endpoints.revoke(&refresh); }
            return Err("Sign-in was cancelled.".into());
        }
        self.store.save(&saved)?;
        g.connection.widen_finished(attempt, EffectResult::Ok);
        g.may = may;
        g.given = saved.scopes;
        g.access = Some((tokens.access, Instant::now() + tokens.lasts));
        Ok(())
    }

    /// Stop waiting for the browser.
    fn cancel(&self) {
        let mut g = self.lock();
        g.connection.stop_widening();
        if let State::AwaitingConsent(attempt) = g.connection.state() {
            g.give_up(attempt);
        }
    }

    /// After a sign-in that failed: a connection that never had an account holds none.
    fn forget_claim(&self) {
        if self.account().is_none() {
            self.claims.release(&self.id);
        }
    }

    /// The browser part: the code Google sent back, the secret that goes with it, and where to.
    fn ask(&self, may: May, more: bool, waiting: &dyn Fn() -> bool, open: impl FnOnce(&str) -> Result<(), String>) -> Result<(Secret, Secret, String), String> {
        let listener = callback::Listener::new(self.provider.this_computer())?;
        let (state, verifier) = (random()?, Secret(random()?));
        let again = self.account();
        let asks = Asks { may, again: again.as_ref(), more };
        open(&self.endpoints.consent_page(&self.client, &listener.address, &state, &verifier, asks))?;
        let code = listener.wait(&state, PATIENCE, waiting)?;
        Ok((code, verifier, listener.address))
    }

    /// What a read needs, renewed when it's about to run out. For Luna's own reads only.
    fn access(&self) -> Result<Secret, String> {
        // (being renewed already, as when you point at Luna: that one will do)
        let until = Instant::now() + RENEWING;
        let (attempt, saved) = {
            let mut g = self.lock();
            while matches!(g.connection.state(), State::Refreshing { .. }) && Instant::now() < until {
                drop(g);
                std::thread::sleep(Duration::from_millis(20));
                g = self.lock();
            }
            if g.connection.ready_session().is_none() {
                return Err(match g.connection.state() {
                    State::Refreshing { .. } => "This account is still being contacted. Try again in a moment.",
                    State::ReconnectRequired => SIGN_IN_AGAIN,
                    _ => "This account isn't connected.",
                }.into());
            }
            if let Some((access, until)) = &g.access {
                if *until > Instant::now() + Duration::from_secs(60) {
                    return Ok(access.clone());
                }
            }
            let saved = self.store.load();
            let attempt = g.connection.refresh().ok_or("This account isn't connected.")?;
            match saved {
                Ok(Some(saved)) if saved.refresh.is_some() => (attempt, saved),
                // (another program has the file open, say: nothing has ended)
                Err(e) => {
                    g.connection.refresh_finished(attempt, EffectResult::Ok);
                    return Err(e);
                }
                _ => {
                    g.connection.refresh_finished(attempt, EffectResult::Unusable);
                    return Err("The saved sign-in can't be read. Sign in again.".into());
                }
            }
        };
        let signer = if saved.bound { self.signer.as_deref() } else { None };
        let Some(refresh) = &saved.refresh else { return Err(SIGN_IN_AGAIN.into()) };
        let result = self.endpoints.refresh(&saved.client, signer, refresh);
        let mut g = self.lock();
        if !matches!(g.connection.state(), State::Refreshing { attempt: now, .. } if now == attempt) {
            // Disconnected, or you allowed more meanwhile: then that sign-in counts, not this one.
            return g.access.as_ref().map(|(access, _)| access.clone()).ok_or_else(|| "This account was disconnected.".into());
        }
        g.access = None;
        let saved = Saved { may: g.may, ..saved }; // (you may have turned something off)
        match result {
            Ok(tokens) if self.provider.covers(&tokens.scopes, saved.may) => {
                if !g.connection.refresh_finished(attempt, EffectResult::Ok) {
                    return Err("This account was disconnected.".into());
                }
                // Microsoft gives a new long-lived one each time, and the old one runs out.
                if tokens.refresh.is_some() {
                    if let Err(e) = self.store.save(&Saved { refresh: tokens.refresh.clone(), ..saved }) {
                        crate::util::log(&format!("A renewed sign-in couldn't be kept: {e}"));
                    }
                }
                g.access = Some((tokens.access.clone(), Instant::now() + tokens.lasts));
                Ok(tokens.access)
            }
            // ended at the provider's side, or no longer what was agreed
            Ok(_) | Err(Refused::SignInEnded) => {
                if g.connection.refresh_finished(attempt, EffectResult::Unusable) {
                    let _ = self.store.save(&Saved { refresh: None, ..saved }).or_else(|_| self.store.clear());
                }
                Err(SIGN_IN_AGAIN.into())
            }
            // no internet, say: still signed in
            Err(e) => {
                g.connection.refresh_finished(attempt, EffectResult::Ok);
                Err(e.to_string())
            }
        }
    }

    /// Keep the sign-in alive. Without internet it stays as it is, for the next time.
    fn renew(&self) {
        if matches!(self.state(), State::Connected(_)) { let _ = self.access(); }
    }

    /// Forget this connection here first, then tell the provider. Ok(false): it couldn't be told,
    /// so it still lists Luna on your account's page.
    fn disconnect(&self) -> Result<bool, String> {
        let saved = {
            let mut g = self.lock();
            let attempt = match (g.connection.disconnect(), g.connection.state()) {
                (Some(attempt), _) | (None, State::Disconnecting(attempt)) => attempt,
                _ => return Ok(true),
            };
            g.access = None;
            let saved = self.store.load();
            self.store.clear()?; // (failing leaves it disconnecting: no reads, and it can be tried again)
            g.connection.local_credentials_cleared(attempt);
            g.account = None;
            (g.may, g.given) = (May::default(), vec![]);
            saved
        };
        let told = match saved {
            Ok(Some(Saved { refresh: Some(refresh), .. })) => self.endpoints.revoke(&refresh).unwrap_or(false),
            Ok(_) => true,
            Err(_) => false,
        };
        // (only now: connecting the account anew before this would be ended by it)
        self.claims.release(&self.id);
        Ok(told)
    }
}

/// A new connection's name, for its file and for the widgets that use it. Says nothing of whose it is.
pub(crate) fn new_id() -> Result<String, String> {
    Ok(sha256(random()?.as_bytes())[..16].iter().map(|b| format!("{b:02x}")).collect())
}

/// 256 bits nobody can guess, as text that fits in a web address.
fn random() -> Result<String, String> {
    let mut bytes = [0u8; 32];
    #[cfg(windows)]
    {
        use windows_sys::Win32::Security::Cryptography::{BCryptGenRandom, BCRYPT_USE_SYSTEM_PREFERRED_RNG};
        let r = unsafe { BCryptGenRandom(std::ptr::null_mut(), bytes.as_mut_ptr(), 32, BCRYPT_USE_SYSTEM_PREFERRED_RNG) };
        if r != 0 {
            return Err(format!("Windows gave no random numbers ({r})."));
        }
    }
    #[cfg(not(windows))]
    std::io::Read::read_exact(&mut std::fs::File::open("/dev/urandom").map_err(|e| e.to_string())?, &mut bytes).map_err(|e| e.to_string())?;
    Ok(url_text(&bytes))
}

fn url_text(bytes: &[u8]) -> String {
    base64::Engine::encode(&base64::engine::general_purpose::URL_SAFE_NO_PAD, bytes)
}

fn sha256(bytes: &[u8]) -> [u8; 32] {
    use sha2::{Digest, Sha256};
    let mut out = [0u8; 32];
    out.copy_from_slice(&Sha256::digest(bytes));
    out
}
