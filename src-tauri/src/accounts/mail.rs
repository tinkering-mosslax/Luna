//! The one way Luna reaches your mail, calendar and task lists: the few addresses below, no redirects, a bounded answer.
//! What may be asked, and for whom, is decided in google_connections.
use super::{change::Outcome, Provider, Secret};
use crate::google_connections::Method;
use serde_json::Value;
use std::io::Read;
use std::sync::LazyLock;
use std::time::Duration;
use tauri::Url;

/// None: that message is gone.
pub(super) fn get(provider: Provider, url: &Url, access: &Secret) -> Result<Option<Value>, String> {
    allowed(provider, url, Method::Get)?;
    fetch(provider, called(provider, url), url.as_str(), access)
}

/// Several Gmail messages in one request, answered in their order. (Each one alone takes about a
/// sixth of a second, and a list needs 25.)
pub(super) fn get_all(provider: Provider, urls: &[Url], access: &Secret, allowed_now: impl Fn() -> Result<(), String>) -> Result<Vec<Option<Value>>, String> {
    get_all_checked("https://gmail.googleapis.com", provider, urls, access, &allowed_now, &|url| get(provider, url, access))
}

#[cfg(test)]
pub(super) fn get_all_at(at: &str, provider: Provider, urls: &[Url], access: &Secret, alone: &dyn Fn(&Url) -> Result<Option<Value>, String>) -> Result<Vec<Option<Value>>, String> {
    get_all_checked(at, provider, urls, access, &|| Ok(()), alone)
}

