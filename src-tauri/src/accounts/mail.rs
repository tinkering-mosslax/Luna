//! The one way Luna reaches your mail and calendars: the few addresses below, no redirects, a bounded answer.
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
    fetch(provider, called(provider, url), url.as_str(), access)
}

/// Several Gmail messages in one request, answered in their order. (Each one alone takes about a
/// sixth of a second, and a list needs 25.)
pub(super) fn get_all(provider: Provider, urls: &[Url], access: &Secret) -> Result<Vec<Option<Value>>, String> {
    get_all_at("https://gmail.googleapis.com", provider, urls, access, &|url| get(provider, url, access))
}

/// `alone`: asks for one of them by itself.
pub(super) fn get_all_at(at: &str, provider: Provider, urls: &[Url], access: &Secret, alone: &dyn Fn(&Url) -> Result<Option<Value>, String>) -> Result<Vec<Option<Value>>, String> {
    for url in urls {
        allowed(provider, url, false)?;
        if url.host_str() != Some("gmail.googleapis.com") || url.path().ends_with("/messages") { return Err("Only emails can be read together.".into()); }
    }
    let name = "Gmail";
    const LINE: &str = "luna-messages";
    let mut ask = String::new();
    for (n, url) in urls.iter().enumerate() {
        ask.push_str(&format!("--{LINE}\r\nContent-Type: application/http\r\nContent-ID: <m{n}>\r\n\r\nGET {}?{} HTTP/1.1\r\n\r\n", url.path(), url.query().unwrap_or("")));
    }
    ask.push_str(&format!("--{LINE}--\r\n"));
    let send = || AGENT.post(&format!("{at}/batch/gmail/v1")).set("Authorization", &format!("Bearer {}", access.0))
        .set("Content-Type", &format!("multipart/mixed; boundary={LINE}")).send_string(&ask);
    // (only reading, so a connection that broke can simply be tried again)
    let response = match send().or_else(|e| if matches!(e, ureq::Error::Transport(_)) { send() } else { Err(e) }) {
        Ok(r) | Err(ureq::Error::Status(_, r)) => r,
        Err(_) => return Err(format!("Couldn't reach {name}. Check your internet connection.")),
    };
    let (status, kind) = (response.status(), response.header("Content-Type").unwrap_or("").to_string());
    let mut bytes = vec![];
    response.into_reader().take(12 * 1024 * 1024).read_to_end(&mut bytes).map_err(|_| format!("Couldn't read {name}'s answer."))?;
    let text = String::from_utf8_lossy(&bytes);
    if status != 200 {
        refused(provider, name, status, &serde_json::from_str(&text).unwrap_or_default())?;
        return Err(format!("{name} refused ({status})."));
    }
    let mut answers = parts(&kind, &text);
    urls.iter().enumerate().map(|(n, url)| match answers.remove(&n) {
        Some((200, body)) if body.is_object() => Ok(Some(body)),
        // too many at once, or Gmail stumbled over this one: ask for it alone
        None | Some((200 | 429 | 500.., _)) => alone(url),
        Some((status, body)) => refused(provider, name, status, &body),
    }).collect()
}

/// The answers inside one answer, by the number each was asked with.
fn parts(kind: &str, text: &str) -> std::collections::BTreeMap<usize, (u16, Value)> {
    let Some(line) = kind.split(';').find_map(|p| p.trim().strip_prefix("boundary=")).map(|l| l.trim_matches('"')).filter(|l| !l.is_empty()) else { return Default::default() };
    let text = format!("\n{}", text.replace("\r\n", "\n"));
    // (nothing in a message can look like this line: in JSON its line breaks are written out)
    text.split(&format!("\n--{line}")).skip(1).filter_map(|part| {
        let (head, answer) = part.split_once("\n\n")?;
        let number = head.lines().filter_map(|l| l.split_once(':')).find(|(k, _)| k.trim().eq_ignore_ascii_case("content-id"))?
            .1.trim().strip_prefix("<response-m")?.strip_suffix('>')?.parse().ok()?;
        let (head, body) = answer.split_once("\n\n").unwrap_or((answer, ""));
        let status = head.split(' ').nth(1)?.trim().parse().ok()?;
        Some((number, (status, serde_json::from_str(body).unwrap_or_default())))
    }).collect()
}

