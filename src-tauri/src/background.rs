//! Widgets' background pages. A widget may name a page of its own (`background` in
//! kind.json) that keeps working while Luna runs: a scores widget checking scores, say.
//! It runs only for a widget whose bubble is on Luna, once you allowed it, together with
//! any sites it may contact (Settings: **Allow and add**, or **Allow** on its card).
//! Taking that back, removing the bubble or deleting the widget stops it.
//!
//! Luna holds every such page in one hidden window (`worker`, ui/worker.html), each in a
//! sealed frame with her kit, as a bubble's page is. Every few seconds she tells that window
//! which pages should run, and the pages use that moment to do their work, so a hidden
//! window's slowed timers never hold them up. A page may do only what its bubble's page may
//! (its file and preferences) plus, from here: contact its allowed sites, keep pictures and
//! data in its own cache beside the widget (served as its own files, and kept through
//! updates), leave desktop notices for its bubble (with `desktopNotices`) and put messages
//! over Luna's head (with `bubble`: see widget_bubble.rs).

use crate::agent::{lock, SharedAgent};
use crate::config::Config;
use crate::{kinds, widget_net};
use serde::Serialize;
use serde_json::{json, Value};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindowBuilder, Window};

const LABEL: &str = "worker";
const TICK: Duration = Duration::from_secs(10);
/// The largest picture a background page may keep.
const PICTURE_MAX: usize = 256 * 1024;
const NOTICES_MAX: usize = 16 * 1024;

/// A background page that should be running, and for which bubble.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub(crate) struct Job {
    pub kind: String,
    pub target: String,
    pub url: String,
    pub notices: bool,
    #[serde(skip)]
    hosts: Vec<String>,
}

/// The pages that may run now: a widget's, for its bubble on Luna (not one taken off her),
/// once you allowed it and, if it names any, at least one of its sites.
pub(crate) fn jobs(cfg: &Config) -> Vec<Job> {
    jobs_with(cfg, kinds::find)
}

fn jobs_with(cfg: &Config, find: impl Fn(&str) -> Option<kinds::Kind>) -> Vec<Job> {
    let mut out: Vec<Job> = Vec::new();
    for s in cfg.shortcuts.iter().filter(|s| !s.kind.is_empty()) {
        if out.iter().any(|j| j.kind == s.kind) || !cfg.widget_background.contains(&s.kind) {
            continue;
        }
        let Some(k) = find(&s.kind) else { continue };
        let Some(page) = kinds::background_page(&k) else { continue };
        let asked = kinds::network_hosts(&k);
        let granted = cfg.widget_grants.get(&s.kind).map(Vec::as_slice).unwrap_or_default();
        let hosts: Vec<_> = asked.iter().filter(|h| granted.contains(h)).cloned().collect();
        if kinds::needs_newer(&k).is_some() || (hosts.is_empty() && !asked.is_empty()) {
            continue;
        }
        // (its version in the address: an update starts the new page afresh)
        let url = format!("{}{page}?v={}", kinds::page_url(&k.id), k.version);
        out.push(Job { kind: k.id, target: s.target.clone(), url, notices: k.desktop_notices, hosts });
    }
    out
}

fn current(app: &AppHandle) -> Vec<Job> {
    let agent = app.state::<SharedAgent>();
    let g = lock(&agent.inner);
    jobs(&g.cfg)
}

/// Only Luna's hidden worker window asks, and only for a page that may run now. Gives the
/// sites that page may contact.
fn allowed(window: &Window, app: &AppHandle, kind: &str, target: &str) -> Result<Job, String> {
    if window.label() != LABEL {
        return Err("Only a widget's background page can ask for that.".into());
    }
    current(app).into_iter().find(|j| j.kind == kind && j.target == target)
        .ok_or_else(|| "That background page isn't allowed to run.".into())
}

/// Shared file and preference commands must also stop on revocation.
pub(crate) fn check_shared_access(window: &Window, app: &AppHandle, kind: &str, target: &str) -> Result<(), String> {
    if window.label() == LABEL { allowed(window, app, kind, target)?; }
    Ok(())
}

