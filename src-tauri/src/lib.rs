mod agent;
mod approval;
mod bubble;
mod widget_menu;
mod widget_bubble;
mod companion;
#[cfg(any(windows, test))]
mod cat_native;
mod config;
mod kind_package;
mod kinds;
mod last_song;
mod background;
mod pages;
mod reminders;
#[cfg(any(windows, test))]
mod kind_animation;
// (background pages leave notices on any system; Windows shows them)
#[cfg_attr(not(windows), allow(dead_code))]
mod widget_notices;
mod widget_net;
mod accounts;
#[cfg(test)]
mod calendar;
#[cfg_attr(not(test), allow(dead_code))] // (filters and Drive aren't in use)
mod google_connections;
#[cfg(all(windows, feature = "local-build"))]
mod luna_build;
#[cfg(any(all(windows, feature = "local-build"), test))]
mod luna_build_approval;
#[cfg(any(all(windows, feature = "local-build"), test))]
mod luna_build_result;
#[cfg(all(windows, any(feature = "local-build", test)))]
mod luna_build_scope;
#[cfg(any(all(windows, feature = "local-build"), test))]
mod luna_build_watch;
mod projects;
mod sessions;
mod talk;
#[cfg(any(windows, test))]
mod text;
mod titles;
#[cfg(any(windows, test))]
mod sprites;
mod updates;
mod util;
mod setup;
mod widget_host;
mod widget_workspace;
mod widget_edit;
mod write_scope;
pub use write_scope::helper as agent_helper;
mod widgets;

#[cfg(test)]
mod tests;

use bubble::*;
use agent::{lock, Agent, SharedAgent, Snapshot};
use config::{Config, Selection};
use widget_host::sync_shortcuts;
#[cfg(windows)]
use widget_host::{shortcut_at, web_window};
use widgets::widget_of;
use serde::Serialize;
use serde_json::{json, Value};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;
use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{
    AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, Position, State, WebviewUrl,
    WebviewBuilder, WebviewWindow, WebviewWindowBuilder, WindowEvent,
};

/// WebView2 switches shared by every Luna window (they must match, since all windows
/// share one WebView2 instance). Beyond Tauri's defaults they turn off background
/// services a local UI doesn't need: updates, sync, extensions, telemetry pings.
/// Her see-through, always-on-top bubble must keep drawing after a click elsewhere takes
/// the focus (its closing motion plays then): so no occlusion tracking or backgrounding.
/// Pages out of sight are told so by Luna herself (see pages.rs); their timers keep time, for
/// widgets' background work.
/// Drawn in software: on the graphics card, a bubble waits for whatever game is using it.
/// Measured with one running, closing a bubble fell to 8-37 frames a second, frozen for up to
/// half a second at a time; in software it kept 60, for about the same CPU time. (It also
/// stalled the first entrance in fresh Windows profiles.)
/// One process for all of Luna's own pages (a widget's sealed page and each website still have
/// their own): five small pages in five processes cost her more than everything they show.
/// (Every disabled feature goes in the one `--disable-features` list: a second one would
/// replace the first.)
const BROWSER_ARGS: &str = "--disable-gpu --process-per-site --disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection,CalculateNativeWinOcclusion \
--disable-backgrounding-occluded-windows --disable-renderer-backgrounding --disable-background-timer-throttling \
--disable-background-networking --disable-component-update --disable-sync --disable-extensions \
--disable-default-apps --no-first-run --no-pings --disable-domain-reliability \
--autoplay-policy=no-user-gesture-required";

// ---------- which cat is on screen ----------

/// The cat, drawn natively (Windows only; other systems only build Luna for her tests).
#[cfg(windows)]
type NativeCat = Arc<cat_native::Shared>;
#[cfg(not(windows))]
type NativeCat = std::convert::Infallible;

struct NativeSlot(Arc<OnceLock<NativeCat>>);

/// Luna's voice: greetings, agent updates, gentle nudges.
struct CompanionState(Arc<companion::Companion>);

/// Show a speech bubble over Luna.
fn say(slot: &OnceLock<NativeCat>, text: String, dur: Duration) {
    #[cfg(windows)]
    if let Some(n) = slot.get() {
        n.say(text, dur);
    }
    #[cfg(not(windows))]
    let _ = (slot, text, dur);
}

fn native_cat(app: &AppHandle) -> Option<NativeCat> {
    app.try_state::<NativeSlot>().and_then(|s| s.0.get().cloned())
}

#[cfg(windows)]
fn cat_inputs(cfg: &Config) -> cat_native::Inputs {
    cat_native::Inputs {
        busy: false,
        working_elsewhere: false,
        unread: false,
        main_attention: false,
        waiting: false,
        waiting_elsewhere: false,
        chat_on_screen: false,
        message: None,
        chat_open: false,
        menu_open: false,
        wander: cfg.wander,
        mouse_summon: cfg.mouse_summon,
        perch: cfg.perch,
        speed: cfg.speed,
        size: cfg.cat_scale,
    }
}

/// Pass the latest settings to the native cat.
fn sync_cat_settings(app: &AppHandle) {
    #[cfg(windows)]
    if let Some(n) = native_cat(app) {
        let cfg = lock(&app.state::<SharedAgent>().inner).cfg.clone();
        n.update(|i| {
            i.wander = cfg.wander;
            i.mouse_summon = cfg.mouse_summon;
            i.perch = cfg.perch;
            i.speed = cfg.speed;
            i.size = cfg.cat_scale;
        });
        n.set_theme(cfg.dark());
    }
    #[cfg(not(windows))]
    let _ = native_cat(app);
}

fn sync_cat_chat_open(app: &AppHandle, open: bool) {
    if let Some(c) = app.try_state::<CompanionState>() {
        c.0.set_chat_open(open);
    }
    #[cfg(windows)]
    if let Some(n) = native_cat(app) {
        n.update(|i| i.chat_open = open);
    }
    #[cfg(not(windows))]
    let _ = (native_cat(app), open);
}

#[cfg(windows)]
fn sync_cat_agent(n: &NativeCat, payload: &Value) {
    if let Some(name) = payload["agentName"].as_str().or_else(|| payload["snapshot"]["agentName"].as_str()) {
        n.set_agent(name);
    }
}

/// What Luna herself shows of a chat event: every open chat together (working if any is;
/// a reply or a question waiting in any of them), and the agent of the chat on screen.
fn luna_view(payload: &Value) -> Value {
    // (all but a transcript, which she has no use for and can be long)
    let without = |v: &Value, big: &str| match v {
        Value::Object(o) => Value::Object(o.iter().filter(|(k, _)| *k != big).map(|(k, v)| (k.clone(), v.clone())).collect()),
        other => other.clone(),
    };
    let mut v = without(payload, "snapshot");
    if let Some(snapshot) = payload.get("snapshot") { v["snapshot"] = without(snapshot, "items"); }
    let chats = payload["chats"].as_array().or(payload["snapshot"]["chats"].as_array()).cloned().unwrap_or_default();
    let any = |k: &str| json!(chats.iter().any(|c| c[k] == true));
    let unread = json!(chats.iter().any(desktop_unread));
    let main_attention = json!(chats.iter().any(|c| {
        (desktop_unread(c) || c["waitingForYou"] == true)
            && c["selection"]["worktree"].as_str().is_some_and(|path| !widget_workspace::owns(path))
    }));
    match payload["kind"].as_str() {
        Some("status") => {
            for k in ["busy", "waitingForYou"] { v[k] = any(k); }
            v["unread"] = unread;
            v["mainAttention"] = main_attention;
            if payload["shown"] == false {
                if let Some(o) = v.as_object_mut() {
                    o.remove("agentName");
                }
            }
        }
        Some("reset") => {
            for k in ["busy", "waitingForYou"] { v["snapshot"][k] = any(k); }
            v["snapshot"]["unread"] = unread;
            v["snapshot"]["mainAttention"] = main_attention;
        }
        _ => {}
    }
    v
}

fn desktop_unread(chat: &Value) -> bool {
    chat["unread"] == true && chat["replyAvailable"] == true
}