/// Why a change isn't known to have happened: refused, or never heard back.
pub(super) type Unfinished = (Outcome, String);

/// Send something, or change something. Never tried twice by itself: it could happen twice.
pub(super) fn change(provider: Provider, url: &Url, body: &Value, access: &Secret) -> Result<(), Unfinished> {
    allowed(provider, url, true).map_err(|why| (Outcome::Failed, why))?;
    post(provider, called(provider, url), url.as_str(), body, access)
}

/// `get`, answered by a pretend provider at `at`.
#[cfg(test)]
pub(super) fn get_from(at: &str, provider: Provider, url: &Url, access: &Secret) -> Result<Option<Value>, String> {
    allowed(provider, url, false)?;
    fetch(provider, called(provider, url), &format!("{at}{}?{}", url.path(), url.query().unwrap_or("")), access)
}
#[cfg(test)]
pub(super) fn change_at(at: &str, provider: Provider, url: &Url, body: &Value, access: &Secret) -> Result<(), Unfinished> {
    allowed(provider, url, true).map_err(|why| (Outcome::Failed, why))?;
    post(provider, called(provider, url), &format!("{at}{}", url.path()), body, access)
}

/// The sign-in goes with every request, so it only ever goes to its own provider, and only to
/// these addresses.
fn allowed(provider: Provider, url: &Url, change: bool) -> Result<(), String> {
    let path: Vec<_> = url.path_segments().into_iter().flatten().collect();
    let (host, known) = match provider {
        Provider::Google if path.first() == Some(&"calendar") => (CALENDAR_HOST, match path[..] {
            ["calendar", "v3", "users", "me", "calendarList"] => !change,
            ["calendar", "v3", "calendars", id, "events"] => !id.is_empty() && !change,
            _ => false,
        }),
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

/// For reading. (One for all: each new connection takes a moment.)
static AGENT: LazyLock<ureq::Agent> = LazyLock::new(|| {
    ureq::AgentBuilder::new().try_proxy_from_env(!cfg!(test)).redirects(0).timeout(Duration::from_secs(15)).max_idle_connections_per_host(6).build()
});

const CALENDAR_HOST: &str = "www.googleapis.com";

fn called(provider: Provider, url: &Url) -> &'static str {
    match provider {
        Provider::Google if url.host_str() == Some(CALENDAR_HOST) => "Google Calendar",
        Provider::Google => "Gmail",
        Provider::Microsoft => "Outlook",
    }
}

fn fetch(provider: Provider, name: &str, url: &str, access: &Secret) -> Result<Option<Value>, String> {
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
    refused(provider, name, status, &body)
}

fn post(provider: Provider, name: &str, url: &str, body: &Value, access: &Secret) -> Result<(), Unfinished> {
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
    Err(failed(refused(provider, name, status, &answer).err().unwrap_or_else(|| "This email isn't there any more.".into())))
}

/// Ok(None): what was asked for is gone.
fn refused(provider: Provider, name: &str, status: u16, body: &Value) -> Result<Option<Value>, String> {
    let reason = body["error"]["errors"][0]["reason"].as_str().or(body["error"]["code"].as_str()).unwrap_or("");
    Err(match (status, reason) {
        (404, "MailboxNotEnabledForRESTAPI") => "This Microsoft account has no Outlook mailbox.".into(),
        (404, _) => return Ok(None),
        (401, _) => format!("{} didn't accept the sign-in. Sign in again.", provider.name()),
        (403, "insufficientPermissions" | "ErrorAccessDenied") => format!("{name} says Luna may not do that. Disconnect the account in Settings → Accounts and add it again."),
        (_, "accessNotConfigured") => format!("{name} isn't enabled for this build of Luna. This is a Luna setup issue, not a setting in your Google account."),
        (429, _) | (_, "rateLimitExceeded" | "userRateLimitExceeded" | "quotaExceeded") => format!("{name} is busy. Try again in a few minutes."),
        _ => format!("{name} refused ({status})."),
    })
}