/// Keep the hidden window while any page may run, and give it its moment every few seconds.
pub fn start(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        // (the page that's off screen from the start rests with the others: see pages.rs)
        let mut built_at: Option<std::time::Instant> = None;
        // (not while Luna herself is starting, or you've just opened something)
        crate::pages::calm(Duration::from_secs(3), Duration::from_secs(30));
        loop {
            let jobs = current(&app);
            let window = app.get_webview_window(LABEL);
            match (&window, jobs.is_empty()) {
                (None, false) => {
                    // (once a minute at most, if the window can't be made)
                    if built_at.is_none_or(|t| t.elapsed() >= Duration::from_secs(60)) {
                        built_at = Some(std::time::Instant::now());
                        let made = WebviewWindowBuilder::new(&app, LABEL, WebviewUrl::App("worker.html".into()))
                            .title("Luna widgets")
                            .inner_size(320.0, 240.0)
                            .visible(false)
                            .focused(false)
                            .decorations(false)
                            .skip_taskbar(true)
                            .additional_browser_args(crate::BROWSER_ARGS)
                            .build();
                        if let Err(e) = made {
                            crate::util::log(&format!("background pages: {e}"));
                        }
                    }
                }
                (Some(w), true) => {
                    let _ = w.destroy();
                }
                (Some(_), false) => {
                    let _ = app.emit_to(LABEL, "background-tick", &jobs);
                }
                (None, true) => {}
            }
            crate::pages::tidy(&app);
            #[cfg(windows)]
            crate::approval::warm_for_work(&app);
            std::thread::sleep(TICK);
        }
    });
}

/// The pages that should be running (the worker window asks as it starts).
#[tauri::command]
pub(crate) fn background_jobs(window: Window, app: AppHandle) -> Result<Vec<Job>, String> {
    if window.label() != LABEL {
        return Err("Only Luna's worker window can ask for that.".into());
    }
    Ok(current(&app))
}

/// A background page asking one of its allowed sites for something (see widget_net.rs).
#[tauri::command]
pub(crate) async fn background_fetch(window: Window, app: AppHandle, kind: String, target: String, url: String) -> Result<Value, String> {
    let granted = allowed(&window, &app, &kind, &target)?.hosts;
    tauri::async_runtime::spawn_blocking(move || widget_net::fetch(&kind, &url, &granted))
        .await
        .map_err(|e| e.to_string())?
}

/// A background page's cache: `write` text, `read` it, `list` a folder, or `fetch` a
/// picture from an allowed site straight into it (only a real picture is kept).
#[tauri::command]
pub(crate) async fn background_cache(window: Window, app: AppHandle, kind: String, target: String, op: String,
    name: String, text: Option<String>, url: Option<String>) -> Result<Value, String> {
    let granted = allowed(&window, &app, &kind, &target)?.hosts;
    tauri::async_runtime::spawn_blocking(move || match op.as_str() {
        "write" => kinds::cache_write(&kind, &name, text.unwrap_or_default().as_bytes()).map(|_| Value::Null),
        "read" => Ok(kinds::cache_read(&kind, &name).map_or(Value::Null, Value::String)),
        "list" => Ok(json!(kinds::cache_list(&kind, &name))),
        "fetch" => {
            if !kinds::cache_name(&name) {
                return Err("That isn't a name a widget can save under.".into());
            }
            let (status, _, _, bytes) = widget_net::fetch_bytes(&kind, url.as_deref().unwrap_or_default(), &granted)?;
            if status != 200 {
                return Err(format!("The site replied {status}."));
            }
            let (format, width, height) = kinds::picture(&bytes).filter(|_| bytes.len() <= PICTURE_MAX)
                .ok_or("That isn't a picture a widget can keep.")?;
            if !name.ends_with(&format!(".{format}")) {
                return Err(format!("That picture is a {format}, not what its name says."));
            }
            kinds::cache_write(&kind, &name, &bytes)?;
            Ok(json!({ "format": format, "width": width, "height": height, "size": bytes.len() }))
        }
        _ => Err("Unknown cache request.".into()),
    })
    .await
    .map_err(|e| e.to_string())?
}

