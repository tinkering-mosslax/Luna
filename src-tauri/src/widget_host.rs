//! The windows and commands behind your bubbles' widgets: a site's page (kept running,
//! hidden, and shown by Luna with its Back bar), what it reports, signing in and out,
//! folders and programs, and the file a kind of bubble keeps. What a bubble *is* (and the
//! page's bridge) is in `widgets`; kinds themselves are in `kinds`.

use super::*;
use widgets::{resolve_shortcut, widget_of, TargetKind};

/// How a bubble you added looks in her menu: its own picture (a site's icon, an app's, a
/// kind's), or one of hers (a globe, "open") until it has one. `fetch`: download a missing
/// site icon (active bubbles only).
#[cfg(windows)]
fn bubble_look(app: &AppHandle, s: &config::Shortcut, fetch: bool) -> cat_native::ShortcutBubble {
    use cat_native::{Icon, ShortcutBubble};
    // a kind: its icon.png (see kinds.rs)
    if !s.kind.is_empty() {
        return ShortcutBubble { icon: Icon::Open, widget: Some(s.clone()), picture: kinds::icon(&s.kind), ..Default::default() };
    }
    let look = match resolve_shortcut(s) {
        // programs and installed apps show their own icon (in her line style)
        TargetKind::App(p) | TargetKind::Installed(p) => ShortcutBubble { icon: Icon::Open, exe: Some(p), ..Default::default() },
        // a site: its own icon (fetched the first time), a globe until it arrives
        TargetKind::Web(url) => {
            let picture = widgets::icon_path(&url).filter(|p| p.is_file());
            if fetch && picture.is_none() {
                fetch_icon_later(app, &url);
            }
            ShortcutBubble { icon: Icon::Globe, picture, ..Default::default() }
        }
        TargetKind::Other => ShortcutBubble { icon: Icon::Open, ..Default::default() },
    };
    ShortcutBubble { widget: Some(s.clone()), ..look }
}

/// Hand Luna the bubbles you added (and the apps whose icons to show on them). Only active
/// shortcuts reach her menu; a site window whose bubble is no longer active is closed and
/// its cached state dropped.
#[allow(unused_variables)]
pub(crate) fn sync_shortcuts(app: &AppHandle, cfg: &Config) {
    let list = &cfg.shortcuts;
    // Archive keeps local widget state, but only active widgets may keep a live page.
    let kinds = list.iter().map(|s| (s, false))
        .chain(cfg.archived_shortcuts.iter().map(|s| (s, true)))
        .filter(|(s, _)| !s.kind.is_empty())
        .map(|(s, archived)| json!({ "kind": s.kind, "target": s.target, "archived": archived }))
        .collect::<Vec<_>>();
    let _ = app.emit_to("chat", "widget-bubbles", kinds);
    let active_sites = list.iter().filter_map(|sc| site_plan(cfg, sc).map(|p| p.label)).collect::<Vec<_>>();
    for (label, window) in app.windows() {
        if label.starts_with("web-") && !active_sites.contains(&label) {
            page_put_away(app, &window);
            stop_watching_sign_in(&label);
            let _ = window.close();
            if let Ok(mut states) = WIDGET_STATE.lock() {
                if let Some(states) = states.as_mut() { states.remove(&label); }
            }
        }
    }
    crate::last_song::keep_only(|label| active_sites.iter().any(|l| l == label));
    crate::widget_bubble::sync(app, cfg);
    #[cfg(windows)]
    if let Some(n) = native_cat(app) {
        // a removed bubble's (or deleted widget's) animation and words stop at once
        n.keep_widget_sources(list.iter().filter(|s| !s.kind.is_empty()).map(|s| (s.kind.clone(), s.target.clone())).collect());
        n.set_shortcuts(list.iter().map(|s| bubble_look(app, s, true)).collect());
        n.set_menu_order(config::menu_order_ids(&cfg.menu_order, list));
        // (what's left on each list, for her menu bubbles: counted afresh for the new set)
        let app = app.clone();
        std::thread::spawn(move || reminders::check(&app));
    }
}

/// Light or dark, as chosen in Settings, on the bars over the sites' pages (the chat sees
/// its own settings change).
pub(crate) fn sync_theme(app: &AppHandle, cfg: &Config) {
    let js = format!("window.__lunaTheme && window.__lunaTheme({})", json!(cfg.theme));
    for (label, w) in app.webviews() {
        if label.ends_with("-bar") {
            crate::pages::wake(&w); // (asleep, it wouldn't hear)
            let _ = w.eval(&js);
        }
    }
}

/// Her bubbles as Settings shows them, looking as they do in her menu: for each active
/// (`yours`) and removed (`removed`) shortcut, its glyph (her line-style picture of it, a
/// PNG) or, until it has one, which of hers it shows ("globe", "open"). Removed sites use
/// only an icon already saved; nothing is fetched for them.
#[tauri::command]
pub(crate) async fn bubble_looks(app: AppHandle) -> serde_json::Value {
    // (icons are read and redrawn: not on the thread Luna's windows run on)
    tauri::async_runtime::spawn_blocking(move || looks(app)).await.unwrap_or_default()
}

fn looks(app: AppHandle) -> serde_json::Value {
    let cfg = lock(&app.state::<SharedAgent>().inner).cfg.clone();
    let look_for = |s: &config::Shortcut, fetch: bool| {
        // (a widget working with a website: Settings calls it a widget, not a shortcut)
        let music = site_plan(&cfg, s).is_some();
        #[cfg(windows)]
        {
            let look = bubble_look(&app, s, fetch);
            let icon = if matches!(look.icon, cat_native::Icon::Globe) { "globe" } else { "open" };
            let glyph = cat_native::glyph_of(&look).and_then(|(px, w, h)| png_data_url(&px, w, h));
            json!({ "icon": icon, "glyph": glyph, "music": music })
        }
        #[cfg(not(windows))]
        {
            let _ = fetch;
            let icon = if s.kind.is_empty() && matches!(resolve_shortcut(s), TargetKind::Web(_)) { "globe" } else { "open" };
            json!({ "icon": icon, "glyph": null, "music": music })
        }
    };
    let yours: Vec<_> = cfg.shortcuts.iter().map(|s| look_for(s, true)).collect();
    let removed: Vec<_> = cfg.archived_shortcuts.iter().map(|s| look_for(s, false)).collect();
    json!({ "yours": yours, "removed": removed })
}

/// A glyph (white marks on clear) as a picture the page can show.
#[cfg(windows)]
fn png_data_url(px: &[[u8; 4]], w: usize, h: usize) -> Option<String> {
    use base64::Engine;
    let mut out = vec![];
    {
        let mut e = png::Encoder::new(&mut out, w as u32, h as u32);
        e.set_color(png::ColorType::Rgba);
        e.set_depth(png::BitDepth::Eight);
        let flat: Vec<u8> = px.iter().flatten().copied().collect();
        e.write_header().ok()?.write_image_data(&flat).ok()?;
    }
    Some(format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(out)))
}

/// Fetch a site's own icon in the background (once per site while Luna runs), then redraw
/// her bubbles with it.
#[cfg(windows)]
fn fetch_icon_later(app: &AppHandle, url: &str) {
    static TRIED: Mutex<Vec<String>> = Mutex::new(Vec::new());
    let site = widgets::site_of(url);
    {
        let mut tried = TRIED.lock().unwrap_or_else(|e| e.into_inner());
        if tried.contains(&site) {
            return;
        }
        tried.push(site);
    }
    let (app, url) = (app.clone(), url.to_string());
    std::thread::spawn(move || {
        let (Some(png), Some(path)) = (widgets::fetch_site_icon(&url), widgets::icon_path(&url)) else { return };
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if std::fs::write(&path, png).is_ok() {
            let cfg = lock(&app.state::<SharedAgent>().inner).cfg.clone();
            sync_shortcuts(&app, &cfg);
        }
    });
}

/// Validate an App entry before Settings saves it.
#[tauri::command]
pub(crate) async fn find_app(input: String) -> R<String> {
    tauri::async_runtime::spawn_blocking(move || {
        widgets::find_app(&input).map(|p| p.to_string_lossy().into_owned())
            .ok_or_else(|| "I couldn't find that app. Check its Start menu name or enter the full path to its .exe or .lnk.".into())
    }).await.map_err(|e| e.to_string())?
}

/// Open a resolved shortcut, reporting failures through Luna without opening a panel.
pub(crate) fn open_shortcut(app: &AppHandle, sc: &config::Shortcut) {
    // a widget page made from a website or app opens where it came from
    if let Some(opens) = sc.opens.as_ref().filter(|o| !sc.kind.is_empty() && !o.trim().is_empty()) {
        let source = config::Shortcut { name: sc.name.clone(), target: opens.clone(), ..Default::default() };
        return open_shortcut(app, &source);
    }
    let t = sc.target.trim().trim_matches('"').to_string();
    let result = if !sc.kind.is_empty() {
        // a kind: its file, in whatever you open it with (there from the start, if need be)
        let path = std::path::Path::new(&t);
        if !path.exists() {
            let _ = kinds::keep(path, "");
        }
        util::open_with_windows(path)
    } else {
        match resolve_shortcut(sc) {
            TargetKind::App(exe) => {
                let mut c = std::process::Command::new(&exe);
                if let Some(dir) = exe.parent() {
                    c.current_dir(dir);
                }
                c.spawn().map(|_| ()).map_err(|e| e.to_string())
            }
            TargetKind::Installed(lnk) if lnk.is_file() => util::open_with_windows(lnk),
            TargetKind::Installed(_) => Err("The app shortcut no longer exists.".into()),
            TargetKind::Web(url) => open_link(url),
            _ => util::open_with_windows(&t),
        }
    };
    if result.is_err() {
        let slot = app.state::<NativeSlot>().0.clone();
        let name = if sc.name.is_empty() { t } else { sc.name.clone() };
        say(&slot, format!("I couldn't open {name}."), Duration::from_secs(4));
    }
}