/// Key reply dots by workspace, never by menu position or title.
#[cfg(any(windows, test))]
fn widget_reply_scopes<'a>(chats: impl IntoIterator<Item = &'a Value>) -> std::collections::HashSet<String> {
    chats.into_iter().filter(|chat| desktop_unread(chat))
        .filter_map(|chat| widget_workspace::workspace_of(chat["selection"]["worktree"].as_str()?))
        .collect()
}

/// Every open chat as Luna starts (unread flags restored from the last run), in the shape
/// of a chat "reset" event, for `luna_view`.
#[cfg(windows)]
fn startup_state(app: &AppHandle) -> Value {
    json!({ "kind": "reset", "snapshot": app.state::<SharedAgent>().status() })
}

/// Agent status → native cat (working dots, "Reply" and "Review request" bubbles).
#[cfg(windows)]
fn sync_cat_status(n: &NativeCat, payload: &Value) {
    let state = match payload["kind"].as_str() {
        Some("status") => payload,
        Some("reset") => &payload["snapshot"],
        _ => return,
    };
    let chats = state["chats"].as_array().into_iter().flatten();
    let on_screen = state["transcriptChat"].as_u64();
    // (a reply in front of you needs no "Reply")
    let unread = chats.clone().any(|chat| desktop_unread(chat) && chat["id"].as_u64() != on_screen);
    n.sync_unread(chats.clone().filter(|chat| desktop_unread(chat))
        .filter_map(|chat| chat["id"].as_u64()).collect(), on_screen, widget_reply_scopes(chats));
    n.update(|i| {
        i.busy = state["anyWorking"] == true;
        i.working_elsewhere = state["workingElsewhere"] == true;
        i.unread = unread;
        i.chat_on_screen = on_screen.is_some();
        i.main_attention = state["mainAttention"] == true;
        i.waiting = state["waitingForYou"] == true;
        i.waiting_elsewhere = state["waitingElsewhere"] == true;
    });
}

/// Where the cat is: (x, y, w, h, work area (x, y, w, h), scale), physical pixels.
type CatGeometry = (i32, i32, i32, i32, (i32, i32, i32, i32), f64);

fn cat_geometry(app: &AppHandle) -> Option<CatGeometry> {
    #[cfg(windows)]
    if let Some(n) = native_cat(app) {
        let r = n.rect();
        if r.w > 0 {
            return Some((r.x, r.y, r.w, r.h, r.work, r.scale));
        }
    }
    let _ = app;
    None
}

// ---------- commands called from the UI ----------

type R<T> = Result<T, String>;

/// Skills and commands for the "/" list in the chat.
#[tauri::command]
async fn list_commands(agent: State<'_, SharedAgent>) -> R<Vec<Value>> {
    let a = agent.inner().clone();
    tauri::async_runtime::spawn_blocking(move || a.commands()).await.map_err(|e| e.to_string())?
}

/// The version running, and a newer one if her releases have it (Settings shows both).
#[tauri::command]
fn update_info() -> Value {
    json!({ "current": updates::CURRENT, "newer": updates::newer() })
}

/// A link in a reply: it opens in your browser (web addresses only).
#[tauri::command]
fn open_link(url: String) -> R<()> {
    let ok = (url.starts_with("https://") || url.starts_with("http://")) && !url.chars().any(|c| c.is_whitespace() || c == '"');
    if !ok {
        return Err("That isn't a web address.".into());
    }
    util::open_with_windows(&url)
}

/// "Back" from the chat or Settings: the bubble (which has already tucked itself away)
/// is hidden, kept warm for coming back, and Luna's menu returns.
#[tauri::command]
fn back_to_menu(app: AppHandle, showing: Option<u64>) {
    // (opened again meanwhile: that showing stays, and her menu stays in)
    if hide_bubble(&app, showing) {
        #[cfg(windows)]
        if let Some(n) = native_cat(&app) {
            n.show_menu();
        }
    }
}

/// You clicked outside the chat or Settings: it has tucked itself into Luna. Hide it, kept
/// for as long as Luna runs, so every opening is the same quick one (and a draft survives).
#[tauri::command]
fn tuck_away(app: AppHandle, showing: Option<u64>) {
    hide_bubble(&app, showing);
}

/// Tuck the bubble away for the showing the page closed (see `bubble::end_showing`). False
/// if a newer showing began meanwhile: then nothing changes.
fn hide_bubble(app: &AppHandle, showing: Option<u64>) -> bool {
    let Some(w) = app.get_webview_window("chat") else { return false };
    // (decided in one step: an opening can't slip in between the check and the tuck)
    let Some(tucking) = bubble::end_showing(showing) else {
        util::log("A close from an earlier showing of the bubble was ignored (it was opened again)");
        return false;
    };
    let _ = w.hide();
    let _ = w.set_ignore_cursor_events(false);
    pages::in_hand();
    if tucking {
        widget_bubble::put_away(app);
        let app = app.clone();
        let agent = app.state::<SharedAgent>();
        let mut g = lock(&agent.inner);
        g.chat_open = false;
        g.visible_chat = None;
        g.transcript_chat = None;
        agent.emit_status(&g);
        drop(g);
        sync_cat_chat_open(&app, false);
        #[cfg(windows)]
        if let Some(n) = native_cat(&app) {
            n.attach_bubble(0, (0, 0));
        }
    }
    true
}

/// The page saying an opening took longer than it should: kept in her log (with the steps
/// it took), so a slow one can be found later. Only slow ones are reported.
#[tauri::command]
fn note_slow_open(mode: String, ms: u64, steps: String) {
    let clip = |s: &str, n: usize| s.chars().filter(|c| !c.is_control()).take(n).collect::<String>();
    util::log(&format!("slow opening: {} took {ms} ms ({})", clip(&mode, 40), clip(&steps, 200)));
}

/// One of the bubbles that pop out of Luna was clicked.
#[cfg(windows)]
fn menu_action(app: &AppHandle, action: cat_native::MenuAction) {
    use cat_native::MenuAction::*;
    match action {
        Warm => {
            pages::in_hand();
            // (a click is probably next: the chat's page is ready to draw by then, and nothing
            // that can wait is started now)
            if let Some(chat) = app.get_webview("chat") { pages::wake(&chat); }
            preload_widget(app);
            accounts::page::get_ready();
            let _ = app.emit_to("chat", "library-preload", ());
        }
        NewWidget => {
            if lock(&app.state::<SharedAgent>().inner).cfg.shortcuts.len() >= config::MAX_SHORTCUTS { return; }
            if let Err(e) = open_bubble(app, "widget-draft") {
                util::log(&format!("New Widget menu could not open the bubble: {e}"));
            }
        }
        WidgetContext(widget, anchor) => {
            if let Err(e) = widget_menu::open(app, widget, anchor) {
                util::log(&format!("Widget menu could not open: {e}"));
            }
        }
        CloseContext => {
            if let Some(menu) = widget_menu::open_window(app) { widget_menu::request_dismiss(&menu); }
        }
        Open(0) => {
            if let Err(e) = open_chat_window(app) {
                util::log(&format!("Chat menu could not open the bubble: {e}"));
            }
        }
        Open(1) => {
            let _ = open_bubble(app, "settings");
        }
        Open(k) => {
            let index = k - 2;
            let Some(sc) = shortcut_at(app, index) else { return };
            let widget = widget_of(&sc);
            if widgets::opens_directly(&sc, &widget) {
                widget_host::open_shortcut(app, &sc);
            } else {
                let _ = open_bubble(app, &format!("widget:{index}"));
                let cfg = lock(&app.state::<SharedAgent>().inner).cfg.clone();
                if let Some(plan) = widget_host::site_plan(&cfg, &sc) {
                    // (not loaded yet: once the panel is open, so it opens smoothly)
                    if app.get_window(plan.label()).is_none() { std::thread::sleep(Duration::from_millis(600)); }
                    let _ = web_window(app, &plan, &sc.name);
                }
            }
        }
    }
}