/// A background page's desktop notices for its bubble, replacing any it left before (the
/// same notices a separate program may leave: see widget_notices.rs).
#[tauri::command]
pub(crate) fn background_notify(window: Window, app: AppHandle, kind: String, target: String, notices: Value) -> Result<(), String> {
    let job = allowed(&window, &app, &kind, &target)?;
    if !job.notices {
        return Err("This widget doesn't show desktop notices.".into());
    }
    let raw = serde_json::to_vec(&json!({ "version": 1, "notices": notices })).map_err(|e| e.to_string())?;
    if raw.len() > NOTICES_MAX || !crate::widget_notices::well_formed(&raw) {
        return Err("Those notices aren't in the expected form.".into());
    }
    let dir = crate::config::config_dir().ok_or("Luna's profile is unavailable.")?.join("widget-notices");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let file = dir.join(format!("{}.json", kinds::identity_key(&kind, &target)?));
    crate::util::write_atomic(&file, &raw).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Shortcut;

    #[test]
    fn a_background_page_runs_only_for_an_allowed_widget_on_luna() {
        let mut kind: kinds::Kind = serde_json::from_str(r#"{"name":"Scores","version":3,"background":"worker.html","network":["api.example.com"],"desktopNotices":true}"#).unwrap();
        kind.id = "scores".into();
        let jobs = |cfg: &Config| jobs_with(cfg, |id| (id == "scores").then(|| kind.clone()));
        let sc = Shortcut { name: "Scores".into(), target: "C:/Scores.json".into(), kind: "scores".into(), ..Default::default() };
        let mut cfg = Config { shortcuts: vec![sc.clone()], ..Default::default() };
        assert!(jobs(&cfg).is_empty(), "not allowed yet");
        cfg.widget_grants.insert("scores".into(), vec!["api.example.com".into(), "stale.example.com".into()]);
        assert!(jobs(&cfg).is_empty(), "sites alone don't start it");
        cfg.widget_background.push("scores".into());
        let j = jobs(&cfg);
        assert_eq!(j.len(), 1);
        assert_eq!(j[0].hosts, ["api.example.com"], "old grants cannot expand network access");
        assert!(j[0].url.ends_with("/scores/worker.html?v=3") && j[0].notices);
        cfg.widget_grants.clear();
        assert!(jobs(&cfg).is_empty(), "revoking its sites stops it");
        cfg.widget_grants.insert("scores".into(), vec!["api.example.com".into()]);
        cfg.archived_shortcuts = std::mem::take(&mut cfg.shortcuts);
        assert!(jobs(&cfg).is_empty(), "a bubble taken off Luna doesn't run it");
    }

    #[test]
    fn a_background_page_needs_a_page_but_not_a_site() {
        let k = |bg: &str, net: &[&str]| kinds::Kind { background: bg.into(), network: net.iter().map(|s| s.to_string()).collect(), ..Default::default() };
        assert_eq!(kinds::background_page(&k("worker.html", &["a.example.com"])).as_deref(), Some("worker.html"));
        assert!(kinds::background_page(&k("worker.html", &[])).is_some());
        let sc = Shortcut { name: "List".into(), target: "C:/List.md".into(), kind: "list".into(), ..Default::default() };
        let mut cfg = Config { shortcuts: vec![sc], ..Default::default() };
        let offline = kinds::Kind { id: "list".into(), ..k("worker.html", &[]) };
        let runs = |cfg: &Config| jobs_with(cfg, |_| Some(offline.clone())).len();
        assert_eq!(runs(&cfg), 0, "it still has to be allowed");
        cfg.widget_background.push("list".into());
        assert_eq!(runs(&cfg), 1);
        for bad in ["", "worker.js", "../worker.html", ".worker.html", "C:/worker.html"] {
            assert!(kinds::background_page(&k(bad, &["a.example.com"])).is_none(), "{bad}");
        }
    }
}
