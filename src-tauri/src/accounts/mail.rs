//! The one way Luna reaches your mail: the few addresses below, no redirects, a bounded answer.
//! What may be asked, and for whom, is decided in google_connections.
use super::{change::Outcome, Provider, Secret};
use serde_json::Value;
use std::io::Read;
use std::sync::LazyLock;
use std::time::Duration;
use tauri::Url;

/// None: that message is gone.
pub(super) fn get(provider: Provider, url: &Url, access: &Secret) -> Result<Option<Value>, String> {
    allowed(provider, url, false)?;
    fetch(provider, url.as_str(), access)
}

/// Why a change isn't known to have happened: refused, or never heard back.
pub(super) type Unfinished = (Outcome, String);

/// Send something, or change something. Never tried twice by itself: it could happen twice.
pub(super) fn change(provider: Provider, url: &Url, body: &Value, access: &Secret) -> Result<(), Unfinished> {
    allowed(provider, url, true).map_err(|why| (Outcome::Failed, why))?;
    post(provider, url.as_str(), body, access)
}

/// `get`, answered by a pretend provider at `at`.
#[cfg(test)]
pub(super) fn get_from(at: &str, provider: Provider, url: &Url, access: &Secret) -> Result<Option<Value>, String> {
    allowed(provider, url, false)?;
    fetch(provider, &format!("{at}{}?{}", url.path(), url.query().unwrap_or("")), access)
}
#[cfg(test)]
pub(super) fn change_at(at: &str, provider: Provider, url: &Url, body: &Value, access: &Secret) -> Result<(), Unfinished> {
    allowed(provider, url, true).map_err(|why| (Outcome::Failed, why))?;
    post(provider, &format!("{at}{}", url.path()), body, access)
}

/// The sign-in goes with every request, so it only ever goes to its own provider, and only to
/// these addresses.
fn allowed(provider: Provider, url: &Url, change: bool) -> Result<(), String> {
    let path: Vec<_> = url.path_segments().into_iter().flatten().collect();
    let (host, known) = match provider {
        Provider::Google => ("gmail.googleapis.com", match path[..] {
            ["gmail", "v1", "users", "me", "messages"] => !change,
            ["gmail", "v1", "users", "me", "messages", id] => !id.is_empty() && change == (id == "send"),
            ["gmail", "v1", "users", "me", "messages", id, "trash"] => !id.is_empty() && change,
            _ => false,
        }),
        Provider::Microsoft => ("graph.microsoft.com", match path[..] {
            ["v1.0", "me", "mailFolders", "inbox", "messages"] => !change,
            ["v1.0", "me", "messages", id] => !id.is_empty() && !change,
            ["v1.0", "me", "sendMail"] => change,
            ["v1.0", "me", "messages", id, "reply" | "move"] => !id.is_empty() && change,
            _ => false,
        }),
    };
    let theirs = url.scheme() == "https" && url.host_str() == Some(host) && url.port().is_none()
        && url.username().is_empty() && url.password().is_none();
    if known && theirs { Ok(()) } else { Err("That isn't something Luna does with your account.".into()) }
}

fn called(provider: Provider) -> &'static str {
    match provider { Provider::Google => "Gmail", Provider::Microsoft => "Outlook" }
}

fn fetch(provider: Provider, url: &str, access: &Secret) -> Result<Option<Value>, String> {
    // (one for all: an inbox is up to 26 requests, and each new connection takes a moment)
    static AGENT: LazyLock<ureq::Agent> = LazyLock::new(|| {
        ureq::AgentBuilder::new().try_proxy_from_env(!cfg!(test)).redirects(0).timeout(Duration::from_secs(15)).max_idle_connections_per_host(6).build()
    });
    let name = called(provider);
    let mut request = AGENT.get(url).set("Authorization", &format!("Bearer {}", access.0));
    // (Outlook makes plain text of an email itself)
    if provider == Provider::Microsoft { request = request.set("Prefer", "outlook.body-content-type=\"text\""); }
    let response = match request.call() {
        Ok(r) | Err(ureq::Error::Status(_, r)) => r,
        Err(_) => return Err(format!("Couldn't reach {name}. Check your internet connection.")), // (its text can hold the address asked for)
    };
    let status = response.status();
    let mut bytes = vec![];
    response.into_reader().take(12 * 1024 * 1024).read_to_end(&mut bytes).map_err(|_| format!("Couldn't read {name}'s answer."))?;
    let body: Value = serde_json::from_slice(&bytes).unwrap_or_default();
    if status == 200 && body.is_object() { return Ok(Some(body)); }
    refused(provider, status, &body)
}

fn post(provider: Provider, url: &str, body: &Value, access: &Secret) -> Result<(), Unfinished> {
    let name = called(provider);
    let unsure = || (Outcome::Unknown, format!("{name} didn't confirm it, so it may have happened anyway. Look in {name} before you try again."));
    let failed = |why: String| (Outcome::Failed, why);
    // (a connection of its own: one kept from before could break halfway)
    let agent = ureq::AgentBuilder::new().try_proxy_from_env(!cfg!(test)).redirects(0).timeout(Duration::from_secs(30)).build();
    let request = agent.post(url).set("Authorization", &format!("Bearer {}", access.0)).set("Content-Type", "application/json");
    let response = match request.send_string(&body.to_string()) {
        Ok(r) | Err(ureq::Error::Status(_, r)) => r,
        Err(ureq::Error::Transport(t)) if matches!(t.kind(), ureq::ErrorKind::Dns | ureq::ErrorKind::ConnectionFailed) => {
            return Err(failed(format!("Couldn't reach {name}, so nothing happened. Check your internet connection.")));
        }
        Err(_) => return Err(unsure()),
    };
    let status = response.status();
    if (200..300).contains(&status) { return Ok(()); }
    if status == 408 || status >= 500 { return Err(unsure()); }
    let mut bytes = vec![];
    let _ = response.into_reader().take(64 * 1024).read_to_end(&mut bytes);
    let answer: Value = serde_json::from_slice(&bytes).unwrap_or_default();
    Err(failed(refused(provider, status, &answer).err().unwrap_or_else(|| "This email isn't there any more.".into())))
}

/// Ok(None): what was asked for is gone.
fn refused(provider: Provider, status: u16, body: &Value) -> Result<Option<Value>, String> {
    let name = called(provider);
    let reason = body["error"]["errors"][0]["reason"].as_str().or(body["error"]["code"].as_str()).unwrap_or("");
    Err(match (status, reason) {
        (404, "MailboxNotEnabledForRESTAPI") => "This Microsoft account has no Outlook mailbox.".into(),
        (404, _) => return Ok(None),
        (401, _) => format!("{} didn't accept the sign-in. Sign in again.", provider.name()),
        (403, "insufficientPermissions" | "ErrorAccessDenied") => format!("{name} says Luna may not do that. Disconnect the account in Settings → Accounts and add it again."),
        (_, "accessNotConfigured") => "Gmail isn't enabled for this build of Luna. This is a Luna setup issue, not a setting in your Google account.".into(),
        (429, _) | (_, "rateLimitExceeded" | "userRateLimitExceeded" | "quotaExceeded") => format!("{name} is busy. Try again in a few minutes."),
        _ => format!("{name} refused ({status})."),
    })
}