/// A website widget's page: the size of the window it's shown in (logical px), and Luna's
/// Back bar across its top.
const PAGE_W: f64 = 420.0;
const PAGE_H: f64 = 620.0;
const PAGE_BAR: f64 = 44.0;

/// The last thing each site widget reported (title, what's playing), by window label.
static WIDGET_STATE: Mutex<Option<std::collections::HashMap<String, serde_json::Value>>> = Mutex::new(None);

pub(crate) fn shortcut_at(app: &AppHandle, k: usize) -> Option<config::Shortcut> {
    app.state::<SharedAgent>().inner.lock().ok().and_then(|g| g.cfg.shortcuts.get(k).cloned())
}

/// What a bubble's widget runs on the website it works with (see kinds.rs `site`).
pub(crate) struct SitePlan {
    label: String,
    /// Where its page window opens: the bubble's own address on that site, or its home.
    pub url: String,
    /// The site ("https://music.example.com"): the widget's script runs there only.
    pub origin: String,
    pub script: String,
}
impl SitePlan {
    #[cfg(windows)]
    pub(crate) fn label(&self) -> &str { &self.label }
}

/// A bubble's website plan: None unless its widget names a site, you allowed exactly that
/// site for it, and its script is in its own folder.
pub(crate) fn site_plan(cfg: &Config, sc: &config::Shortcut) -> Option<SitePlan> {
    if sc.kind.is_empty() {
        return None;
    }
    let kind = kinds::find(&sc.kind)?;
    if kinds::needs_newer(&kind).is_some() { return None; }
    let origin = kinds::site_home(&kind)?;
    if cfg.widget_sites.get(&sc.kind) != Some(&origin) {
        return None;
    }
    let script = kinds::site_script(&kind)?;
    let url = if site_matches(&sc.target, &origin) { sc.target.trim().to_string() } else { kind.site.as_ref()?.home.trim().to_string() };
    // No two packages (or two bubbles of one package) share an injected bridge.
    // A changed bridge also retires its old page on the next shortcut sync.
    use sha2::{Digest, Sha256};
    let mut hash = Sha256::new();
    for part in [&sc.kind, &sc.target, &url, &origin, &script] {
        hash.update((part.len() as u64).to_le_bytes());
        hash.update(part.as_bytes());
    }
    let digest: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
    let label = format!("web-{digest}");
    Some(SitePlan { label, url, origin, script })
}

pub(crate) fn is_youtube_music(origin: &str) -> bool {
    origin == "https://music.youtube.com"
}

#[test]
fn only_the_exact_music_origin_gets_the_early_startup_slot() {
    assert!(is_youtube_music("https://music.youtube.com"));
    assert!(!is_youtube_music("https://www.youtube.com"));
    assert!(!is_youtube_music("https://music.youtube.com.example.invalid"));
}

fn site_matches(input: &str, origin: &str) -> bool {
    tauri::Url::parse(input.trim()).is_ok_and(|u| {
        u.username().is_empty() && u.password().is_none() && u.origin().ascii_serialization() == origin
    })
}

/// Bubble `k` and, if its widget works with a website you allowed, that plan.
fn site_bubble(app: &AppHandle, k: usize) -> R<(config::Shortcut, Option<SitePlan>)> {
    let cfg = lock(&app.state::<SharedAgent>().inner).cfg.clone();
    let sc = cfg.shortcuts.get(k).cloned().ok_or("That bubble was removed.")?;
    let plan = site_plan(&cfg, &sc);
    Ok((sc, plan))
}

fn current_site_bubble(app: &AppHandle, index: usize, label: &str) -> R<(config::Shortcut, SitePlan)> {
    let (shortcut, plan) = site_bubble(app, index)?;
    let plan = plan.filter(|p| p.label == label)
        .ok_or("This website widget changed or is no longer allowed. Open it again.")?;
    Ok((shortcut, plan))
}

/// The site bubble whose page this is: its number and plan.
fn site_by_label(app: &AppHandle, label: &str) -> Option<(usize, SitePlan)> {
    let cfg = lock(&app.state::<SharedAgent>().inner).cfg.clone();
    cfg.shortcuts.iter().enumerate().find_map(|(k, s)| site_plan(&cfg, s)
        .filter(|p| p.label == label).map(|p| (k, p)))
}

/// What a site's page last said (on its own site). YouTube Music's last song, until it says something.
fn last_state(label: &str) -> Option<serde_json::Value> {
    WIDGET_STATE.lock().ok().and_then(|m| m.as_ref().and_then(|m| m.get(label).cloned()))
        .or_else(|| crate::last_song::before(label))
}

/// What a site's widget shows now: kept for its next opening, and told if it's open.
fn show_state(app: &AppHandle, label: &str, state: &serde_json::Value) {
    if let Ok(mut m) = WIDGET_STATE.lock() {
        m.get_or_insert_with(Default::default).insert(label.to_owned(), state.clone());
    }
    let _ = app.emit_to("chat", "widget-state", json!({ "label": label, "state": state }));
}

/// The kept song doesn't stand for a website that never brings it back.
fn song_has_to_come_back(app: &AppHandle, label: &str) {
    let (app, label) = (app.clone(), label.to_owned());
    std::thread::spawn(move || {
        std::thread::sleep(crate::last_song::COMES_BACK + Duration::from_millis(200));
        if let Some(state) = crate::last_song::give_up(&label) { show_state(&app, &label, &state); }
    });
}

/// The site's page last said that it plays something (also while it waits for the next bit).
pub(crate) fn says_it_plays(label: &str) -> bool {
    last_state(label).is_some_and(|s| s["media"]["playing"] == true)
}

fn stop_watching_sign_in(label: &str) {
    SIGNING_IN.lock().unwrap_or_else(|e| e.into_inner()).retain(|(l, _)| l != label);
}

/// The window a site widget's page runs in, made (hidden) the first time it's needed and
/// kept while Luna runs, so music keeps playing while the widget is tucked away.
/// Never call it on the main thread, and so not from a plain command: Windows can't make a page
/// while it's answering another one, and all of Luna's pages would stop there for good.
pub(crate) fn web_window(app: &AppHandle, plan: &SitePlan, name: &str) -> Result<tauri::Window, String> {
    let url = plan.url.as_str();
    let label = plan.label.clone();
    // (one at a time: her menu may be making the same one)
    static MAKING: Mutex<()> = Mutex::new(());
    let _making = MAKING.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(w) = app.get_window(&label) {
        return Ok(w);
    }
    let page: tauri::Url = url.parse().map_err(|_| "That address doesn't look right.".to_string())?;
    let win = tauri::window::WindowBuilder::new(app, &label)
        .title("Luna")
        .inner_size(PAGE_W, PAGE_H)
        .decorations(false)
        .shadow(true)
        .resizable(false)
        .skip_taskbar(true)
        .always_on_top(true)
        .visible(false)
        .focused(false)
        .build()
        .map_err(|e| e.to_string())?;
    let theme = lock(&app.state::<SharedAgent>().inner).cfg.theme.clone();
    let bar = format!("window.__LUNA_PAGE = {};", json!({ "label": label, "site": widgets::site_of(url), "name": name, "theme": theme }));
    let children = win.add_child(
        WebviewBuilder::new(format!("{label}-bar"), WebviewUrl::App("widgetbar.html".into()))
            .initialization_script(&bar)
            .focused(false) // (made out of sight: see `no_page_takes_the_keyboard_by_being_made`)
            .additional_browser_args(BROWSER_ARGS),
        tauri::LogicalPosition::new(0.0, 0.0),
        tauri::LogicalSize::new(PAGE_W, PAGE_BAR),
    )
    .and_then(|_| win.add_child(
        WebviewBuilder::new(label.clone(), WebviewUrl::External(page))
            .initialization_script(widgets::site_init(&label, &plan.origin, &plan.script))
            .focused(false)
            .additional_browser_args(BROWSER_ARGS),
        tauri::LogicalPosition::new(0.0, PAGE_BAR),
        tauri::LogicalSize::new(PAGE_W, PAGE_H - PAGE_BAR),
    ));
    // A partial window must not be reused as a working site on the next open.
    let page = match children {
        Ok(page) => page,
        Err(e) => {
            if let Err(cleanup) = win.destroy() {
                crate::util::log(&format!("Couldn't remove the incomplete site window: {cleanup}"));
            }
            return Err(e.to_string());
        }
    };
    #[cfg(windows)]
    site_page_escape(&page, app, &label);
    #[cfg(not(windows))]
    let _ = page;
    // softly rounded, with only a shadow like her other panels: no coloured outline
    // (Windows draws one in your accent colour around the window you're using)
    #[cfg(windows)]
    if let Ok(hwnd) = win.hwnd() {
        use windows_sys::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_WINDOW_CORNER_PREFERENCE};
        let round: u32 = 2; // DWMWCP_ROUND
        let no_border: u32 = 0xFFFF_FFFE; // DWMWA_COLOR_NONE
        unsafe {
            DwmSetWindowAttribute(hwnd.0 as _, DWMWA_WINDOW_CORNER_PREFERENCE as _, &round as *const u32 as *const _, 4);
            DwmSetWindowAttribute(hwnd.0 as _, DWMWA_BORDER_COLOR as _, &no_border as *const u32 as *const _, 4);
        }
    }
    // click anywhere else and the page tucks away (it keeps playing)
    let w2 = win.clone();
    win.on_window_event(move |e| {
        if let WindowEvent::Focused(false) = e {
            let w3 = w2.clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(150));
                if !w3.is_focused().unwrap_or(false) && w3.is_visible().unwrap_or(false) {
                    let _ = w3.hide();
                    page_put_away(w3.app_handle(), &w3);
                }
            });
        }
    });
    Ok(win)
}

/// The page went somewhere else (a sign-in you didn't finish, a link): back to the site,
/// so the widget's search, player and sign-in work again.
fn bring_page_home(app: &AppHandle, plan: &SitePlan) {
    let label = &plan.label;
    let Some(page) = app.get_window(label).and_then(|w| w.get_webview(label)) else { return };
    if let Ok(now) = page.url() {
        if !site_matches(now.as_str(), &plan.origin) {
            if let Ok(home) = plan.url.parse() {
                crate::pages::wake(&page);
                let _ = page.navigate(home);
            }
        }
    }
}