/// `alone`: asks for one of them by itself.
fn get_all_checked(at: &str, provider: Provider, urls: &[Url], access: &Secret, allowed_now: &dyn Fn() -> Result<(), String>, alone: &dyn Fn(&Url) -> Result<Option<Value>, String>) -> Result<Vec<Option<Value>>, String> {
    for url in urls {
        allowed(provider, url, Method::Get)?;
        if url.host_str() != Some("gmail.googleapis.com") || url.path().ends_with("/messages") { return Err("Only emails can be read together.".into()); }
    }
    let name = "Gmail";
    const LINE: &str = "luna-messages";
    let mut ask = String::new();
    for (n, url) in urls.iter().enumerate() {
        ask.push_str(&format!("--{LINE}\r\nContent-Type: application/http\r\nContent-ID: <m{n}>\r\n\r\nGET {}?{} HTTP/1.1\r\n\r\n", url.path(), url.query().unwrap_or("")));
    }
    ask.push_str(&format!("--{LINE}--\r\n"));
    let send = || {
        allowed_now()?;
        Ok::<_, String>(AGENT.post(&format!("{at}/batch/gmail/v1")).set("Authorization", &format!("Bearer {}", access.0))
            .set("Content-Type", &format!("multipart/mixed; boundary={LINE}")).send_string(&ask))
    };
    // (only reading, so a connection that broke can simply be tried again)
    let answer = match send()? {
        Err(ureq::Error::Transport(_)) => send()?,
        other => other,
    };
    let response = match answer {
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
        None | Some((200 | 429 | 500.., _)) => { allowed_now()?; alone(url) },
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
    // (a big one goes to Gmail as it is, not as text within text)
    if let Some(raw) = body["raw"].as_str().filter(|raw| provider == Provider::Google && raw.len() > LARGE) {
        allowed(provider, url, Method::Post).map_err(|why| (Outcome::Failed, why))?;
        let (kind, body) = upload(raw, &body["threadId"]).ok_or_else(|| (Outcome::Failed, "This email couldn't be put together.".to_string()))?;
        return write(provider, Method::Post, "Gmail", "https://gmail.googleapis.com/upload/gmail/v1/users/me/messages/send?uploadType=multipart", Some((kind.as_str(), body)), access);
    }
    send(provider, Method::Post, url, Some(body), access)
}
const LARGE: usize = 4_000_000;

/// A whole email, and the conversation it belongs to, as Gmail takes them for an upload.
pub(super) fn upload(raw: &str, thread: &Value) -> Option<(String, Vec<u8>)> {
    const LINE: &str = "luna-upload";
    let mail = base64::Engine::decode(&base64::engine::general_purpose::URL_SAFE_NO_PAD, raw).ok()?;
    let about = if thread.is_string() { serde_json::json!({ "threadId": thread }) } else { serde_json::json!({}) };
    let mut body = format!("--{LINE}\r\nContent-Type: application/json; charset=UTF-8\r\n\r\n{about}\r\n--{LINE}\r\nContent-Type: message/rfc822\r\n\r\n").into_bytes();
    body.extend_from_slice(&mail);
    body.extend_from_slice(format!("\r\n--{LINE}--\r\n").as_bytes());
    Some((format!("multipart/related; boundary={LINE}"), body))
}
fn text_of(body: Option<&Value>) -> Option<(&'static str, Vec<u8>)> { body.map(|b| ("application/json", b.to_string().into_bytes())) }
/// The same, where the provider wants another kind of request, or one with nothing in it.
pub(super) fn send(provider: Provider, method: Method, url: &Url, body: Option<&Value>, access: &Secret) -> Result<(), Unfinished> {
    allowed(provider, url, method).map_err(|why| (Outcome::Failed, why))?;
    write(provider, method, called(provider, url), url.as_str(), text_of(body), access)
}

/// `get`, answered by a pretend provider at `at`.
#[cfg(test)]
pub(super) fn get_from(at: &str, provider: Provider, url: &Url, access: &Secret) -> Result<Option<Value>, String> {
    allowed(provider, url, Method::Get)?;
    fetch(provider, called(provider, url), &format!("{at}{}?{}", url.path(), url.query().unwrap_or("")), access)
}
#[cfg(test)]
pub(super) fn change_at(at: &str, provider: Provider, url: &Url, body: &Value, access: &Secret) -> Result<(), Unfinished> {
    send_at(at, provider, Method::Post, url, Some(body), access)
}
#[cfg(test)]
pub(super) fn send_at(at: &str, provider: Provider, method: Method, url: &Url, body: Option<&Value>, access: &Secret) -> Result<(), Unfinished> {
    allowed(provider, url, method).map_err(|why| (Outcome::Failed, why))?;
    write(provider, method, called(provider, url), &format!("{at}{}?{}", url.path(), url.query().unwrap_or("")), text_of(body), access)
}

/// The sign-in goes with every request, so it only ever goes to its own provider, and only to
/// these addresses.
fn allowed(provider: Provider, url: &Url, method: Method) -> Result<(), String> {
    use Method::{Delete, Get, Patch, Post};
    let path: Vec<_> = url.path_segments().into_iter().flatten().collect();
    let change = method != Get;
    let plain = matches!(method, Get | Post);
    let named = |id: &str| !id.is_empty() && !id.eq_ignore_ascii_case("@default") && !id.eq_ignore_ascii_case("%40default");
    let (host, known) = match provider {
        Provider::Google if path.first() == Some(&"tasks") => ("tasks.googleapis.com", match path[..] {
            ["tasks", "v1", "users", "@me" | "%40me", "lists"] => plain,
            ["tasks", "v1", "users", "@me" | "%40me", "lists", id] => named(id) && matches!(method, Patch | Delete),
            ["tasks", "v1", "lists", id, "tasks"] => named(id) && plain,
            ["tasks", "v1", "lists", id, "tasks", task] => named(id) && !task.is_empty() && matches!(method, Patch | Delete),
            ["tasks", "v1", "lists", id, "tasks", task, "move"] => named(id) && !task.is_empty() && method == Post,
            _ => false,
        }),
        Provider::Google if path.first() == Some(&"calendar") => (CALENDAR_HOST, match path[..] {
            ["calendar", "v3", "users", "me", "calendarList"] => !change,
            ["calendar", "v3", "calendars", id, "events"] => !id.is_empty() && plain,
            ["calendar", "v3", "calendars", id, "events", event] => !id.is_empty() && !event.is_empty() && matches!(method, Patch | Delete),
            ["calendar", "v3", "calendars", id, "events", event, "move"] => !id.is_empty() && !event.is_empty() && method == Post,
            _ => false,
        }),
        Provider::Google => ("gmail.googleapis.com", match path[..] {
            ["gmail", "v1", "users", "me", "messages"] => !change,
            ["gmail", "v1", "users", "me", "messages", id] => !id.is_empty() && plain && change == (id == "send"),
            ["gmail", "v1", "users", "me", "messages", id, "trash" | "modify"] => !id.is_empty() && method == Post,
            ["gmail", "v1", "users", "me", "messages", id, "attachments", file] => !id.is_empty() && !file.is_empty() && !change,
            ["gmail", "v1", "users", "me", "labels"] => !change,
            _ => false,
        }),
        Provider::Microsoft => ("graph.microsoft.com", match path[..] {
            ["v1.0", "me", "mailFolders" | "messages"] => !change,
            ["v1.0", "me", "mailFolders", id, "messages"] => !id.is_empty() && !change,
            ["v1.0", "me", "messages", id] => !id.is_empty() && matches!(method, Get | Patch),
            ["v1.0", "me", "messages", id, "attachments"] => !id.is_empty() && !change,
            ["v1.0", "me", "messages", id, "attachments", file] => !id.is_empty() && !file.is_empty() && !change,
            ["v1.0", "me", "sendMail"] => method == Post,
            ["v1.0", "me", "messages", id, "reply" | "replyAll" | "forward" | "move"] => !id.is_empty() && method == Post,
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
        Provider::Google if url.host_str() == Some("tasks.googleapis.com") => "Google Tasks",
        Provider::Google => "Gmail",
        Provider::Microsoft => "Outlook",
    }
}

fn fetch(provider: Provider, name: &str, url: &str, access: &Secret) -> Result<Option<Value>, String> {
    let mut request = AGENT.get(url).set("Authorization", &format!("Bearer {}", access.0));
    // (Outlook makes plain text of an email itself)
    if provider == Provider::Microsoft { request = request.set("Prefer", "outlook.body-content-type=\"text\""); }
    // (a file is a lot more than a list)
    let most = if url.contains("/attachments/") {
        request = request.timeout(Duration::from_secs(180));
        64
    } else { 12 };
    let response = match request.call() {
        Ok(r) | Err(ureq::Error::Status(_, r)) => r,
        Err(_) => return Err(format!("Couldn't reach {name}. Check your internet connection.")), // (its text can hold the address asked for)
    };
    let status = response.status();
    let mut bytes = vec![];
    response.into_reader().take(most * 1024 * 1024).read_to_end(&mut bytes).map_err(|_| format!("Couldn't read {name}'s answer."))?;
    let body: Value = serde_json::from_slice(&bytes).unwrap_or_default();
    if status == 200 && body.is_object() { return Ok(Some(body)); }
    refused(provider, name, status, &body)
}

fn write(provider: Provider, method: Method, name: &str, url: &str, body: Option<(&str, Vec<u8>)>, access: &Secret) -> Result<(), Unfinished> {
    let unsure = || (Outcome::Unknown, format!("{name} didn't confirm it, so it may have happened anyway. Look in {name} before you try again."));
    let failed = |why: String| (Outcome::Failed, why);
    // (a connection of its own: one kept from before could break halfway)
    let agent = ureq::AgentBuilder::new().try_proxy_from_env(!cfg!(test)).redirects(0)
        .timeout(Duration::from_secs(if body.as_ref().is_some_and(|(_, b)| b.len() > 1_000_000) { 300 } else { 30 })).build();
    let verb = match method { Method::Get => "GET", Method::Post => "POST", Method::Patch => "PATCH", Method::Delete => "DELETE" };
    let request = agent.request(verb, url).set("Authorization", &format!("Bearer {}", access.0));
    let answer = match body {
        Some((kind, body)) => request.set("Content-Type", kind).send_bytes(&body),
        None if method == Method::Post => request.send_string(""),
        None => request.call(),
    };
    let response = match answer {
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
    Err(failed(refused(provider, name, status, &answer).err().unwrap_or_else(|| (if matches!(name, "Gmail" | "Outlook") { "This email isn't there any more." } else { "That isn't there any more." }).into())))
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