#[cfg(windows)]
fn native_widget_action(app: &AppHandle, widget: config::Shortcut, action: cat_native::WidgetMenuAction) {
    use cat_native::WidgetMenuAction::*;
    let agent = app.state::<SharedAgent>();
    let Some(index) = lock(&agent.inner).cfg.shortcuts.iter().position(|s| s == &widget) else { return; };
    match action {
        Settings => {
            if let Err(e) = open_bubble(app, &format!("widget:{index}:settings")) {
                util::log(&format!("Widget settings could not open: {e}"));
            }
        }
        Archive => {
            if let Err(e) = widget_host::archive_widget(app, &widget) {
                util::log(&format!("Widget could not be archived: {e}"));
            }
        }
        Delete => {
            // The attached Luna popup already asked for confirmation in her own visual
            // language. Never fall through to a mismatched Windows message box.
            let app = app.clone();
            tauri::async_runtime::spawn(async move {
                let result = if widget.kind.is_empty() {
                    widget_host::delete_shortcut(&app, &widget)
                } else {
                    widget_host::delete_kind_matching(app.clone(), widget.kind.clone(), Some(widget)).await
                        .map(|_| ())
                };
                if let Err(e) = result {
                    util::log(&format!("Widget could not be deleted: {e}"));
                    let _ = app.emit_to("chat", "widget-delete-error", e);
                }
            });
        }
    }
}

/// Her menu came out: the chat window loads the first widget that asks for it (`preload`)
/// out of sight, so its data is there the moment its bubble is chosen.
#[cfg_attr(not(windows), allow(dead_code))]
fn preload_widget(app: &AppHandle) {
    let shortcuts = app.state::<SharedAgent>().inner.lock().map(|g| g.cfg.shortcuts.clone()).unwrap_or_default();
    let wanted = shortcuts.iter().position(|sc| {
        if sc.features.as_ref().is_some_and(|features| features.disable_preload) { return false; }
        matches!(widget_of(sc), widgets::Widget::Kind { id, .. } if kinds::find(&id).is_some_and(|k| k.preload))
    });
    if let Some(index) = wanted {
        let _ = app.emit_to("chat", "bubble-preload", json!({ "index": index }));
    }
}

#[cfg(windows)]
/// Load permitted sites out of sight so their widgets can show the first site report.
/// The early pass makes at most one page: YouTube Music can take a while to report its player.
fn warm_site_pages(app: &AppHandle, early: bool) {
    let cfg = lock(&app.state::<SharedAgent>().inner).cfg.clone();
    for sc in &cfg.shortcuts {
        let Some(plan) = widget_host::site_plan(&cfg, sc) else { continue };
        if early && !widget_host::is_youtube_music(&plan.origin) { continue; }
        if app.get_webview(plan.label()).is_none() {
            let _ = web_window(app, &plan, &sc.name);
        }
        if early { break; }
    }
}

#[cfg_attr(not(windows), allow(dead_code))]
/// Her bubbles dragged into a new order around her: kept, and Settings shows it too.
fn save_menu_order(app: &AppHandle, order: &[usize]) {
    let agent = app.state::<SharedAgent>();
    {
        let mut g = lock(&agent.inner);
        g.cfg.menu_order = config::menu_order_keys(order, &g.cfg.shortcuts);
        config::save(&g.cfg);
    }
    let _ = app.emit_to("chat", "settings-changed", get_settings(agent));
}

/// Files dropped on Luna, waiting for the chat to pick them up (`take_dropped`).
static DROPPED: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Files dropped on Luna: the chat opens with them ready to go with your next message.
#[cfg_attr(not(windows), allow(dead_code))]
fn files_dropped(app: &AppHandle, paths: Vec<String>) {
    DROPPED.lock().unwrap_or_else(|e| e.into_inner()).extend(paths);
    let _ = open_bubble(app, "chat");
    let _ = app.emit_to("chat", "dropped", ());
}

#[tauri::command]
fn take_dropped() -> Vec<String> {
    std::mem::take(&mut *DROPPED.lock().unwrap_or_else(|e| e.into_inner()))
}

/// Where the bubble is inside its window (logical pixels; all of it while an edge is held).
/// Outside it the window lets the mouse through to whatever is underneath. Also how wide
/// the bubble is and which side of Luna it's laid out for: she carries the window by them.
#[tauri::command]
fn bubble_region(app: AppHandle, x: f64, y: f64, w: f64, h: f64, width: Option<f64>, side: Option<String>) {
    *BUBBLE_HIT.lock().unwrap_or_else(|e| e.into_inner()) = Some((x, y, w, h));
    // the bubble's width and side as laid out now: Luna carries its window by them, at once
    let moved = {
        let mut p = util::CHAT_PLACE.lock().unwrap_or_else(|e| e.into_inner());
        let was = *p;
        if let Some(bw) = width {
            p.bubble_w = bw * util::system_scale();
        }
        if let Some(side) = side {
            p.up = Some(side != "below");
        }
        (p.up, p.bubble_w) != (was.up, was.bubble_w)
    };
    #[cfg(windows)]
    if let (true, Some(n)) = (moved, native_cat(&app)) {
        n.chat_moved();
    }
    #[cfg(not(windows))]
    let _ = (app, moved);
}

#[tauri::command]
async fn get_projects(agent: State<'_, SharedAgent>) -> R<projects::ProjectList> {
    let (extra, hidden) = {
        let g = lock(&agent.inner);
        (g.cfg.extra_projects.clone(), g.cfg.hidden_projects.clone())
    };
    tauri::async_runtime::spawn_blocking(move || projects::list_projects(&extra, &hidden)).await.map_err(|e| e.to_string())
}

/// Windows' own folder picker (adding a project; where a bubble keeps
/// its file). None if cancelled.
#[tauri::command]
async fn pick_folder(title: Option<String>) -> Option<String> {
    #[cfg(windows)]
    {
        let title = title.unwrap_or_else(|| "Add a project".into());
        rfd::AsyncFileDialog::new().set_title(title).pick_folder().await.map(|f| f.path().to_string_lossy().into_owned())
    }
    #[cfg(not(windows))]
    {
        let _ = title;
        None
    }
}