/// What a bubble says while its widget isn't installed. (YouTube Music was part of Luna up to
/// 0.1.14: a bubble from then lands here until its widget is added.)
fn not_installed(id: &str) -> String {
    if id == config::MUSIC_KIND {
        "YouTube Music is a separate widget now. Download it from github.com/tinkering-mosslax/Luna-widgets, then install it from Widget Library.".into()
    } else {
        "This widget isn't installed any more. You can add it again from Widget Library.".into()
    }
}

#[cfg(test)]
#[test]
fn an_old_music_bubble_says_where_its_widget_is() {
    assert!(not_installed(config::MUSIC_KIND).contains("Luna-widgets"));
    assert!(!not_installed("todo").contains("YouTube"));
}

/// What a widget shows: its name, what it is, and (for sites) what the page last reported.
#[tauri::command]
pub(crate) fn widget_info(app: AppHandle, index: usize) -> R<serde_json::Value> {
    let sc = shortcut_at(&app, index).ok_or("That bubble was removed.")?;
    let widget = widget_of(&sc);
    let mut v = json!({ "name": sc.name, "target": sc.target, "widget": widget, "features": sc.features, "opens": sc.opens, "workspace": sc.workspace });
    if let widgets::Widget::Kind { id, .. } = &widget {
        let kind = kinds::find(id).ok_or_else(|| not_installed(id))?;
        if let Some(why) = kinds::needs_newer_message(&kind) {
            return Err(why);
        }
        v["kindVersion"] = json!(kind.version);
        v["lunaVersion"] = json!(kinds::LUNA_VERSION);
        v["canPreload"] = json!(kind.preload);
        v["preload"] = json!(kind.preload && !sc.features.as_ref().is_some_and(|features| features.disable_preload));
        // (whether Luna shows notices left for it while it's closed: Windows only)
        v["desktopNotices"] = json!(cfg!(windows) && kind.desktop_notices);
        let chosen = sc.features.as_ref().map(|f| &f.options);
        v["options"] = json!(kinds::options(&kind).into_iter().map(|o| json!({
            "id": o.id, "label": o.label, "on": chosen.and_then(|c| c.get(&o.id)).copied().unwrap_or(o.default),
        })).collect::<Vec<_>>());
        v["fitContent"] = json!(kind.fit_content);
        v["connect"] = json!(kinds::connection(&kind));
        let private = kinds::uses_accounts(&kind);
        if private {
            // (its page exists only while you look at it)
            v["private"] = json!(true);
            v["preload"] = json!(false);
            v["canPreload"] = json!(false);
        }
        v["keepsFile"] = json!(!(private || kind.site.is_some() && kind.file.trim().is_empty()));
        // A widget that works with a website: whether you allowed it, and what its page
        // last reported (only once allowed: nothing of the site is open before).
        if let Some(origin) = kinds::site_home(&kind) {
            let cfg = lock(&app.state::<SharedAgent>().inner).cfg.clone();
            let plan = site_plan(&cfg, &sc);
            v["site"] = json!({ "host": origin.trim_start_matches("https://"), "allowed": plan.is_some() });
            if let Some(plan) = plan {
                let label = &plan.label;
                // its page isn't on show: make sure it's on its own site
                if !app.get_window(label).and_then(|w| w.is_visible().ok()).unwrap_or(false) {
                    bring_page_home(&app, &plan);
                }
                v["label"] = json!(label);
                v["state"] = last_state(label).unwrap_or(serde_json::Value::Null);
            }
        }
    }
    Ok(v)
}

/// Work a site widget's player: play, pause, next, prev, seek (s), volume (0..1); choose
/// what to play: suggest and search (`text`), pick (a result's number); or report (ask the
/// page for its state now).
#[tauri::command]
pub(crate) fn widget_act(app: AppHandle, index: usize, label: String, message: serde_json::Value) -> R<()> {
    let (sc, plan) = current_site_bubble(&app, index, &label)?;
    // An opaque message from the widget's page to its own script on its own site, small.
    let text = serde_json::to_string(&message).map_err(|e| e.to_string())?;
    if !message.is_object() || text.len() > 4096 {
        return Err("That message is too large.".into());
    }
    let label = &plan.label;
    // (Luna watches a sign-in the widget starts, to bring the widget back once it's done)
    if message.get("action").and_then(|a| a.as_str()) == Some("signin") {
        watch_sign_in(&app, label);
    }
    // (Play on the song kept from last time: it starts once the website has it)
    if let Some(play @ ("play" | "pause")) = message.get("action").and_then(|a| a.as_str()) {
        if is_youtube_music(&plan.origin) && crate::last_song::press(label, play == "play") {
            if let Some(state) = crate::last_song::before(label) { show_state(&app, label, &state); }
            if play == "play" { song_has_to_come_back(&app, label); }
        }
    }
    let script = format!("location.origin === {} && window.__luna?.receive?.({text})", json!(plan.origin));
    let tell = move |win: &tauri::Window, label: &str| -> R<()> {
        let Some(page) = win.get_webview(label) else { return Ok(()) };
        crate::pages::wake(&page);
        page.eval(script).map_err(|e| e.to_string())
    };
    // (there already, as nearly always: told at once, so what you do arrives in order)
    if let Some(win) = app.get_window(label) { return tell(&win, label); }
    // (just connected, or its widget changed)
    std::thread::spawn(move || {
        if let Err(e) = web_window(&app, &plan, &sc.name).and_then(|win| tell(&win, &plan.label)) {
            crate::util::log(&format!("A widget's website couldn't be opened: {e}"));
        }
    });
    Ok(())
}

/// A new window or page takes the keyboard unless told not to, even one you can't see. The panel
/// you had just opened would lose it, and close as if you had gone elsewhere.
#[cfg(test)]
#[test]
fn no_page_takes_the_keyboard_by_being_made() {
    let mut found = 0;
    for source in [include_str!("widget_host.rs"), include_str!("bubble.rs"), include_str!("approval.rs"),
        include_str!("widget_menu.rs"), include_str!("background.rs")] {
        for name in ["WindowBuilder::new(", "WebviewBuilder::new("] {
            for (at, _) in source.match_indices(name).filter(|(at, _)| !source[..*at].ends_with('"')) {
                let rest = &source[at..];
                let made = &rest[..[".build()", "LogicalPosition"].iter().filter_map(|end| rest.find(end)).min().unwrap()];
                assert!(made.contains(".focused(false)"), "{}", made.lines().next().unwrap());
                found += 1;
            }
        }
    }
    assert_eq!(found, 7, "her five windows, and a website's bar and page");
}

/// Nothing that runs on the main thread makes a website's window (see `web_window`).
#[cfg(test)]
#[test]
fn a_websites_window_is_never_made_on_the_main_thread() {
    let source = include_str!("widget_host.rs").replace("\r\n", "\n");
    let mut found = 0;
    for part in source.split("\n#[tauri::command").skip(1) {
        let body = part.split("\n}\n").next().unwrap_or("");
        let Some(at) = body.find("web_window(") else { continue };
        found += 1;
        let own_thread = part.starts_with("(async)") || body.contains("async fn ") || body[..at].contains("std::thread::spawn(");
        assert!(own_thread, "{}", body.lines().nth(1).unwrap_or(""));
    }
    assert_eq!(found, 3, "widget_act, widget_page and widget_sign_out");
}

/// Open one of your widgets from another of Luna's own pages, as choosing its bubble does.
#[tauri::command]
pub(crate) fn show_widget(app: AppHandle, kind: String, target: String) -> R<()> {
    let index = lock(&app.state::<SharedAgent>().inner).cfg.shortcuts.iter()
        .position(|s| s.kind == kind && s.target == target).ok_or("That bubble isn't on Luna.")?;
    open_bubble(&app, &format!("widget:{index}"))
}

/// Show a site widget's whole page, by Luna, in place of the widget.
#[tauri::command(async)]
pub(crate) fn widget_page(app: AppHandle, index: usize, label: String) -> R<()> {
    let (sc, plan) = current_site_bubble(&app, index, &label)?;
    let win = web_window(&app, &plan, &sc.name)?;
    if let Some((cx, cy, cw, ch, work, _)) = cat_geometry(&app) {
        let sys = util::system_scale();
        let (x, y, above) = util::bubble_spot((cx, cy, cw, ch), work, sys, PAGE_W * sys, PAGE_H * sys, None);
        // a little clear of her (the spot is for a bubble, whose tail reaches down to her)
        let gap = (8.0 * sys) as i32;
        let _ = win.set_position(Position::Physical(PhysicalPosition::new(x, if above { y - gap } else { y + gap })));
    }
    // (the widget has already tucked itself away: see `openPage` in chat.js)
    // Luna carries the page like her chat (drag her and it comes along), and stays put
    #[cfg(windows)]
    if let (Some(n), Ok(h), Ok(sz)) = (native_cat(&app), win.hwnd(), win.outer_size()) {
        n.attach_window(h.0 as isize, (sz.width as i32, sz.height as i32), (8.0 * util::system_scale()) as i32);
    }
    for page in win.webviews() { crate::pages::wake(&page); }
    sync_cat_chat_open(&app, true);
    let _ = win.show();
    PANELS.nudge();
    let _ = win.set_focus();
    if let Some(page) = win.get_webview(&plan.label) {
        let _ = page.set_focus();
    }
    Ok(())
}

/// A site's page went away: Luna no longer carries it, and she's free to wander again
/// (unless the chat has taken its place meanwhile: then that stays as it is).
pub(crate) fn page_put_away(app: &AppHandle, page: &tauri::Window) {
    #[cfg(windows)]
    if let (Some(n), Ok(h)) = (native_cat(app), page.hwnd()) {
        if n.attached() != h.0 as isize {
            return;
        }
        n.attach_bubble(0, (0, 0));
    }
    #[cfg(not(windows))]
    let _ = page;
    sync_cat_chat_open(app, false);
}