#[tauri::command]
async fn get_worktrees(path: String) -> R<Vec<projects::Worktree>> {
    tauri::async_runtime::spawn_blocking(move || projects::list_worktrees(&path)).await.map_err(|e| e.to_string())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct AgentInfo {
    id: String,
    name: String,
    available: bool,
    path: String,
    /// It keeps conversations you can come back to.
    conversations: bool,
    /// Its conversations can be deleted from Luna.
    can_delete: bool,
    /// It has commands and settings of its own (the "/" list).
    commands: bool,
}

#[tauri::command]
async fn get_agents(agent: State<'_, SharedAgent>) -> R<Vec<AgentInfo>> {
    let agent = agent.inner().clone();
    // Resolving executables can touch slow PATH entries. Don't hold up the WebView's
    // settings/snapshot requests or its native window while those probes run.
    tauri::async_runtime::spawn_blocking(move || discover_agents(&agent)).await.map_err(|e| e.to_string())
}

fn discover_agents(agent: &SharedAgent) -> Vec<AgentInfo> {
    let cfg = lock(&agent.inner).cfg.clone();
    let mut list: Vec<AgentInfo> = [("pi", &cfg.pi_path), ("claude", &cfg.claude_path)]
        .into_iter()
        .filter(|(id, _)| cfg.builtin_connected(id))
        .map(|(id, o)| {
            let found = util::find_executable(id, o);
            AgentInfo {
                id: id.into(),
                name: cfg.agent_name(id),
                available: found.is_some(),
                path: found.map(|p| p.display().to_string()).unwrap_or_default(),
                conversations: true,
                can_delete: true,
                commands: true,
            }
        })
        .collect();
    // agents you've added yourself
    for c in &cfg.custom_agents {
        let found = util::find_command(&c.command);
        list.push(AgentInfo {
            id: format!("custom:{}", c.id),
            name: c.name.clone(),
            available: found.is_some(),
            path: found.map(|p| p.display().to_string()).unwrap_or_default(),
            conversations: c.acp(),
            // its own way (see `setup::Steps::delete`), or by asking it over ACP
            can_delete: c.acp() && (!setup::steps_for(c).delete.is_empty() || agent.acp_can_delete(&format!("custom:{}", c.id))),
            commands: c.acp(),
        });
    }
    list
}

/// The conversations an agent keeps in a folder: from its files (Pi, Claude Code), or as
/// the agent itself lists them (an ACP agent, the one you're chatting with).
#[tauri::command]
async fn list_conversations(state: State<'_, SharedAgent>, agent: String, cwd: String) -> R<Vec<sessions::Conversation>> {
    let a = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let (kind, chosen) = {
            let g = lock(&a.inner);
            (setup::conversation_kind(&g.cfg, &agent), g.sel.agent == agent && g.sel.worktree == cwd)
        };
        match kind {
            "acp" if chosen => a.conversations(),
            "acp" => Ok(vec![]),
            k => Ok(sessions::list_conversations(k, &cwd)),
        }
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Exact titles for the Open chats list, not limited to the selected worktree.
#[tauri::command]
async fn open_chat_titles(state: State<'_, SharedAgent>) -> R<Vec<agent::OpenChatTitle>> {
    let a = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || a.open_chat_titles()).await.map_err(|e| e.to_string())
}

/// Search saved conversation titles across projects and agents, never transcript text.
#[tauri::command]
async fn search_conversations(state: State<'_, SharedAgent>, query: String) -> R<Vec<sessions::Found>> {
    let added: Vec<config::CustomAgent> = lock(&state.inner).cfg.custom_agents.iter().filter(|a| a.acp()).cloned().collect();
    tauri::async_runtime::spawn_blocking(move || {
        let words: Vec<String> = query.to_lowercase().split_whitespace().map(String::from).collect();
        // the agents you added are asked side by side while Luna reads Pi's and Claude Code's
        let asked: Vec<_> = added.into_iter().map(|def| std::thread::spawn(move || (acp_conversations(&def), def.id))).collect();
        let mut found = sessions::search_titles(&query);
        for (list, id) in asked.into_iter().filter_map(|t| t.join().ok()) {
            for c in list {
                let session = c["sessionId"].as_str().unwrap_or("");
                let title = sessions::acp_title(&format!("custom:{id}"), session, c["title"].as_str());
                if words.is_empty() || !sessions::matches(&title, &words) {
                    continue;
                }
                let updated_ms = c["updatedAt"].as_str().and_then(|t| chrono::DateTime::parse_from_rfc3339(t).ok()).map(|t| t.timestamp_millis().max(0) as u64).unwrap_or(0);
                let cwd = util::native_path(c["cwd"].as_str().unwrap_or(""));
                found.push(sessions::Found { agent: format!("custom:{id}"), cwd, id: c["sessionId"].as_str().unwrap_or("").to_string(), title, updated_ms });
            }
        }
        found.sort_by_key(|f| std::cmp::Reverse(f.updated_ms));
        found.truncate(sessions::MAX_FOUND);
        found
    })
    .await
    .map_err(|e| e.to_string())
}

/// An agent you added: all its conversations as it lists them, kept for two minutes.
fn acp_conversations(def: &config::CustomAgent) -> Vec<Value> {
    type Listed = std::collections::HashMap<String, (std::time::Instant, Vec<Value>)>;
    static LISTED: Mutex<Option<Listed>> = Mutex::new(None);
    let key = format!("{}|{}|{}", def.id, def.command, def.args);
    if let Some((at, list)) = LISTED.lock().ok().and_then(|l| l.as_ref().and_then(|l| l.get(&key).cloned())) {
        if at.elapsed() < Duration::from_secs(120) {
            return list;
        }
    }
    let list = agent::acp_list_everywhere(def).unwrap_or_default();
    if let Ok(mut l) = LISTED.lock() {
        l.get_or_insert_with(Default::default).insert(key, (std::time::Instant::now(), list.clone()));
    }
    list
}

/// Delete a conversation (to the Recycle Bin). Not the one she's busy answering in.
#[tauri::command]
async fn delete_conversation(state: State<'_, SharedAgent>, agent: String, cwd: String, id: String) -> R<()> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || delete_conversation_now(&state, &agent, &cwd, &id)).await.map_err(|e| e.to_string())?
}

fn delete_conversation_now(state: &SharedAgent, agent: &str, cwd: &str, id: &str) -> R<()> {
    if state.conversation_busy(agent, id) {
        return Err("She's still answering in that one. Stop her first.".into());
    }
    let kind = setup::conversation_kind(&lock(&state.inner).cfg, agent);
    // open in a chat: that chat is closed first (the one on screen makes way for a new
    // conversation), so its agent lets go of the file (that takes Windows a moment, so try
    // again for a little while)
    let tries = if state.close_conversation(agent, id) { 8 } else { 1 };
    // Pi's and Claude Code's are their files; an agent you added deletes its own
    let delete = || if kind == "acp" { state.acp_delete(id) } else { sessions::delete_conversation(kind, cwd, id) };
    let mut result = delete();
    for _ in 1..tries {
        if result.is_ok() {
            break;
        }
        std::thread::sleep(Duration::from_millis(150));
        result = delete();
    }
    if result.is_ok() {
        titles::forget(agent, id); // its short title goes with it
    }
    result
}

// Choosing a chat reads its history from disk, saves the open chats and may start its
// agent: never on the window's thread (Luna would stall meanwhile). The page sends these
// one at a time, so they still happen in the order they were asked for.
#[tauri::command]
async fn select(agent: State<'_, SharedAgent>, selection: Selection, resume: Option<bool>, have: Option<Vec<agent::Have>>) -> R<Snapshot> {
    let agent = agent.inner().clone();
    let resume = resume == Some(true) && selection.conversation.is_empty();
    tauri::async_runtime::spawn_blocking(move || agent.select_for_page(selection, resume, have.unwrap_or_default()))
        .await.map_err(|e| e.to_string())
}

/// Show one of the open chats (the one you leave carries on).
#[tauri::command]
async fn show_chat(agent: State<'_, SharedAgent>, chat: u64, notice: Option<bool>, showing: Option<u64>, have: Option<Vec<agent::Have>>) -> R<Snapshot> {
    let agent = agent.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        agent.show_chat_for(chat, notice.unwrap_or(false), have.unwrap_or_default(), || showing.is_none_or(bubble::is_live_showing))
    }).await.map_err(|e| e.to_string())?
}

/// Remove a picker entry and replace it with a blank chat if it was selected.
#[tauri::command]
async fn close_chat(agent: State<'_, SharedAgent>, chat: u64) -> R<Snapshot> {
    let agent = agent.inner().clone();
    tauri::async_runtime::spawn_blocking(move || agent.unlist_chat(chat)).await.map_err(|e| e.to_string())
}

#[tauri::command]
fn get_snapshot(agent: State<SharedAgent>) -> Snapshot {
    agent.snapshot()
}

#[cfg(any(windows, test))]
fn luna_build_request(text: &str, no_files: bool) -> Option<Option<&str>> {
    const ASK: &str = "Build and test this update";
    if !no_files { return None; }
    let text = text.trim();
    if text.trim_end_matches(['.', '!']).eq_ignore_ascii_case(ASK) { return Some(None); }
    let (verb, name) = text.split_once(':')?;
    let name = name.trim_matches(' ');
    (verb.eq_ignore_ascii_case(ASK) && !name.is_empty() && !matches!(name, "." | "..")
        && !name.contains(['/', '\\', ':', '"', '<', '>', '|', '?', '*']) && !name.chars().any(char::is_control))
        .then_some(Some(name))
}

/// "Show in folder" on the latest build's card. The page says which build, never a path.
#[tauri::command]
async fn show_last_build(window: WebviewWindow, at: u64) -> R<()> {
    if window.label() != "chat" { return Err("Open Main Chat to find a build.".into()); }
    #[cfg(all(windows, feature = "local-build"))]
    {
        tauri::async_runtime::spawn_blocking(move || luna_build::show_preview(at)).await.map_err(|e| e.to_string())?
    }
    #[cfg(not(all(windows, feature = "local-build")))]
    {
        let _ = at;
        Err("Local builds aren't available in this Luna.".into())
    }
}