/// The toolbar's key listener cannot see keys in the separate site view. Handle Escape
/// on its controller, including on a sign-in origin, without injecting code there.
#[cfg(windows)]
fn site_page_escape(page: &tauri::Webview, app: &AppHandle, label: &str) {
    use webview2_com::{AcceleratorKeyPressedEventHandler, Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_KEY_EVENT_KIND, COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN,
        COREWEBVIEW2_PHYSICAL_KEY_STATUS,
    }};
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE;

    let (app, label) = (app.clone(), label.to_owned());
    let _ = page.with_webview(move |webview| {
        let handler = AcceleratorKeyPressedEventHandler::create(Box::new(move |_, args| {
            let Some(args) = args else { return Ok(()) };
            let mut key = 0;
            let mut kind = COREWEBVIEW2_KEY_EVENT_KIND::default();
            unsafe {
                args.VirtualKey(&mut key)?;
                args.KeyEventKind(&mut kind)?;
                if key != u32::from(VK_ESCAPE) || kind != COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN {
                    return Ok(());
                }
                let mut status = COREWEBVIEW2_PHYSICAL_KEY_STATUS::default();
                args.PhysicalKeyStatus(&mut status)?;
                args.SetHandled(true)?;
                if !status.WasKeyDown.as_bool() {
                    let (app, label) = (app.clone(), label.clone());
                    // WebView2 is still dispatching the key. No window or COM calls here.
                    tauri::async_runtime::spawn_blocking(move || {
                        let _ = widget_back(app, label);
                    });
                }
            }
            Ok(())
        }));
        let _ = unsafe { webview.controller().add_AcceleratorKeyPressed(&handler, &mut 0) };
    });
}

/// Back and Escape share the same return path, including cancellation before navigation.
#[tauri::command(async)]
pub(crate) fn widget_back(app: AppHandle, label: String) -> R<()> {
    stop_watching_sign_in(&label);
    if let Some(w) = app.get_window(&label) {
        let _ = w.hide();
        page_put_away(&app, &w);
    }
    match site_by_label(&app, &label) {
        Some((k, plan)) => {
            bring_page_home(&app, &plan);
            open_bubble(&app, &format!("widget:{k}"))
        }
        None => Ok(()),
    }
}

/// Sign-ins under way: the site's page label and consecutive signed-in reports.
static SIGNING_IN: Mutex<Vec<(String, u32)>> = Mutex::new(Vec::new());

/// You pressed Sign in: watch for it to finish (the page asks itself once a second; it
/// can't be relied on to say so by itself while Google's pages come and go).
fn watch_sign_in(app: &AppHandle, label: &str) {
    {
        let mut s = SIGNING_IN.lock().unwrap_or_else(|e| e.into_inner());
        s.retain(|(l, _)| l != label);
        s.push((label.to_string(), 0));
    }
    let (app, label) = (app.clone(), label.to_string());
    std::thread::spawn(move || {
        for _ in 0..900 {
            std::thread::sleep(Duration::from_secs(1));
            if !SIGNING_IN.lock().map(|s| s.iter().any(|(l, _)| *l == label)).unwrap_or(false) {
                return;
            }
            if let Some(page) = app.get_window(&label).and_then(|w| w.get_webview(&label)) {
                let _ = page.eval(ASK_FOR_REPORT);
            }
        }
        stop_watching_sign_in(&label);
    });
}

/// Unknown or signed-out reports break the streak. A canceled attempt is not watched.
fn sign_in_tick(watching: &mut Vec<(String, u32)>, label: &str, signed_out: Option<bool>) -> bool {
    let Some(entry) = watching.iter_mut().find(|(l, _)| l == label) else { return false };
    entry.1 = if signed_out == Some(false) { entry.1 + 1 } else { 0 };
    let done = entry.1 >= 3;
    if done {
        watching.retain(|(l, _)| l != label);
    }
    done
}

/// Three signed-in reports from the site: its page tucks away and the widget comes back.
fn sign_in_progress(app: &AppHandle, label: &str, signed_out: Option<bool>) {
    let done = sign_in_tick(&mut SIGNING_IN.lock().unwrap_or_else(|e| e.into_inner()), label, signed_out);
    if !done {
        return;
    }
    let Some(w) = app.get_window(label).filter(|w| w.is_visible().unwrap_or(false)) else { return };
    let _ = w.hide();
    page_put_away(app, &w);
    if let Some((k, _)) = site_by_label(app, label) {
        let _ = open_bubble(app, &format!("widget:{k}:signed-in"));
    }
}

/// What Luna asks a site widget's script for when she needs its state now: the one message
/// of hers it should answer (with `luna.report`), whatever else it understands.
const ASK_FOR_REPORT: &str = r#"window.__luna && window.__luna.receive({ "action": "report", "force": true })"#;

/// Older Music widgets inferred sign-in from a missing button, even on a loading page.
/// Treat that report as unknown everywhere, including the widget and the Accounts list.
fn normalize_site_sign_in(origin: &str, state: &mut serde_json::Value) {
    if is_youtube_music(origin) && state["signIn"] == false && state["signedIn"] != true {
        state["signIn"] = serde_json::Value::Null;
    }
}