/// The trusted Main Chat settings row reads and changes a grant for the current worktree.
#[tauri::command]
async fn chat_build_automation(window: WebviewWindow, agent: State<'_, SharedAgent>, chat: u64, worktree: String, enabled: Option<bool>) -> R<Option<bool>> {
    if window.label() != "chat" { return Err("Open Main Chat to manage automatic builds.".into()); }
    #[cfg(all(windows, feature = "local-build"))]
    {
        let agent = agent.inner().clone();
        let owner = if enabled == Some(true) { window.hwnd().map_err(|e| e.to_string())?.0 as usize } else { 0 };
        tauri::async_runtime::spawn_blocking(move || agent.chat_build_automation(chat, &worktree, enabled, owner))
            .await.map_err(|e| e.to_string())?
    }
    #[cfg(not(all(windows, feature = "local-build")))]
    {
        let _ = (agent, chat, worktree);
        if enabled.is_some() { return Err("Automatic builds aren't available in this Luna.".into()); }
        Ok(None)
    }
}

#[cfg(test)]
#[test]
fn the_build_request_is_exact_and_attachment_free() {
    assert_eq!(luna_build_request("Build and test this update", true), Some(None));
    assert_eq!(luna_build_request(" BUILD AND TEST THIS UPDATE! ", true), Some(None));
    assert_eq!(luna_build_request("Build and test this update: Google Tasks", true), Some(Some("Google Tasks")));
    assert_eq!(luna_build_request("Build and test this update: Google Tasks", false), None);
    for text in ["Don't build and test this update", "\"Build and test this update\"", "Build and test this update\nthen publish",
        "Build and test this update: ../Google Tasks", "Build and test this update: D:\\Google Tasks",
        "Build and test this update: Google Tasks\nthen publish", "Build and test this update:"] {
        assert_eq!(luna_build_request(text, true), None, "{text}");
    }
}

/// Your message, and what you attached (pictures are read and sent off the main thread).
/// Each goes to the chat it was done in (`chat`; none: the one on screen).
#[tauri::command]
async fn send_message(window: WebviewWindow, agent: State<'_, SharedAgent>, chat: Option<u64>, text: String, files: Option<Vec<agent::Attachment>>) -> R<()> {
    let a = agent.inner().clone();
    let files = files.unwrap_or_default();
    #[cfg(windows)]
    if window.label() == "chat" && luna_build_request(&text, files.is_empty()).is_some() {
        #[cfg(feature = "local-build")]
        {
            let local = a.clone();
            let request = text.clone();
            let took = tauri::async_runtime::spawn_blocking(move || {
                let name = luna_build_request(&request, true).flatten();
                local.build_luna_from_chat(chat, &request, name)
            })
                .await.map_err(|e| e.to_string())??;
            if took || a.report_luna_build_unavailable(chat, &text)? { return Ok(()); }
        }
        return Err("Local builds aren't available for this chat.".into());
    }
    #[cfg(not(windows))]
    let _ = window;
    tauri::async_runtime::spawn_blocking(move || a.send_in(chat, text, files)).await.map_err(|e| e.to_string())?
}

#[tauri::command]
fn stop_agent(agent: State<SharedAgent>, chat: Option<u64>) {
    agent.interrupt_in(chat);
}

#[tauri::command]
fn answer_permission(agent: State<SharedAgent>, chat: Option<u64>, request_id: String, decision: String) -> R<()> {
    agent.answer_permission_in(chat, &request_id, &decision)
}

/// Your answer to a question the agent asked (`answer`: none if you skipped it).
#[tauri::command]
fn answer_question(agent: State<SharedAgent>, chat: Option<u64>, id: String, answer: Option<Value>) -> R<()> {
    agent.answer_question_in(chat, &id, answer)
}

#[tauri::command]
fn mark_read(app: AppHandle, agent: State<SharedAgent>, chat: Option<u64>, transcript: Option<u64>, tucking: Option<bool>, showing: Option<u64>) {
    // A report from a superseded panel cannot mark the newer chat read or
    // dismiss its floating review. Empty reports may still clear display state.
    if showing.is_some_and(|id| !bubble::is_current_showing(id)) { return; }
    let window = app.get_webview_window("chat").filter(|w| w.is_visible().unwrap_or(false));
    #[cfg(windows)]
    if let (Some(tucking), Some(n)) = (tucking, native_cat(&app)) {
        n.set_chat_tucking(tucking && window.is_some());
    }
    #[cfg(not(windows))]
    let _ = tucking;
    let transcript = transcript.filter(|_| window.is_some());
    let chat = chat.filter(|_| window.is_some_and(|w| w.is_focused().unwrap_or(false)));
    let displayed = agent.mark_read(chat, transcript);
    approval::transcript_shown(&app, displayed);
}

/// You've begun typing in this chat: its agent gets ready (see `Agent::detect_pi_metrics`).
#[tauri::command]
fn warm_agent(agent: State<SharedAgent>, chat: u64) {
    let agent = agent.inner().clone();
    tauri::async_runtime::spawn_blocking(move || agent.detect_pi_metrics(chat));
}

#[tauri::command]
fn get_settings(agent: State<SharedAgent>) -> Value {
    let g = lock(&agent.inner);
    let mut v = serde_json::to_value(&g.cfg).unwrap_or(json!({}));
    // how many bubbles of your own she holds (Settings goes by it; it isn't a setting)
    v["maxShortcuts"] = json!(config::MAX_SHORTCUTS);
    // where Customize chats run, so Chat can tell a widget's chats from its own
    v["widgetWorkspaces"] = json!(widget_workspace::root());
    v
}

#[tauri::command]
fn save_settings(app: AppHandle, settings: Value) -> R<()> {
    commit_settings(&app, settings)
}

/// Merge `settings` into Luna's settings, check and save them, then bring every window
/// and the native menu up to date. Grants change only through their own command.
pub(crate) fn commit_settings(app: &AppHandle, settings: Value) -> R<()> {
    let agent = app.state::<SharedAgent>();
    let restart_agent;
    {
        let mut g = lock(&agent.inner);
        let mut merged = serde_json::to_value(&g.cfg).map_err(|e| e.to_string())?;
        if let (Some(m), Some(s)) = (merged.as_object_mut(), settings.as_object()) {
            for (k, v) in s {
                // Network consent is changed only by the dedicated grant command.
                if m.contains_key(k) && !matches!(k.as_str(), "last" | "openChats" | "widgetGrants" | "widgetBackground") {
                    m.insert(k.clone(), v.clone());
                }
            }
        }
        let mut new_cfg: Config = serde_json::from_value(merged).map_err(|e| e.to_string())?;
        let agents = new_cfg.connected_builtins.get_or_insert_with(Vec::new);
        agents.retain(|agent| matches!(agent.as_str(), "pi" | "claude"));
        agents.sort();
        agents.dedup();
        new_cfg.shortcuts.retain(|s| !s.target.trim().is_empty());
        if new_cfg.shortcuts.len() > config::MAX_SHORTCUTS {
            return Err(format!("Only {} optional bubbles can be active. Remove one first.", config::MAX_SHORTCUTS));
        }
        for shortcut in g.cfg.shortcuts.iter().chain(&g.cfg.archived_shortcuts) {
            config::forget_removed_shortcut_state(&mut new_cfg, &shortcut.target);
        }
        if let Some(why) = config::second_widget_bubble(&g.cfg, &new_cfg) {
            return Err(why);
        }
        restart_agent = new_cfg.claude_permission_mode != g.cfg.claude_permission_mode
            || new_cfg.claude_path != g.cfg.claude_path
            || new_cfg.pi_path != g.cfg.pi_path;
        #[cfg(windows)]
        let changed_hotkey = if new_cfg.summon_hotkey != g.cfg.summon_hotkey {
            let n = native_cat(app).ok_or("Luna's shortcut service isn't available.")?;
            let key = cat_native::summon::SummonKey::parse(&new_cfg.summon_hotkey)?;
            n.set_summon_hotkey(key)?;
            Some(n)
        } else { None };
        if let Err(e) = config::persist(&new_cfg) {
            #[cfg(windows)]
            if let Some(n) = changed_hotkey {
                let old = cat_native::summon::SummonKey::parse(&g.cfg.summon_hotkey).unwrap_or(cat_native::summon::SummonKey::DEFAULT);
                if let Err(why) = n.set_summon_hotkey(old) { util::log(&format!("Couldn't restore the former summon shortcut: {why}")); }
            }
            return Err(format!("Settings not saved: {e}"));
        }
        widget_host::forget_removed_bubbles(&g.cfg, &new_cfg);
        g.cfg = new_cfg;
    }
    if restart_agent {
        // New permission mode / program path takes effect on each chat's next message.
        agent.restart_agents();
    }
    publish_settings(app);
    Ok(())
}

/// Notify the live surfaces only after the authoritative settings commit.
fn publish_settings(app: &AppHandle) {
    let agent = app.state::<SharedAgent>();
    agent.close_orphaned_chats();
    let _ = app.emit_to("chat", "settings-changed", get_settings(agent.clone()));
    // Archive/restore changes desktop routing even if no agent is running.
    agent.emit_status(&lock(&agent.inner));
    sync_cat_settings(app);
    let cfg = lock(&agent.inner).cfg.clone();
    sync_shortcuts(app, &cfg);
    widget_host::sync_theme(app, &cfg);
}

#[tauri::command]
fn bring_cat_back(app: AppHandle) {
    #[cfg(windows)]
    if let Some(n) = native_cat(&app) {
        n.go_home();
    }
    #[cfg(not(windows))]
    let _ = app;
}

static QUITTING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Quit Luna: she says goodbye and walks off first (about three seconds), then the app closes.
#[tauri::command]
fn quit_app(app: AppHandle) {
    if QUITTING.swap(true, std::sync::atomic::Ordering::SeqCst) {
        return;
    }
    save_cat_position(&app);
    close_chat_window(&app);
    #[cfg(windows)]
    if let Some(n) = native_cat(&app) {
        n.farewell(farewell_line());
        std::thread::spawn(move || {
            // The cat acknowledges after the final fade. The deadline is only a fallback
            // for an unresponsive window and allows the native five-second bed timeout.
            let deadline = std::time::Instant::now() + Duration::from_secs(8);
            while !n.gone() && std::time::Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(50));
            }
            finish_quit(&app);
        });
        return;
    }
    finish_quit(&app);
}

fn finish_quit(app: &AppHandle) {
    app.state::<SharedAgent>().shutdown();
    #[cfg(windows)]
    if let Some(n) = native_cat(app) {
        n.close();
    }
    app.exit(0);
}

/// What she says as she leaves, for the time of day.
#[cfg_attr(not(windows), allow(dead_code))]
fn farewell_line() -> String {
    use chrono::Timelike;
    let h = chrono::Local::now().hour();
    let n = (std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.subsec_nanos()).unwrap_or(0) / 1000) as usize;
    let lines: &[&str] = match h {
        22..=23 | 0..=4 => &["Good night!", "Sleep well. Bye!", "Night night!"],
        18..=21 => &["Have a lovely evening!", "Bye! See you tomorrow?", "Off I go. Bye!"],
        _ => &["Bye! See you soon", "Off for a nap. Bye!", "See you later!"],
    };
    lines[n % lines.len()].to_string()
}

// ---------- tray ----------