/// A site's page reporting what it shows (from the widget's script: see `widgets::site_init`).
/// Only a site page window may report, and only for itself, whatever label it names.
#[tauri::command]
pub(crate) fn widget_state(app: AppHandle, webview: tauri::Webview, label: String, mut state: serde_json::Value) {
    if webview.label() != label || !label.starts_with("web-") {
        return;
    }
    if serde_json::to_string(&state).map_or(true, |s| s.len() > 64 * 1024) {
        return;
    }
    let Some((_, plan)) = site_by_label(&app, &label) else { return };
    if !webview.url().is_ok_and(|url| site_matches(url.as_str(), &plan.origin)) {
        return;
    }
    normalize_site_sign_in(&plan.origin, &mut state);
    let signed_out = state["signIn"].as_bool();
    if is_youtube_music(&plan.origin) {
        let heard = crate::last_song::heard(&label, state);
        if heard.first { song_has_to_come_back(&app, &label); }
        if heard.play { let _ = webview.eval(r#"window.__luna?.receive?.({ "action": "play" })"#); }
        state = heard.show;
    }
    show_state(&app, &label, &state);
    sign_in_progress(&app, &label, signed_out);
}

/// Sign out of this site's page without clearing the shared browser profile or deleting
/// cookies from a sign-in provider named by untrusted page data.
#[tauri::command]
pub(crate) async fn widget_sign_out(app: AppHandle, index: usize, label: String) -> R<()> {
    let (sc, plan) = current_site_bubble(&app, index, &label)?;
    let page = web_window(&app, &plan, &sc.name)?.get_webview(&label).ok_or("The page isn't open.")?;
    crate::pages::wake(&page);
    let home: tauri::Url = plan.url.parse().map_err(|_| "That address doesn't look right.".to_string())?;
    // cookies can only be read off the main thread (WebView2 would otherwise lock up)
    tauri::async_runtime::spawn_blocking(move || -> R<()> {
        for cookie in page.cookies_for_url(home.clone()).map_err(|e| e.to_string())? {
            page.delete_cookie(cookie).map_err(|e| e.to_string())?;
        }
        if let Ok(mut m) = WIDGET_STATE.lock() {
            if let Some(m) = m.as_mut() {
                m.remove(&label);
            }
        }
        crate::last_song::keep_only(|l| l != label);
        let _ = page.navigate(home.clone());
        // signed out? the site offers "Sign in" again within a few seconds
        for _ in 0..16 {
            std::thread::sleep(Duration::from_millis(500));
            let _ = page.eval(ASK_FOR_REPORT);
            let state = last_state(&label);
            if state.and_then(|s| s.get("signIn").and_then(|v| v.as_bool())) == Some(true) {
                return Ok(());
            }
        }
        Err("The website did not confirm sign-out. Open its full page to sign out there.".into())
    })
    .await
    .map_err(|e| e.to_string())?
}

/// A site's own icon (PNG), kept for its bubble in Luna's menu.
#[tauri::command]
pub(crate) fn widget_icon(app: AppHandle, webview: tauri::Webview, label: String, png: String) {
    if webview.label() != label || png.len() > 350_000 {
        return;
    }
    let Some((_, plan)) = site_by_label(&app, &label) else { return };
    if !webview.url().is_ok_and(|url| site_matches(url.as_str(), &plan.origin)) {
        return;
    }
    use base64::Engine;
    let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(png.as_bytes()) else { return };
    if bytes.len() > 256 * 1024 || !bytes.starts_with(b"\x89PNG") || !label.starts_with("web-") || !label[4..].chars().all(|c| c.is_ascii_hexdigit()) {
        return;
    }
    let Some(dir) = config::config_dir().map(|d| d.join("icons")) else { return };
    let path = dir.join(format!("{label}.png"));
    if path.is_file() {
        return;
    }
    let _ = std::fs::create_dir_all(&dir);
    if std::fs::write(&path, bytes).is_ok() {
        let cfg = lock(&app.state::<SharedAgent>().inner).cfg.clone();
        sync_shortcuts(&app, &cfg);
    }
}

// ---------- kinds of bubble ----------

/// The installed kinds available as widget starting points, with the ending of the file each
/// keeps; where bubbles keep their files unless you choose (`keepIn`); and the folder kinds
/// are in (where you, or an agent, make a new one).
#[tauri::command]
pub(crate) async fn list_kinds(app: AppHandle) -> serde_json::Value {
    tauri::async_runtime::spawn_blocking(move || installed_kinds(&app)).await.unwrap_or_default()
}

fn installed_kinds(app: &AppHandle) -> serde_json::Value {
    let cfg = lock(&app.state::<SharedAgent>().inner).cfg.clone();
    let kinds: Vec<serde_json::Value> = kinds::list()
        .into_iter()
        .filter(|k| !kind_package::private_revision(&k.id) ||
            cfg.shortcuts.iter().chain(&cfg.archived_shortcuts).any(|s| s.kind == k.id))
        .map(|k| {
            let version = kind_package::installed_version(&k.id).unwrap_or(0);
            let caps = kinds::capabilities(&k, kinds::has_animations(&k.id));
            // Whether its website last said you're signed in there (null: it hasn't said).
            let signed_in = cfg.shortcuts.iter().find(|s| s.kind == k.id).and_then(|s| site_plan(&cfg, s))
                .and_then(|p| last_state(&p.label)).and_then(|s| s.get("signIn")?.as_bool()).map(|out| !out);
            json!({ "id": k.id, "name": k.name, "about": k.about, "ext": kinds::extension(&k), "glyph": kind_glyph(&k.id), "version": version, "caps": caps, "signedIn": signed_in })
        })
        .collect();
    json!({ "kinds": kinds, "keepIn": kinds::keep_dir(), "folder": kinds::dir() })
}

/// A kind's picture in her line style, as shown on its bubble.
fn kind_glyph(id: &str) -> Option<String> {
    // (redrawn only when the file changes: this is asked for each time Settings opens)
    type Drawn = std::collections::HashMap<std::path::PathBuf, (u64, Option<String>)>;
    static DRAWN: Mutex<Option<Drawn>> = Mutex::new(None);
    let path = kinds::icon(id)?;
    let stamp = kinds::stamp(&path);
    let mut drawn = DRAWN.lock().unwrap_or_else(|e| e.into_inner());
    let drawn = drawn.get_or_insert_with(Default::default);
    if let Some((_, glyph)) = drawn.get(&path).filter(|(s, _)| *s == stamp) { return glyph.clone(); }
    let glyph = std::fs::read(&path).ok().and_then(|b| png_glyph(&b));
    drawn.insert(path, (stamp, glyph.clone()));
    glyph
}

/// A PNG in her line style, as a picture the page can show.
fn png_glyph(bytes: &[u8]) -> Option<String> {
    #[cfg(windows)]
    {
        cat_native::glyph_of_png(bytes).and_then(|(px, w, h)| png_data_url(&px, w, h))
    }
    #[cfg(not(windows))]
    {
        let _ = bytes;
        None
    }
}

/// Archive by identity, not the menu index (which may change while the popup is open).
#[cfg(windows)]
pub(crate) fn archive_widget(app: &AppHandle, widget: &config::Shortcut) -> R<()> {
    let agent = app.state::<SharedAgent>();
    let cfg = {
        let mut g = lock(&agent.inner);
        let mut cfg = g.cfg.clone();
        if !archive_matching(&mut cfg, widget) { return Ok(()); }
        config::persist(&cfg).map_err(|e| format!("Settings not saved: {e}"))?;
        g.cfg = cfg.clone();
        cfg
    };
    sync_shortcuts(app, &cfg);
    let _ = app.emit_to("chat", "settings-changed", get_settings(agent.clone()));
    agent.emit_status(&lock(&agent.inner));
    Ok(())
}

#[cfg(any(windows, test))]
fn archive_matching(cfg: &mut Config, widget: &config::Shortcut) -> bool {
    let Some(i) = cfg.shortcuts.iter().position(|s| s == widget) else { return false; };
    cfg.archived_shortcuts.push(cfg.shortcuts.remove(i));
    true
}

#[test]
fn native_archive_moves_only_the_exact_active_widget() {
    let widget = config::Shortcut { name: "List".into(), kind: "todo".into(), target: "List.md".into(), ..Default::default() };
    let other = config::Shortcut { target: "Other.md".into(), ..widget.clone() };
    let mut cfg = Config { shortcuts: vec![other.clone(), widget.clone()], menu_order: vec![widget.target.clone()], ..Default::default() };
    assert!(archive_matching(&mut cfg, &widget));
    assert!(!archive_matching(&mut cfg, &widget));
    assert_eq!(cfg.shortcuts, vec![other]);
    assert_eq!(cfg.archived_shortcuts, vec![widget.clone()]);
    assert_eq!(cfg.menu_order, vec![widget.target]);
}

// Non-package widgets own a Luna record, not their destination or WebView2 profile.
#[cfg(any(windows, test))]
fn delete_shortcut_matching(cfg: &mut Config, shortcut: &config::Shortcut) -> bool {
    if !shortcut.kind.is_empty() { return false; }
    let Some(index) = cfg.shortcuts.iter().position(|s| s == shortcut) else { return false; };
    cfg.shortcuts.remove(index);
    config::forget_removed_shortcut_state(cfg, &shortcut.target);
    true
}

#[cfg(windows)]
pub(crate) fn delete_shortcut(app: &AppHandle, shortcut: &config::Shortcut) -> R<()> {
    let agent = app.state::<SharedAgent>();
    let cfg = {
        let mut g = lock(&agent.inner);
        let mut cfg = g.cfg.clone();
        if !delete_shortcut_matching(&mut cfg, shortcut) {
            return Err("That bubble is no longer on Luna’s menu.".into());
        }
        config::persist(&cfg).map_err(|e| format!("Settings not saved: {e}"))?;
        forget_removed_bubbles(&g.cfg, &cfg);
        g.cfg = cfg.clone();
        cfg
    };
    agent.close_orphaned_chats();
    sync_shortcuts(app, &cfg);
    let _ = app.emit_to("chat", "settings-changed", get_settings(agent));
    Ok(())
}

#[test]
fn built_in_and_launch_card_lifecycle_uses_exact_identity_and_keeps_destinations() {
    let music = config::Shortcut { name: "Music".into(), target: "https://music.youtube.com/".into(), ..Default::default() };
    let launch = config::Shortcut { name: "Reference".into(), target: "https://example.test/".into(), launch_label: Some("Read".into()), ..Default::default() };
    let music_size = r#"["widget","web","https://music.youtube.com/"]"#.to_owned();
    let launch_size = r#"["widget","launchCard","https://example.test/"]"#.to_owned();
    let mut cfg = Config { shortcuts: vec![music.clone(), launch.clone()], menu_order: vec![music.target.clone(), launch.target.clone()], ..Default::default() };
    cfg.page_sizes.entry(music_size.clone()).or_default();
    cfg.page_sizes.entry(launch_size.clone()).or_default();
    cfg.page_sizes.entry("luna-settings".into()).or_default();
    assert!(archive_matching(&mut cfg, &music));
    assert!(cfg.page_sizes.contains_key(&music_size));
    assert!(!delete_shortcut_matching(&mut cfg, &music));
    cfg.shortcuts.push(cfg.archived_shortcuts.pop().unwrap());
    let stale = config::Shortcut { name: "Old Name".into(), ..music.clone() };
    assert!(!delete_shortcut_matching(&mut cfg, &stale));
    assert!(delete_shortcut_matching(&mut cfg, &music));
    assert_eq!(cfg.shortcuts, vec![launch.clone()]);
    assert_eq!(cfg.menu_order, vec![launch.target]);
    assert!(!cfg.page_sizes.contains_key(&music_size));
    assert!(cfg.page_sizes.contains_key(&launch_size) && cfg.page_sizes.contains_key("luna-settings"));
}

/// Bubbles gone for good (not archived) take the Luna-only state kept for them: a widget's
/// preferences and last error, the bubble's Customize folder, and a site's cached icon once
/// no other bubble shows that site. Never a bubble's file or destination, or a site's
/// sign-in. Every removal path calls this once, after the new settings are saved.
pub(crate) fn forget_removed_bubbles(before: &Config, after: &Config) {
    use std::collections::HashSet;
    let all = |c: &Config| c.shortcuts.iter().chain(&c.archived_shortcuts).cloned().collect::<Vec<_>>();
    let (before_all, after_all) = (all(before), all(after));
    let widgets = |list: &[config::Shortcut]| list.iter().filter(|s| !s.kind.is_empty())
        .map(|s| (s.kind.clone(), s.target.clone())).collect::<HashSet<_>>();
    let preferences = |list: &[config::Shortcut]| list.iter().filter(|s| !s.kind.is_empty())
        .map(|s| (s.preference_kind().to_owned(), s.target.clone())).collect::<HashSet<_>>();
    if let Some(root) = config::config_dir() {
        for (kind, target) in preferences(&before_all).difference(&preferences(&after_all)) {
            kinds::forget_preferences(&root, kind, target);
        }
    }
    let gone: Vec<(String, String)> = widgets(&before_all).difference(&widgets(&after_all)).cloned().collect();
    for (kind, target) in &gone {
        forget_error(kind, target);
    }
    if !gone.is_empty() { crate::accounts::widgets::forget(gone); }
    crate::widget_workspace::forget_removed(before, after);
    let icons = |list: &[config::Shortcut]| list.iter().filter(|s| s.kind.is_empty())
        .filter_map(|s| match resolve_shortcut(s) { TargetKind::Web(url) => widgets::icon_path(&url), _ => None })
        .collect::<HashSet<_>>();
    for icon in icons(&before_all).difference(&icons(&after_all)) {
        if std::fs::symlink_metadata(icon).is_ok_and(|m| m.is_file()) { let _ = std::fs::remove_file(icon); }
    }
}

#[test]
fn removing_a_bubble_forgets_only_its_own_luna_state() {
    let _env = crate::tests::env_lock();
    let root = std::env::temp_dir().join(format!("luna-forget-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let previous = std::env::var_os("XDG_CONFIG_HOME");
    std::env::set_var("XDG_CONFIG_HOME", &root);
    let profile = config::config_dir().unwrap();
    let site = |name: &str, url: &str| config::Shortcut { name: name.into(), target: url.into(), ..Default::default() };
    let (gone, archived, shared) = (site("Gone", "https://gone.test/"), site("Kept", "https://kept.test/"), site("Shared", "https://shared.test/a"));
    let twin = site("Twin", "https://shared.test/b");
    let list = config::Shortcut { name: "List".into(), kind: "todo".into(), target: root.join("List.md").to_string_lossy().into(), ..Default::default() };
    let before = Config { shortcuts: vec![gone.clone(), shared.clone(), twin.clone(), list.clone()], archived_shortcuts: vec![archived.clone()], ..Default::default() };
    for s in [&gone, &archived, &shared] {
        let icon = widgets::icon_path(&s.target).unwrap();
        std::fs::create_dir_all(icon.parent().unwrap()).unwrap();
        std::fs::write(icon, b"png").unwrap();
    }
    kinds::preferences(&profile, &list.kind, &list.target, Some("{}")).unwrap();
    let after = Config { shortcuts: vec![twin.clone()], archived_shortcuts: vec![archived.clone()], ..Default::default() };
    forget_removed_bubbles(&before, &after);
    assert!(!widgets::icon_path(&gone.target).unwrap().exists(), "a removed site's icon goes");
    assert!(widgets::icon_path(&archived.target).unwrap().exists(), "archiving keeps it");
    assert!(widgets::icon_path(&twin.target).unwrap().exists(), "another bubble on the same site keeps it");
    assert_eq!(kinds::preferences(&profile, &list.kind, &list.target, None).unwrap(), "", "a removed widget's preferences go");
    match previous { Some(v) => std::env::set_var("XDG_CONFIG_HOME", v), None => std::env::remove_var("XDG_CONFIG_HOME") }
    let _ = std::fs::remove_dir_all(root);
}

/// Commit the new settings before an irreversible shell effect. If recycling fails,
/// restore the previous settings. If that write also fails, memory must still agree
/// with the last successful commit and the caller must report the partial result.
enum PackageRemoval {
    Removed,
    Unchanged(String),
    SettingsOnly(String),
}

fn commit_package_removal(
    before: &Config,
    next: &Config,
    mut save: impl FnMut(&Config) -> R<()>,
    recycle: impl FnOnce() -> R<()>,
) -> PackageRemoval {
    if let Err(e) = save(next) {
        return PackageRemoval::Unchanged(format!("Settings not saved: {e}"));
    }
    if let Err(e) = recycle() {
        return match save(before) {
            Ok(()) => PackageRemoval::Unchanged(e),
            Err(restore) => PackageRemoval::SettingsOnly(format!(
                "The package could not be recycled ({e}), and its bubbles could not be restored ({restore}). Widget data was kept."
            )),
        };
    }
    PackageRemoval::Removed
}

/// Remove the installed package and its bubbles, without deleting the user's files.
#[tauri::command]
pub(crate) async fn delete_kind(app: AppHandle, id: String) -> R<Value> {
    delete_kind_matching(app, id, None).await
}

pub(crate) async fn delete_kind_matching(app: AppHandle, id: String, active: Option<config::Shortcut>) -> R<Value> {
    tauri::async_runtime::spawn_blocking(move || {
        let agent = app.state::<SharedAgent>();
        let (cfg, warning) = {
            let mut g = lock(&agent.inner);
            if active.as_ref().is_some_and(|s| s.kind != id || !g.cfg.shortcuts.contains(s)) {
                return Err("That widget is no longer on Luna’s menu.".into());
            }
            let all = || g.cfg.shortcuts.iter().chain(&g.cfg.archived_shortcuts);
            let package = kinds::prepare_delete(&id, all().filter(|s| !s.kind.is_empty()).map(|s| s.target.as_str()))?;
            let targets: Vec<_> = all().filter(|s| s.kind == id).map(|s| s.target.clone()).collect();
            let mut next = g.cfg.clone();
            next.shortcuts.retain(|s| s.kind != id);
            next.archived_shortcuts.retain(|s| s.kind != id);
            next.widget_grants.remove(&id);
            next.widget_sites.remove(&id);
            next.widget_background.retain(|k| *k != id);
            for target in &targets {
                config::forget_removed_shortcut_state(&mut next, target);
            }
            let warning = match commit_package_removal(&g.cfg, &next, config::persist, || package.recycle()) {
                PackageRemoval::Removed => {
                    forget_removed_bubbles(&g.cfg, &next);
                    None
                }
                PackageRemoval::Unchanged(e) => return Err(e),
                PackageRemoval::SettingsOnly(e) => {
                    crate::util::log(&e);
                    Some(e)
                }
            };
            g.cfg = next.clone();
            (next, warning)
        };
        agent.close_orphaned_chats();
        sync_shortcuts(&app, &cfg);
        let prefs = get_settings(agent);
        let _ = app.emit_to("chat", "settings-changed", &prefs);
        warning.map_or(Ok(prefs), Err)
    }).await.map_err(|e| e.to_string())?
}

#[test]
fn widget_removal_does_not_recycle_until_the_settings_commit_and_can_restore_them() {
    let before = Config {
        shortcuts: vec![config::Shortcut { kind: "test-widget".into(), ..Default::default() }],
        ..Default::default()
    };
    let next = Config::default();
    let result = commit_package_removal(&before, &next, |_| Err("forced save failure".into()), || {
        panic!("the package must survive a failed settings save");
    });
    assert!(matches!(result, PackageRemoval::Unchanged(e) if e.contains("forced save failure")));

    let saved = std::cell::Cell::new(1);
    let result = commit_package_removal(&before, &next, |cfg| {
        saved.set(cfg.shortcuts.len());
        Ok(())
    }, || {
        assert_eq!(saved.get(), 0, "settings commit before recycling");
        Err("recycle failed".into())
    });
    assert!(matches!(result, PackageRemoval::Unchanged(e) if e == "recycle failed"));
    assert_eq!(saved.get(), 1, "the failed recycle restores the prior settings");

    let result = commit_package_removal(&before, &next, |cfg| {
        if cfg.shortcuts.is_empty() { Ok(()) } else { Err("restore failed".into()) }
    }, || Err("recycle failed".into()));
    assert!(matches!(result, PackageRemoval::SettingsOnly(e)
        if e.contains("recycle failed") && e.contains("restore failed")));

    let result = commit_package_removal(&before, &next, |_| Ok(()), || Ok(()));
    assert!(matches!(result, PackageRemoval::Removed));
}

fn download_info(d: kind_package::Download) -> Value {
    let glyph = d.icon.as_deref().and_then(png_glyph);
    json!({ "file": d.path, "id": d.kind.id, "name": d.kind.name, "about": d.kind.about,
            "ext": kinds::extension(&d.kind), "version": d.version, "glyph": glyph, "fingerprint": d.fingerprint,
            "caps": kinds::capabilities(&d.kind, d.animations) })
}

/// Pick one downloaded widget to inspect before installation. Picking does not
/// install it; the install command rechecks the path and content fingerprint.
#[tauri::command]
pub(crate) async fn pick_widget_download(window: tauri::WebviewWindow) -> R<Option<Value>> {
    if window.label() != "chat" { return Err("Only Luna's Settings can choose a widget file.".into()); }
    #[cfg(windows)]
    {
        let dir = kind_package::downloads_dir().ok_or("Couldn't locate Downloads.")?;
        let picked = rfd::AsyncFileDialog::new().set_title("Install a widget from Downloads")
            .set_directory(dir).add_filter("Luna widget", &["lunawidget"]).pick_file().await;
        let Some(picked) = picked else { return Ok(None) };
        let path = picked.path().to_owned();
        tauri::async_runtime::spawn_blocking(move || {
            kind_package::download_at(path).map(download_info).map(Some)
                .ok_or_else(|| "Choose a valid .lunawidget file directly in Downloads.".to_string())
        }).await.map_err(|e| e.to_string())?
    }
    #[cfg(not(windows))]
    { Ok(None) }
}

/// Widget downloads waiting in Downloads, checked against installed widgets for updates.
/// The last look at Downloads. The Library looks about once a second, and unpacking every
/// file each time would be a lot of work to find nothing new.
type Listed = (Vec<(std::path::PathBuf, Option<std::time::SystemTime>, u64)>, Vec<Value>);
static DOWNLOADS: Mutex<Option<Listed>> = Mutex::new(None);

#[tauri::command]
pub(crate) async fn list_downloads() -> serde_json::Value {
    tauri::async_runtime::spawn_blocking(|| {
        let stamp = kind_package::downloads_stamp();
        let mut last = DOWNLOADS.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((_, list)) = last.as_ref().filter(|(s, _)| *s == stamp) { return list.clone(); }
        let list: Vec<Value> = kind_package::downloads().into_iter().map(download_info).collect();
        *last = Some((stamp, list.clone()));
        list
    })
    .await
    .map(serde_json::Value::from)
    .unwrap_or_default()
}

/// Install a widget download (only a `.lunawidget` straight in the Downloads folder): it
/// joins the other kinds and the download goes to the Recycle Bin. Returns the kind's id.
#[tauri::command]
pub(crate) async fn install_download(app: AppHandle, file: String, fingerprint: String) -> R<String> {
    tauri::async_runtime::spawn_blocking(move || {
        let path = std::path::PathBuf::from(file);
        if !kind_package::is_download(&path) {
            return Err("That isn't a widget download.".to_string());
        }
        // (installed or refused as changed: either way, look at the files afresh)
        *DOWNLOADS.lock().unwrap_or_else(|e| e.into_inner()) = None;
        let replaces = kind_package::download_at(path.clone())
            .and_then(|d| crate::accounts::widgets::before_update(&d.kind.id));
        let agent = app.state::<SharedAgent>();
        let mut g = lock(&agent.inner);
        let kept = g.cfg.shortcuts.iter().chain(&g.cfg.archived_shortcuts)
            .filter(|s| !s.kind.is_empty()).map(|s| s.target.as_str());
        let k = kind_package::install(&path, &fingerprint, kept)?;
        let hosts = kinds::network_hosts(&k);
        // an update never adds sites; ones it no longer asks for are let go
        if let Some(granted) = g.cfg.widget_grants.get_mut(&k.id) {
            granted.retain(|h| hosts.contains(h));
            if granted.is_empty() {
                g.cfg.widget_grants.remove(&k.id);
            }
        }
        // (nor starts a background page you didn't allow: a new one asks first)
        if kinds::background_page(&k).is_none() || (!hosts.is_empty() && !g.cfg.widget_grants.contains_key(&k.id)) {
            g.cfg.widget_background.retain(|id| *id != k.id);
        }
        // A replaced package must be allowed again before working on a signed-in website.
        g.cfg.widget_sites.remove(&k.id);
        config::save(&g.cfg);
        let cfg = g.cfg.clone();
        drop(g);
        if let Some(Err(e)) = replaces.map(|before| crate::accounts::widgets::updated(&k.id, &before)) {
            crate::util::log(&format!("An updated widget's account access couldn't be kept: {e}"));
        }
        sync_shortcuts(&app, &cfg);
        Ok(k.id)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Resolve the mounted kind's exact kept file; an index can move when another bubble is removed.
pub(crate) fn kept_file(app: &AppHandle, kind: &str, target: &str) -> R<(std::path::PathBuf, bool)> {
    let agent = app.state::<SharedAgent>();
    let g = lock(&agent.inner);
    if kind.is_empty() || !g.cfg.shortcuts.iter().any(|s| s.kind == kind && s.target == target) {
        return Err("That bubble was removed.".into());
    }
    drop(g);
    let manifest = kinds::find(kind).ok_or("That kind of bubble isn't there any more.")?;
    if let Some(why) = kinds::needs_newer_message(&manifest) {
        return Err(why);
    }
    Ok((target.into(), manifest.reminders == "checklist"))
}

/// A widget that uses your accounts can't leave any of it where something else may read it: files
/// and the log are open to agents, and what Luna says stays on the desktop after the widget closes.
pub(crate) fn may_leave_things(kind: &str) -> R<()> {
    if kinds::find(kind).is_some_and(|k| kinds::uses_accounts(&k)) { return Err("A widget that uses your accounts can't save anything or contact anyone by itself.".into()); }
    Ok(())
}

fn widget_data_file(app: &AppHandle, kind: &str, target: &str) -> R<(std::path::PathBuf, bool)> {
    let file = kept_file(app, kind, target)?;
    if kinds::find(kind).is_some_and(|k| k.site.is_some() && k.file.trim().is_empty()) {
        return Err("This website widget does not keep a file.".into());
    }
    Ok(file)
}

/// A kind's page reading its bubble's file.
#[tauri::command]
pub(crate) fn widget_read(window: tauri::Window, app: AppHandle, kind: String, target: String) -> R<kinds::Kept> {
    crate::background::check_shared_access(&window, &app, &kind, &target)?;
    let (path, checklist) = widget_data_file(&app, &kind, &target)?;
    if checklist {
        reminders::today(&path)
    } else {
        kinds::kept(&path)
    }
}

/// ...saving it (its new stamp).
#[tauri::command]
pub(crate) fn widget_write(window: tauri::Window, app: AppHandle, kind: String, target: String, text: String) -> R<u64> {
    crate::background::check_shared_access(&window, &app, &kind, &target)?;
    may_leave_things(&kind)?;
    let (path, checklist) = widget_data_file(&app, &kind, &target)?;
    let stamp = kinds::keep(&path, &text)?;
    // Only checklist writes change reminders; the periodic scan is unchanged.
    if checklist {
        std::thread::spawn(move || reminders::check(&app));
    }
    Ok(stamp)
}

/// An open kind's small, private preferences, independent of its kept file.
#[tauri::command]
pub(crate) fn widget_preferences(window: tauri::Window, app: AppHandle, kind: String, target: String, text: Option<String>) -> R<String> {
    crate::background::check_shared_access(&window, &app, &kind, &target)?;
    kept_file(&app, &kind, &target)?;
    if text.is_some() { may_leave_things(&kind)?; }
    let agent = app.state::<SharedAgent>();
    let g = lock(&agent.inner);
    let sc = g.cfg.shortcuts.iter().find(|s| s.kind == kind && s.target == target).ok_or("That bubble was removed.")?;
    let root = crate::config::config_dir().ok_or("Luna's profile is unavailable.")?;
    kinds::preferences(&root, sc.preference_kind(), &target, text.as_deref())
}

/// ...and whether it has changed elsewhere since (its stamp now).
#[tauri::command]
pub(crate) fn widget_stamp(app: AppHandle, kind: String, target: String) -> R<u64> {
    let (path, _) = widget_data_file(&app, &kind, &target)?;
    Ok(kinds::stamp(&path))
}

/// A kind's page asking Luna to hop (something worth a little celebration).
#[tauri::command]
pub(crate) fn widget_hop(app: AppHandle) {
    #[cfg(windows)]
    if let Some(n) = native_cat(&app) {
        n.hop();
    }
    #[cfg(not(windows))]
    let _ = app;
}

/// Allow the exact sites shown in an Add or widget card, or revoke them with an empty list.
#[tauri::command]
pub(crate) fn grant_widget(app: AppHandle, id: String, sites: Vec<String>, background: bool) -> R<Value> {
    let kind = kinds::find(&id).ok_or("That widget isn't installed.")?;
    if (background || !sites.is_empty()) && (sites != kinds::network_hosts(&kind) || kinds::needs_newer(&kind).is_some()
        || background != kinds::background_page(&kind).is_some()) {
        return Err("The widget's permissions changed. Review them again.".into());
    }
    let agent = app.state::<SharedAgent>();
    let cfg = {
        let mut g = lock(&agent.inner);
        if kind_package::private_revision(&id) && !g.cfg.shortcuts.iter().chain(&g.cfg.archived_shortcuts).any(|s| s.kind == id) {
            return Err("That widget revision is not active or archived.".into());
        }
        // a background page is allowed with any sites it may contact, and stops with them
        g.cfg.widget_background.retain(|k| *k != id);
        if background {
            g.cfg.widget_background.push(id.clone());
        }
        if sites.is_empty() {
            g.cfg.widget_grants.remove(&id);
        } else {
            g.cfg.widget_grants.insert(id, sites);
        }
        config::save(&g.cfg);
        g.cfg.clone()
    };
    crate::widget_bubble::sync(&app, &cfg);
    // (who minds its list's times may have changed)
    let check = app.clone();
    std::thread::spawn(move || reminders::check(&check));
    Ok(get_settings(agent))
}

/// Allow a widget to work with the website it names (`site`: exactly the one shown), signed
/// in as you, or stop it (None). Stopping closes its site window at once.
#[tauri::command]
pub(crate) fn grant_widget_site(app: AppHandle, id: String, site: Option<String>) -> R<Value> {
    let kind = kinds::find(&id).ok_or("That widget isn't installed.")?;
    let origin = kinds::site_home(&kind);
    if let Some(asked) = &site {
        if origin.as_deref().map(|o| o.trim_start_matches("https://")) != Some(asked.as_str()) || kinds::needs_newer(&kind).is_some() {
            return Err("The widget's permissions changed. Review them again.".into());
        }
    }
    let agent = app.state::<SharedAgent>();
    let cfg = {
        let mut g = lock(&agent.inner);
        if kind_package::private_revision(&id) && !g.cfg.shortcuts.iter().chain(&g.cfg.archived_shortcuts).any(|s| s.kind == id) {
            return Err("That widget revision is not active or archived.".into());
        }
        let mut next = g.cfg.clone();
        match (site, origin) {
            (Some(_), Some(origin)) => { next.widget_sites.insert(id, origin); }
            _ => { next.widget_sites.remove(&id); }
        }
        config::persist(&next).map_err(|e| format!("Settings not saved: {e}"))?;
        g.cfg = next.clone();
        next
    };
    sync_shortcuts(&app, &cfg);
    Ok(get_settings(agent))
}

/// A widget's page asking for something from one of its allowed sites (see widget_net.rs).
#[tauri::command]
pub(crate) async fn widget_fetch(app: AppHandle, kind: String, target: String, url: String) -> R<Value> {
    kept_file(&app, &kind, &target)?;
    let manifest = kinds::find(&kind).ok_or("That kind of bubble isn't there any more.")?;
    let granted = app.state::<SharedAgent>().inner.lock().ok().and_then(|g| g.cfg.widget_grants.get(&kind).cloned()).unwrap_or_default();
    // only what it asks for now and you allowed
    let allowed: Vec<String> = kinds::network_hosts(&manifest).into_iter().filter(|h| granted.contains(h)).collect();
    let k = kind.clone();
    let result = tauri::async_runtime::spawn_blocking(move || crate::widget_net::fetch(&k, &url, &allowed))
        .await.map_err(|e| e.to_string())?;
    if let Err(e) = &result {
        note_error(&app, &kind, &target, e);
    }
    result
}

/// The last thing that went wrong in each widget bubble (its page, or Luna on its behalf),
/// by kind and target, for its card in Settings. Kept while Luna runs, and in her log.
static WIDGET_ERRORS: std::sync::Mutex<Vec<(String, String, String, String)>> = std::sync::Mutex::new(Vec::new());

pub(crate) fn note_error(app: &AppHandle, kind: &str, target: &str, message: &str) {
    let message: String = message.chars().filter(|c| !c.is_control() || *c == ' ').take(300).collect();
    let at = chrono::Local::now().format("%H:%M").to_string();
    let mut errors = WIDGET_ERRORS.lock().unwrap_or_else(|e| e.into_inner());
    let same = errors.iter().any(|(k, t, m, _)| k == kind && t == target && *m == message);
    errors.retain(|(k, t, ..)| !(k == kind && t == target));
    errors.push((kind.into(), target.into(), message.clone(), at));
    if errors.len() > 64 {
        errors.remove(0);
    }
    drop(errors);
    // (the same error again and again is logged once)
    if !same {
        util::log(&format!("widget {kind}: {message}"));
    }
    // a card on show in Settings updates at once
    let _ = app.emit_to("chat", "widget-errors-changed", ());
}

/// A widget's page reporting an error (an uncaught exception, a failed request it chose to report).
#[tauri::command]
pub(crate) fn widget_error(window: tauri::Window, app: AppHandle, kind: String, target: String, message: String) -> R<()> {
    crate::background::check_shared_access(&window, &app, &kind, &target)?;
    kept_file(&app, &kind, &target)?;
    let message = if may_leave_things(&kind).is_ok() { message } else { "Something went wrong in this widget's page.".into() };
    note_error(&app, &kind, &target, &message);
    Ok(())
}

/// Each bubble's last error, for Settings: [{ kind, target, message, at }].
#[tauri::command]
pub(crate) fn widget_errors() -> Value {
    let errors = WIDGET_ERRORS.lock().unwrap_or_else(|e| e.into_inner());
    json!(errors.iter().map(|(k, t, m, a)| json!({ "kind": k, "target": t, "message": m, "at": a })).collect::<Vec<_>>())
}

/// Clear a bubble's last error (Settings: Clear).
#[tauri::command]
pub(crate) fn clear_widget_error(kind: String, target: String) {
    forget_error(&kind, &target);
}

/// A bubble deleted for good: its last error goes too.
pub(crate) fn forget_error(kind: &str, target: &str) {
    WIDGET_ERRORS.lock().unwrap_or_else(|e| e.into_inner()).retain(|(k, t, ..)| !(k == kind && t == target));
}

/// A kind's page asking Luna to play one of its own animations (`animations/<name>.png`
/// and `.json` in its folder), then say `text` if it gives any. Only for a bubble that
/// still exists; nothing from the page runs, and a missing or invalid strip is skipped.
#[tauri::command]
pub(crate) fn widget_animate(app: AppHandle, kind: String, target: String, name: String, text: String) -> R<bool> {
    kept_file(&app, &kind, &target)?;
    may_leave_things(&kind)?;
    let text: String = text.chars().filter(|c| !c.is_control()).take(120).collect::<String>().trim().to_owned();
    #[cfg(windows)]
    {
        let clip = crate::kind_animation::load(&kinds::dir(), &kind, &name);
        let played = clip.is_some();
        if !played && !name.is_empty() {
            note_error(&app, &kind, &target, &format!("The animation \"{name}\" is missing or doesn't follow the rules in the kinds guide."));
        }
        if played || !text.is_empty() {
            if let Some(n) = native_cat(&app) {
                n.say_widget_notice(text, std::time::Duration::from_millis(3500), clip, (kind, target));
            }
        }
        Ok(played)
    }
    #[cfg(not(windows))]
    {
        let _ = (name, text);
        Ok(false)
    }
}

/// Open what a widget points at the usual way (a program, a file, the folder itself).
#[tauri::command]
pub(crate) fn widget_launch(app: AppHandle, index: usize, scope: [String; 2]) {
    if let Some(sc) = shortcut_at(&app, index).filter(|sc| sc.kind == scope[0] && sc.target == scope[1]) {
        open_shortcut(&app, &sc);
    }
}

#[cfg(test)]
mod sign_in_tests {
    use super::{json, normalize_site_sign_in, sign_in_tick};

    #[test]
    fn only_confirmed_music_reports_count_toward_sign_in() {
        let site = "https://music.youtube.com";
        let mut legacy = json!({ "signIn": false });
        let mut guest = json!({ "signIn": true, "signedIn": false });
        let mut confirmed = json!({ "signIn": false, "signedIn": true });
        for report in [&mut legacy, &mut guest, &mut confirmed] {
            normalize_site_sign_in(site, report);
        }
        assert!(legacy["signIn"].is_null());
        assert_eq!(guest["signIn"], true);
        assert_eq!(confirmed["signIn"], false);
        let mut w = vec![("web-1".to_string(), 0)];
        let report = |w: &mut _, value: &serde_json::Value| sign_in_tick(w, "web-1", value["signIn"].as_bool());
        for value in [&confirmed, &confirmed, &legacy, &confirmed, &guest, &confirmed, &confirmed] {
            assert!(!report(&mut w, value));
        }
        assert!(report(&mut w, &confirmed));
        assert!(w.is_empty());
        // Back or Escape removes the watch before any reports from the returning page.
        assert!(!report(&mut w, &confirmed));
    }
}

#[cfg(test)]
mod site_tests {
    use super::*;

    fn install(root: &std::path::Path, id: &str, kind_json: &str, script: Option<&str>) {
        let dir = root.join(id);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("kind.json"), kind_json).unwrap();
        std::fs::write(dir.join("view.html"), "<p>page</p>").unwrap();
        if let Some(s) = script { std::fs::write(dir.join("bridge.js"), s).unwrap(); }
    }

    /// A widget's website: nothing runs there until you allow exactly that site, and only
    /// with the widget's own script, on that site, from its own folder.
    #[test]
    fn a_site_widget_runs_only_once_allowed_and_only_on_its_own_site() {
        let _env = crate::tests::env_lock();
        let root = std::env::temp_dir().join(format!("luna-site-kinds-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::env::set_var("LUNA_KINDS", &root);
        let manifest = r#"{"name":"Music","file":"","version":1,"site":{"home":"https://Music.Example.com/start","script":"bridge.js"}}"#;
        install(&root, "music", manifest, Some("window.__luna = { receive() {} };"));
        let sc = config::Shortcut { name: "Music".into(), kind: "music".into(), target: "https://music.example.com/library".into(), ..Default::default() };
        let mut cfg = Config::default();
        assert!(site_plan(&cfg, &sc).is_none(), "not allowed yet: nothing opens");
        cfg.widget_sites.insert("music".into(), "https://other.example.com".into());
        assert!(site_plan(&cfg, &sc).is_none(), "allowed for another site: still nothing");
        cfg.widget_sites.insert("music".into(), "https://music.example.com".into());
        let plan = site_plan(&cfg, &sc).expect("allowed");
        assert_eq!((plan.origin.as_str(), plan.url.as_str()), ("https://music.example.com", "https://music.example.com/library"));
        // a target off the site starts at the site's home instead
        for target in ["https://evil.example.net/", "https://music.example.com:9443/", "https://user@music.example.com/"] {
            let off = config::Shortcut { target: target.into(), ..sc.clone() };
            assert_eq!(site_plan(&cfg, &off).unwrap().url, "https://Music.Example.com/start");
        }
        install(&root, "another", manifest, Some("window.__luna = { receive() {} };"));
        cfg.widget_sites.insert("another".into(), plan.origin.clone());
        let another = config::Shortcut { kind: "another".into(), ..sc.clone() };
        assert_ne!(site_plan(&cfg, &another).unwrap().label, plan.label, "same site, different package");
        let second = config::Shortcut { target: "https://music.example.com/other".into(), ..sc.clone() };
        assert_ne!(site_plan(&cfg, &second).unwrap().label, plan.label, "same package, different bubble");
        install(&root, "music", manifest, Some("window.__luna = { receive() { return 2; } };"));
        assert_ne!(site_plan(&cfg, &sc).unwrap().label, plan.label, "new script retires the old bridge");
        // the injected script: guarded to its own origin, given only report and icon
        let init = widgets::site_init("web-1", &plan.origin, &plan.script);
        assert!(init.contains(r#"location.origin !== "https://music.example.com""#));
        assert!(init.contains("widget_state") && init.contains("widget_icon") && init.contains("window.__luna = { receive() {} };"));
        // a missing script, a non-https site, a port or a script outside the folder: none
        for bad in [
            r#"{"name":"M","file":"","version":1,"site":{"home":"http://music.example.com/","script":"bridge.js"}}"#,
            r#"{"name":"M","file":"","version":1,"site":{"home":"https://music.example.com:8443/","script":"bridge.js"}}"#,
            r#"{"name":"M","file":"","version":1,"site":{"home":"https://user@music.example.com/","script":"bridge.js"}}"#,
            r#"{"name":"M","file":"","version":1,"site":{"home":"https://music.example.com/","script":"../bridge.js"}}"#,
            r#"{"name":"M","file":"","version":1,"site":{"home":"https://music.example.com/","script":"bridge.txt"}}"#,
        ] {
            install(&root, "bad", bad, Some("x"));
            let k = kinds::find("bad").unwrap();
            assert!(kinds::site_home(&k).is_none(), "{bad}");
        }
        install(&root, "noscript", manifest, None);
        let k = kinds::find("noscript").unwrap();
        assert!(kinds::site_home(&k).is_some() && kinds::site_script(&k).is_none(), "the script must be there");
        // an oversized script isn't run
        install(&root, "huge", manifest, Some(&"x".repeat(kinds::MAX_SITE_SCRIPT as usize + 1)));
        assert!(kinds::site_script(&kinds::find("huge").unwrap()).is_none());
        // a widget without a site never gets a plan, whatever is allowed
        install(&root, "plain", r#"{"name":"P","file":"P.md","version":1}"#, None);
        cfg.widget_sites.insert("plain".into(), "https://music.example.com".into());
        assert!(site_plan(&cfg, &config::Shortcut { kind: "plain".into(), target: "P.md".into(), ..Default::default() }).is_none());
        std::env::remove_var("LUNA_KINDS");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A widget page may show pictures from the sites it lists and you allowed, no others.
    #[test]
    fn pictures_only_from_allowed_listed_sites() {
        let _env = crate::tests::env_lock();
        let root = std::env::temp_dir().join(format!("luna-policy-kinds-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::env::set_var("LUNA_KINDS", &root);
        install(&root, "art", r#"{"name":"A","file":"A.json","version":1,"network":["img.example.com","api.example.com"]}"#, None);
        assert_eq!(kinds::page_policy("art", &[]), None);
        let p = kinds::page_policy("art", &["img.example.com".into(), "not-listed.example.com".into()]).unwrap();
        assert!(p.contains("img-src 'self' data: https://img.example.com;"), "{p}");
        assert!(!p.contains("not-listed") && !p.contains("api.example.com") && p.contains("connect-src 'none'"));
        assert_eq!(kinds::page_policy("../art", &["img.example.com".into()]), None);
        std::env::remove_var("LUNA_KINDS");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn widget_options_are_valid_and_unique() {
        let k = kinds::Kind { options: vec![
            kinds::KindOption { id: "search".into(), label: "Search".into(), default: true },
            kinds::KindOption { id: "search".into(), label: "Again".into(), default: false },
            kinds::KindOption { id: "Bad Id".into(), label: "X".into(), default: false },
            kinds::KindOption { id: "blank".into(), label: "  ".into(), default: false },
        ], ..Default::default() };
        let o = kinds::options(&k);
        assert_eq!(o.len(), 1);
        assert_eq!((o[0].id.as_str(), o[0].default), ("search", true));
    }
}