fn build_tray(app: &AppHandle) -> tauri::Result<()> {
    let cfg = lock(&app.state::<SharedAgent>().inner).cfg.clone();
    let open = MenuItem::with_id(app, "open", "Open chat", true, None::<&str>)?;
    let roam = CheckMenuItem::with_id(app, "roam", "Let Luna roam", true, cfg.wander, None::<&str>)?;
    let home = MenuItem::with_id(app, "home", "Bring Luna back", true, None::<&str>)?;
    let auto = CheckMenuItem::with_id(app, "autostart", "Start with Windows", cfg!(windows), config::autostart_enabled(), None::<&str>)?;
    let sep = PredefinedMenuItem::separator(app)?;
    let quit = MenuItem::with_id(app, "quit", "Quit Luna", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&open, &roam, &home, &auto, &sep, &quit])?;

    let mut builder = TrayIconBuilder::with_id("main")
        .tooltip("Luna")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(move |app, e| match e.id.as_ref() {
            "open" => {
                let _ = open_chat_window(app);
            }
            "roam" => {
                let agent = app.state::<SharedAgent>();
                let on = {
                    let mut g = lock(&agent.inner);
                    g.cfg.wander = !g.cfg.wander;
                    config::save(&g.cfg);
                    g.cfg.wander
                };
                let _ = roam.set_checked(on);
                let _ = app.emit_to("chat", "settings-changed", get_settings(agent));
                sync_cat_settings(app);
            }
            "home" => bring_cat_back(app.clone()),
            "autostart" => {
                let want = !config::autostart_enabled();
                let _ = config::set_autostart(want);
                let _ = auto.set_checked(config::autostart_enabled());
            }
            "quit" => quit_app(app.clone()),
            _ => {}
        })
        .on_tray_icon_event(|tray, e| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
                toggle_chat_window(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder.build(app)?;
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    util::log(&format!("Luna {} starting", env!("CARGO_PKG_VERSION")));
    #[cfg(all(windows, feature = "local-build"))]
    if let Err(e) = write_scope::guard_build_host() { util::log(&format!("The protected local builder is unavailable: {e}")); }
    // started by Windows at sign-in, a second start this soon after is Windows starting her
    // twice (an older start-up entry), not you
    const SIGN_IN_GRACE: Duration = Duration::from_secs(30);
    let (started, autostarted) = (std::time::Instant::now(), std::env::args().any(|a| a == "--autostart"));
    // a crash leaves a note in the log instead of vanishing silently
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        util::log(&format!("crashed: {info}"));
        default_hook(info);
    }));
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(move |app, args, _cwd| {
            // started again by hand: bring up the chat. Not when Windows starts it (at sign-in
            // it may do so twice, from older start-up entries too): she only greets you then.
            let at_sign_in = args.iter().any(|a| a == "--autostart") || (autostarted && started.elapsed() < SIGN_IN_GRACE);
            if !at_sign_in {
                let _ = open_chat_window(app);
            }
        }))
        // the pages of kinds of bubble, sealed off (see kinds.rs)
        .register_uri_scheme_protocol(kinds::SCHEME, |ctx, request| {
            let path = request.uri().path();
            let (status, mime, body) = kinds::serve(path);
            // An installed widget may show pictures from the sites it asks for and you
            // allowed (`network`), and from nowhere else.
            let policy = kinds::draft_policy(path).or_else(|| {
                let id = path.trim_start_matches('/').split('/').next().unwrap_or("");
                let granted = ctx.app_handle().try_state::<SharedAgent>()
                    .and_then(|a| a.inner.lock().ok().and_then(|g| g.cfg.widget_grants.get(id).cloned()))
                    .unwrap_or_default();
                kinds::page_policy(id, &granted)
            });
            tauri::http::Response::builder()
                .status(status)
                .header("Content-Type", mime)
                .header("Content-Security-Policy", policy.as_deref().unwrap_or(kinds::PAGE_POLICY))
                // a sealed page has no origin of its own: its fonts (Luna's kit) are fetched
                // from "elsewhere" (only kinds' own files are served here, never your data)
                .header("Access-Control-Allow-Origin", "*")
                .body(body)
                .unwrap_or_default()
        })
        .setup(move |app| {
            let handle = app.handle().clone();
            let cfg = config::load();
            config::refresh_widget_registry(&cfg);
            kinds::prepare_directory();
            reminders::start(&handle);
            // checking/updating "start with Windows" can take a moment: never make her wait
            std::thread::spawn(|| config::ensure_autostart(&mut config::load()));
            let slot: Arc<OnceLock<NativeCat>> = Arc::new(OnceLock::new());
            app.manage(NativeSlot(slot.clone()));
            // Luna's voice
            let (say_slot, prefs_app) = (slot.clone(), handle.clone());
            let companion = companion::Companion::new(
                Box::new(move |text, dur| say(&say_slot, text, dur)),
                Box::new(move || {
                    let cfg = prefs_app
                        .try_state::<SharedAgent>()
                        .map(|a| lock(&a.inner).cfg.clone())
                        .unwrap_or_default();
                    companion::Prefs { greetings: cfg.talk_greetings, agent: cfg.talk_agent, wellbeing: cfg.talk_wellbeing }
                }),
                Box::new(util::user_idle_secs),
                Box::new(util::quiet_mode),
                {
                    let slot = slot.clone();
                    Box::new(move |lines| {
                        #[cfg(windows)]
                        if let Some(n) = slot.get() {
                            n.set_hover_lines(lines);
                        }
                        #[cfg(not(windows))]
                        let _ = (&slot, lines);
                    })
                },
                {
                    let slot = slot.clone();
                    Box::new(move || {
                        #[cfg(windows)]
                        if let Some(n) = slot.get() {
                            n.hop();
                        }
                        #[cfg(not(windows))]
                        let _ = &slot;
                    })
                },
            );
            app.manage(CompanionState(companion.clone()));
            // a new version: she says so once (per version), and Settings shows it
            let told_app = handle.clone();
            updates::start(move |r| {
                let _ = told_app.emit_to("chat", "update-available", r);
                #[cfg(windows)]
                {
                    let Some(agent) = told_app.try_state::<SharedAgent>() else { return };
                    let unseen = lock(&agent.inner).cfg.update_told != r.version;
                    if unseen {
                        if let Some(n) = native_cat(&told_app) {
                            n.announce_update(r.version.clone());
                        }
                    }
                }
            });

            let emitter = handle.clone();
            #[cfg(windows)]
            let cat_slot = slot.clone();
            let voice = companion.clone();
            let agent = Agent::new(
                Box::new(move |event, payload| {
                    if event == "chat" {
                        // (words and items pass as they are: only these two say how the chats are)
                        let luna = if matches!(payload["kind"].as_str(), Some("status" | "reset")) { std::borrow::Cow::Owned(luna_view(&payload)) } else { std::borrow::Cow::Borrowed(&payload) };
                        #[cfg(windows)]
                        if let Some(n) = cat_slot.get() {
                            sync_cat_status(n, &luna);
                            sync_cat_agent(n, &luna);
                            if payload["kind"] == "finished" {
                                if let Some(chat) = payload["chat"].as_u64() {
                                    n.notify_finished(
                                        chat,
                                        payload["replyAgent"].as_str().unwrap_or("Your agent"),
                                        payload["preview"].as_str(),
                                    );
                                }
                            }
                        }
                        voice.on_chat_event(&luna);
                    }
                    // The approval window receives a signal, not the transcript.
                    if event == "chat" && payload["kind"] == "status" && approval::active_id().is_some() {
                        let _ = emitter.emit_to("approval", "approval-changed", ());
                    }
                    // Luna's other pages (sites in widgets) never get the chat.
                    let _ = emitter.emit_to("chat", event, payload);
                }),
                cfg.clone(),
            );
            #[cfg(all(windows, feature = "local-build"))]
            agent.watch_build_inputs();
            accounts::page::stay_signed_in();
            app.manage(agent);
            accounts::widgets::start_background(app.handle().clone());
            {
                let cfg = cfg.clone();
                std::thread::spawn(move || widget_workspace::tidy_empty(&cfg));
            }
            // widgets' background pages you allowed, out of sight while she runs
            background::start(&handle);
            widget_bubble::start(&handle);
            // notices a widget's own local program leaves for its bubbles (opt-in, data only)
            #[cfg(windows)]
            widget_notices::start(&handle);

            // Luna herself, drawn natively (a few MB)
            #[cfg(windows)]
            {
                let (h2, h3, h4) = (handle.clone(), handle.clone(), handle.clone());
                let start = cfg.cat_x.zip(cfg.cat_y);
                let (h5, h6, h7, h8) = (handle.clone(), handle.clone(), handle.clone(), handle.clone());
                let update_app = handle.clone();
                let handlers = cat_native::Handlers {
                    on_focus_chat: Box::new(move || focus_chat_window(&h7)),
                    on_dropped: Box::new(move |x, y| save_cat_xy(&h2, x, y)),
                    on_moment: Box::new(move |m| companion.moment(m)),
                    on_menu: Box::new(move |i| menu_action(&h3, i)),
                    on_reorder: Box::new(move |order: Vec<usize>| save_menu_order(&h4, &order)),
                    // Each status bubble opens what it's about.
                    on_status: Box::new(move |status, pill_up| match status {
                        cat_native::Status::Update => drop(open_bubble(&h5, "settings:update")),
                        cat_native::Status::Ask => approval::request(&h5, pill_up),
                        cat_native::Status::Message(serial) => widget_bubble::open(&h5, serial),
                        cat_native::Status::Finished(chat) => drop(open_bubble(&h5, &format!("reply:{chat}"))),
                        cat_native::Status::Alert => drop(open_bubble(&h5, "reply")),
                        cat_native::Status::Dots => {
                            if let Some(chat) = h5.state::<SharedAgent>().working_chat() {
                                let _ = open_bubble(&h5, &format!("working:{chat}"));
                            }
                        }
                    }),
                    on_frantic: Box::new(move || reminders::open_due(&h8)),
                    on_update_shown: Box::new(move |version| {
                        if let Some(agent) = update_app.try_state::<SharedAgent>() {
                            let mut g = lock(&agent.inner);
                            if updates::newer().is_some_and(|r| r.version == version) && g.cfg.update_told != version {
                                g.cfg.update_told = version;
                                config::save(&g.cfg);
                            }
                        }
                    }),
                    on_files: Box::new(move |paths| files_dropped(&h6, paths)),
                };
                match cat_native::start(start, cat_inputs(&cfg),
                    cat_native::summon::SummonKey::parse(&cfg.summon_hotkey).unwrap_or(cat_native::summon::SummonKey::DEFAULT), handlers) {
                    Ok(n) => {
                        n.set_agent(&cfg.spoken_name(&cfg.last.agent));
                        n.set_theme(cfg.dark());
                        // Replies left unread before the last quit: her Chat bubble's dot and
                        // "Reply" show from the start, not only after the next chat event.
                        sync_cat_status(&n, &luna_view(&startup_state(&handle)));
                        // her settings were damaged and put aside at startup: say so once
                        let note = config::RECOVERY.lock().unwrap_or_else(|e| e.into_inner()).take();
                        if let Some(note) = note {
                            n.say(note, Duration::from_secs(9));
                        }
                        let _ = slot.set(n);
                        sync_shortcuts(&handle, &cfg);
                        // What makes the first use quick loads (hidden) once she's settled in and
                        // you aren't using her: her widget menu, a widget that asks for it,
                        // one permitted Music page, then the remaining sites.
                        let h5 = handle.clone();
                        std::thread::spawn(move || {
                            let (calm, most) = (Duration::from_secs(4), Duration::from_secs(600));
                            pages::calm(calm, most);
                            widget_menu::prewarm(&h5);
                            pages::calm(calm, most);
                            preload_widget(&h5);
                            pages::calm(calm, most);
                            warm_site_pages(&h5, true);
                            pages::calm(Duration::from_secs(12), most);
                            #[cfg(feature = "crash-drill")]
                            widget_menu::drill(&h5);
                            warm_site_pages(&h5, false);
                        });
                        watch_outside_clicks(&handle);
                    }
                    Err(e) => util::log(&format!("Luna couldn't appear ({e})")),
                }
            }
            // At sign-in Windows starts Luna before the taskbar is ready, so adding the tray
            // icon can fail at first. That must never stop her: keep trying in the background.
            if let Err(e) = build_tray(&handle) {
                util::log(&format!("tray icon not ready yet ({e}); retrying"));
                let h = handle.clone();
                std::thread::spawn(move || {
                    for attempt in 1..=90 {
                        std::thread::sleep(Duration::from_secs(2));
                        let (tx, rx) = std::sync::mpsc::channel();
                        let h2 = h.clone();
                        let _ = h.run_on_main_thread(move || {
                            let _ = tx.send(build_tray(&h2).map_err(|e| e.to_string()));
                        });
                        match rx.recv_timeout(Duration::from_secs(5)) {
                            Ok(Ok(())) => {
                                util::log(&format!("tray icon added (attempt {attempt})"));
                                return;
                            }
                            Ok(Err(e)) if attempt == 90 => util::log(&format!("tray icon gave up: {e}")),
                            _ => {}
                        }
                    }
                });
            }
            #[cfg(windows)]
            {
                let warm = handle.clone();
                let _ = handle.run_on_main_thread(move || warm_first_bubble(&warm));
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            bubble_region,
            approval::approval_ready,
            approval::approval_snapshot,
            approval::approval_layout,
            approval::approval_show,
            approval::approval_hide,
            list_commands,
            open_link,
            update_info,
            back_to_menu,
            widget_menu::choose_widget_menu,
            tuck_away,
            note_slow_open,
            warm_agent,
            get_projects,
            get_worktrees,
            get_agents,
            list_conversations,
            open_chat_titles,
            search_conversations,
            select,
            show_chat,
            close_chat,
            get_snapshot,
            chat_build_automation,
            show_last_build,
            send_message,
            stop_agent,
            answer_permission,
            answer_question,
            take_dropped,
            mark_read,
            get_settings,
            save_settings,
            bring_cat_back,
            quit_app,
            widget_host::widget_info,
            widget_workspace::widget_workspace,
            widget_workspace::widget_draft,
            widget_workspace::widget_draft_keep,
            widget_workspace::widget_draft_discard,
            widget_workspace::widget_drafts,
            widget_workspace::widget_draft_forget,
            widget_host::widget_act,
            widget_host::widget_page,
            widget_host::show_widget,
            accounts::page::accounts_status,
            accounts::page::accounts_connect,
            accounts::page::accounts_cancel,
            accounts::page::accounts_disconnect,
            accounts::page::show_accounts,
            accounts::page::accounts_put_away,
            accounts::page::accounts_permit,
            accounts::widgets::accounts_widget,
            accounts::widgets::accounts_widget_use,
            accounts::widgets::accounts_widget_background,
            accounts::widgets::widget_calendars,
            accounts::widgets::widget_calendar_use,
            accounts::widgets::widget_calendar,
            accounts::widgets::widget_task_lists,
            accounts::widgets::widget_task_list_use,
            accounts::widgets::widget_tasks,
            accounts::widgets::widget_task_change,
            accounts::widgets::widget_event_change,
            accounts::widgets::widget_mail_folders,
            accounts::widgets::widget_mail_mark,
            accounts::widgets::widget_mail_attach,
            accounts::widgets::widget_mail,
            accounts::widgets::widget_mail_open,
            accounts::widgets::widget_mail_ask,
            accounts::widgets::widget_mail_answer,
            widget_host::widget_back,
            widget_host::widget_state,
            widget_host::widget_icon,
            widget_host::widget_launch,
            widget_host::find_app,
            widget_host::list_kinds,
            widget_host::list_downloads,
            widget_host::pick_widget_download,
            widget_host::install_download,
            widget_host::delete_kind,
            widget_host::bubble_looks,
            widget_host::widget_read,
            widget_host::widget_write,
            widget_host::widget_preferences,
            widget_host::widget_stamp,
            widget_host::widget_hop,
            widget_bubble::widget_bubble,
            widget_bubble::widget_opened,
            widget_host::widget_animate,
            widget_host::widget_fetch,
            widget_host::widget_error,
            widget_host::widget_errors,
            widget_host::clear_widget_error,
            widget_host::grant_widget,
            widget_host::grant_widget_site,
            pick_folder,
            delete_conversation,
            setup::agent_status,
            setup::agent_setup,
            widget_host::widget_sign_out,
            background::background_jobs,
            background::background_fetch,
            background::background_cache,
            background::background_notify
        ])
        .build(tauri::generate_context!())
        .expect("error while starting Luna")
        .run(|app, event| {
            if let tauri::RunEvent::ExitRequested { api, code, .. } = &event {
                // Closing the chat window must not quit the app; only "Quit" does.
                if code.is_none() {
                    api.prevent_exit();
                }
            }
            if let tauri::RunEvent::Exit = event {
                save_cat_position(app);
                #[cfg(windows)]
                if let Some(n) = native_cat(app) {
                    n.close();
                }
                if let Some(a) = app.try_state::<SharedAgent>() {
                    a.shutdown();
                }
            }
        });
}

#[cfg(test)]
mod permission_tests {
    /// Every command must be listed in build.rs and granted to Luna's windows, or her pages
    /// can't call it (listing some gates them all).
    #[test]
    fn every_command_is_listed_and_granted() {
        let src = include_str!("lib.rs");
        let block = &src[src.find("tauri::generate_handler![").unwrap()..];
        let block = &block[block.find('[').unwrap() + 1..block.find("])").unwrap()];
        let handled: Vec<&str> = block.split(',').map(|c| c.trim().rsplit("::").next().unwrap_or("")).filter(|c| !c.is_empty()).collect();
        let build = include_str!("../build.rs");
        let granted = include_str!("../capabilities/default.json");
        let remote = include_str!("../capabilities/widgets.json");
        let worker = include_str!("../capabilities/worker.json");
        let approval = include_str!("../capabilities/approval.json");
        let popup = include_str!("../capabilities/widget-menu.json");
        let authoring = include_str!("../capabilities/widget-authoring.json");
        let chat_build = include_str!("../capabilities/chat-build.json");
        let accounts = include_str!("../capabilities/accounts.json");
        assert!(accounts.contains("\"windows\": [\"chat\"]") && !accounts.contains("remote"));
        assert!(chat_build.contains("\"windows\": [\"chat\"]") && !chat_build.contains("remote"));
        assert_eq!(chat_build.matches("\"allow-").count(), 2);
        assert!(authoring.contains("\"windows\": [\"chat\"]"), "widget authoring is Luna's bubble only");
        for c in &handled {
            assert!(build.contains(&format!("\"{c}\"")), "{c} is missing from build.rs");
            let perm = format!("\"allow-{}\"", c.replace('_', "-"));
            let other = [granted, remote, worker, approval, popup, authoring].iter().any(|scope| scope.contains(&perm));
            let (build_only, mine_only) = (chat_build.contains(&perm), accounts.contains(&perm));
            assert!(other || build_only || mine_only, "{c} isn't granted");
            assert_eq!(c.contains("account") || c.starts_with("widget_mail") || c.starts_with("widget_calendar") || c.starts_with("widget_event") || c.starts_with("widget_task"), mine_only, "{c}");
            if mine_only { assert!(!other && !build_only, "{c} isn't exclusive to Luna's own bubble"); }
            assert_eq!(["chat_build_automation", "show_last_build"].contains(c), build_only);
            if build_only { assert!(!other, "{c} isn't exclusive to Main Chat"); }
            if authoring.contains(&perm) {
                assert!(!granted.contains(&perm) && !remote.contains(&perm) && !worker.contains(&perm), "{c} reaches a page other than Luna's bubble");
            }
            if popup.contains(&perm) {
                assert_eq!(*c, "choose_widget_menu");
                assert!(!granted.contains(&perm) && !remote.contains(&perm) && !worker.contains(&perm) && !approval.contains(&perm));
            }
            if c.starts_with("approval_") {
                assert!(approval.contains(&perm) && !granted.contains(&perm) && !remote.contains(&perm) && !worker.contains(&perm));
            }
            // background commands belong to the hidden worker window only
            assert_eq!(c.starts_with("background_"), worker.contains(&perm) && !granted.contains(&perm), "{c} is granted to the wrong window");
        }
        // websites only ever get the two reporting commands
        assert_eq!(remote.matches("\"allow-").count(), 2);
    }
}

