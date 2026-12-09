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
        return ShortcutBubble { icon: Icon::Open, picture: kinds::icon(&s.kind), ..Default::default() };
    }
    match resolve_shortcut(s) {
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
    }
}

/// Hand Luna the bubbles you added (and the apps whose icons to show on them). Only active
/// shortcuts reach her menu; a site window whose bubble is no longer active is closed and
/// its cached state dropped.
#[allow(unused_variables)]
pub(crate) fn sync_shortcuts(app: &AppHandle, cfg: &Config) {
    let list = &cfg.shortcuts;
    // the widget bubbles that still exist: a page kept warm for any other is dropped
    let kinds = list.iter().filter(|s| !s.kind.is_empty()).map(|s| json!({ "kind": s.kind, "target": s.target })).collect::<Vec<_>>();
    let _ = app.emit_to("chat", "widget-bubbles", kinds);
    let active_sites = list.iter().filter_map(|sc| match widget_of(sc) {
        widgets::Widget::Web { url } => Some(widgets::web_label(&url)),
        _ => None,
    }).collect::<Vec<_>>();
    for (label, window) in app.windows() {
        if label.starts_with("web-") && !active_sites.contains(&label) {
            let _ = window.close();
            if let Ok(mut states) = WIDGET_STATE.lock() {
                if let Some(states) = states.as_mut() { states.remove(&label); }
            }
        }
    }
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
            let _ = w.eval(&js);
        }
    }
}

/// Her bubbles as Settings shows them, looking as they do in her menu: for each active
/// (`yours`) and removed (`removed`) shortcut, its glyph (her line-style picture of it, a
/// PNG) or, until it has one, which of hers it shows ("globe", "open"). Removed sites use
/// only an icon already saved; nothing is fetched for them.
#[tauri::command]
pub(crate) fn bubble_looks(app: AppHandle) -> serde_json::Value {
    let cfg = lock(&app.state::<SharedAgent>().inner).cfg.clone();
    let look_for = |s: &config::Shortcut, fetch: bool| {
        #[cfg(windows)]
        {
            let look = bubble_look(&app, s, fetch);
            let icon = if matches!(look.icon, cat_native::Icon::Globe) { "globe" } else { "open" };
            let glyph = cat_native::glyph_of(&look).and_then(|(px, w, h)| png_data_url(&px, w, h));
            json!({ "icon": icon, "glyph": glyph })
        }
        #[cfg(not(windows))]
        {
            let _ = fetch;
            let icon = if s.kind.is_empty() && matches!(resolve_shortcut(s), TargetKind::Web(_)) { "globe" } else { "open" };
            json!({ "icon": icon, "glyph": null })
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
        let name = if sc.name.is_empty() { t.clone() } else { sc.name.clone() };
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

/// Bubble `k` and, if it's a site, its address (None: not a site).
fn site_bubble(app: &AppHandle, k: usize) -> R<(config::Shortcut, Option<String>)> {
    let sc = shortcut_at(app, k).ok_or("That bubble was removed.")?;
    let url = match widget_of(&sc) {
        widgets::Widget::Web { url } => Some(url),
        _ => None,
    };
    Ok((sc, url))
}

/// The site bubble whose page this is: its number and address.
fn site_by_label(app: &AppHandle, label: &str) -> Option<(usize, String)> {
    let shortcuts = app.state::<SharedAgent>().inner.lock().map(|g| g.cfg.shortcuts.clone()).unwrap_or_default();
    shortcuts.iter().enumerate().find_map(|(k, s)| match widget_of(s) {
        widgets::Widget::Web { url } if widgets::web_label(&url) == label => Some((k, url)),
        _ => None,
    })
}

/// What a site's page last said (on its own site).
fn last_state(label: &str) -> Option<serde_json::Value> {
    WIDGET_STATE.lock().ok().and_then(|m| m.as_ref().and_then(|m| m.get(label).cloned()))
}

fn stop_watching_sign_in(label: &str) {
    SIGNING_IN.lock().unwrap_or_else(|e| e.into_inner()).retain(|(l, _)| l != label);
}

/// The window a site widget's page runs in, made (hidden) the first time it's needed and
/// kept while Luna runs, so music keeps playing while the widget is tucked away.
pub(crate) fn web_window(app: &AppHandle, url: &str, name: &str) -> Result<tauri::Window, String> {
    let label = widgets::web_label(url);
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
        .build()
        .map_err(|e| e.to_string())?;
    let theme = lock(&app.state::<SharedAgent>().inner).cfg.theme.clone();
    let bar = format!("window.__LUNA_PAGE = {};", json!({ "label": label, "site": widgets::site_of(url), "name": name, "theme": theme }));
    win.add_child(
        WebviewBuilder::new(format!("{label}-bar"), WebviewUrl::App("widgetbar.html".into()))
            .initialization_script(&bar)
            .additional_browser_args(BROWSER_ARGS),
        tauri::LogicalPosition::new(0.0, 0.0),
        tauri::LogicalSize::new(PAGE_W, PAGE_BAR),
    )
    .map_err(|e| e.to_string())?;
    win.add_child(
        WebviewBuilder::new(label.clone(), WebviewUrl::External(page))
            .initialization_script(widgets::bridge_for(&label))
            .additional_browser_args(BROWSER_ARGS),
        tauri::LogicalPosition::new(0.0, PAGE_BAR),
        tauri::LogicalSize::new(PAGE_W, PAGE_H - PAGE_BAR),
    )
    .map_err(|e| e.to_string())?;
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
fn bring_page_home(app: &AppHandle, url: &str) {
    let label = widgets::web_label(url);
    let Some(page) = app.get_window(&label).and_then(|w| w.get_webview(&label)) else { return };
    if let Ok(now) = page.url() {
        if !widgets::same_site(now.as_str(), url) {
            if let Ok(home) = url.parse() {
                let _ = page.navigate(home);
            }
        }
    }
}

/// What a widget shows: its name, what it is, and (for sites) what the page last reported.
#[tauri::command]
pub(crate) fn widget_info(app: AppHandle, index: usize) -> R<serde_json::Value> {
    let sc = shortcut_at(&app, index).ok_or("That bubble was removed.")?;
    let widget = widget_of(&sc);
    let mut v = json!({ "name": sc.name, "target": sc.target, "widget": widget });
    if let widgets::Widget::Kind { id, .. } = &widget {
        let kind = kinds::find(id).ok_or("That kind of bubble isn't there any more.")?;
        if let Some(why) = kinds::needs_newer_message(&kind) {
            return Err(why);
        }
        v["kindVersion"] = json!(kind.version);
        v["lunaVersion"] = json!(kinds::LUNA_VERSION);
        v["preload"] = json!(kind.preload);
        // (whether Luna shows notices left for it while it's closed: Windows only)
        v["desktopNotices"] = json!(cfg!(windows) && kind.desktop_notices);
    }
    if let widgets::Widget::Web { url } = &widget {
        let label = widgets::web_label(url);
        // its page isn't on show: make sure it's on its own site
        if !app.get_window(&label).and_then(|w| w.is_visible().ok()).unwrap_or(false) {
            bring_page_home(&app, url);
        }
        let state = last_state(&label);
        v["label"] = json!(label);
        v["state"] = state.unwrap_or(serde_json::Value::Null);
        if sc.name.trim().is_empty() {
            v["name"] = json!(widgets::site_of(url));
        }
    }
    Ok(v)
}

/// Work a site widget's player: play, pause, next, prev, seek (s), volume (0..1); choose
/// what to play: suggest and search (`text`), pick (a result's number); or report (ask the
/// page for its state now).
#[tauri::command]
pub(crate) fn widget_act(app: AppHandle, index: usize, action: String, value: Option<f64>, text: Option<String>) -> R<()> {
    let (sc, Some(url)) = site_bubble(&app, index)? else { return Ok(()) };
    let win = web_window(&app, &url, &sc.name)?;
    let Some(page) = win.get_webview(&widgets::web_label(&url)) else { return Ok(()) };
    let js = match action.as_str() {
        "report" => "window.__luna && window.__luna.report(true)".to_string(),
        "search" | "suggest" => {
            let q = json!(text.unwrap_or_default().chars().take(200).collect::<String>());
            format!("window.__luna && window.__luna.{action}({q})")
        }
        "signin" => {
            watch_sign_in(&app, &widgets::web_label(&url));
            "window.__luna && window.__luna.signIn()".to_string()
        }
        "pick" => format!("window.__luna && window.__luna.pick({})", value.filter(|v| v.is_finite()).unwrap_or(0.0) as usize),
        "play" | "pause" | "next" | "prev" | "seek" | "volume" => {
            format!("window.__luna && window.__luna.act({}, {})", json!(action), value.filter(|v| v.is_finite()).unwrap_or(0.0))
        }
        _ => return Err("Unknown action".into()),
    };
    page.eval(&js).map_err(|e| e.to_string())
}

/// Show a site widget's whole page, by Luna, in place of the widget.
#[tauri::command]
pub(crate) fn widget_page(app: AppHandle, index: usize) -> R<()> {
    let (sc, Some(url)) = site_bubble(&app, index)? else { return Ok(()) };
    let win = web_window(&app, &url, &sc.name)?;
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
    sync_cat_chat_open(&app, true);
    let _ = win.show();
    let _ = win.set_focus();
    if let Some(page) = win.get_webview(&widgets::web_label(&url)) {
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

/// Back, from a site's page (its bar): the page tucks away and the widget comes back.
#[tauri::command]
pub(crate) fn widget_back(app: AppHandle, label: String) -> R<()> {
    if let Some(w) = app.get_window(&label) {
        let _ = w.hide();
        page_put_away(&app, &w);
    }
    // you came back without finishing: stop waiting for it
    stop_watching_sign_in(&label);
    match site_by_label(&app, &label) {
        Some((k, url)) => {
            bring_page_home(&app, &url);
            open_bubble(&app, &format!("widget:{k}"))
        }
        None => Ok(()),
    }
}

/// Sign-ins under way: the site's page label, and how many reports in a row (from its own
/// site) haven't offered "Sign in" any more.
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
                let _ = page.eval("window.__luna && window.__luna.report(true)");
            }
        }
        stop_watching_sign_in(&label);
    });
}

/// One report from a site being signed in to: true once it's gone three in a row without
/// offering "Sign in" (and then it's no longer being watched).
fn sign_in_tick(watching: &mut Vec<(String, u32)>, label: &str, signed_out: bool) -> bool {
    let Some(entry) = watching.iter_mut().find(|(l, _)| l == label) else { return false };
    entry.1 = if signed_out { 0 } else { entry.1 + 1 };
    let done = entry.1 >= 3;
    if done {
        watching.retain(|(l, _)| l != label);
    }
    done
}

/// Back on its own site, and three reports in a row without "Sign in": you're signed in.
/// The page closes and the widget comes back, saying so.
fn sign_in_progress(app: &AppHandle, label: &str, signed_out: bool) {
    let done = sign_in_tick(&mut SIGNING_IN.lock().unwrap_or_else(|e| e.into_inner()), label, signed_out);
    if !done {
        return;
    }
    if let Some(w) = app.get_window(label) {
        let _ = w.hide();
        page_put_away(app, &w);
    }
    if let Some((k, _)) = site_by_label(app, label) {
        let _ = open_bubble(app, &format!("widget:{k}:signed-in"));
    }
}

/// A site's page reporting what it shows and plays (from the bridge in `widgets`).
#[tauri::command]
pub(crate) fn widget_state(app: AppHandle, label: String, state: serde_json::Value) {
    // while the page is on another site (a sign-in), keep what its own site last said
    let home = site_by_label(&app, &label).map(|(_, url)| url);
    let site = state.get("site").and_then(|s| s.as_str()).unwrap_or("");
    if let Some(home) = &home {
        if !site.is_empty() && !widgets::same_site(&format!("https://{site}/"), home) {
            return;
        }
    }
    // remember where its sign-in goes, for signing out later
    if let (Some(host), Some(home)) = (state.get("signInHost").and_then(|h| h.as_str()).filter(|h| !h.is_empty()), &home) {
        if !widgets::same_site(&format!("https://{host}/"), home) {
            let agent = app.state::<SharedAgent>();
            let mut g = lock(&agent.inner);
            if g.cfg.sign_in_hosts.get(&label).map(String::as_str) != Some(host) {
                g.cfg.sign_in_hosts.insert(label.clone(), host.to_string());
                config::save(&g.cfg);
            }
        }
    }
    if let Ok(mut m) = WIDGET_STATE.lock() {
        m.get_or_insert_with(Default::default).insert(label.clone(), state.clone());
    }
    let _ = app.emit_to("chat", "widget-state", json!({ "label": label, "state": state }));
    // only the site's own address counts (not, say, a consent page on the same domain)
    let exact = home.as_deref().map(|h| site.trim_start_matches("www.") == widgets::site_of(h).trim_start_matches("www.")).unwrap_or(false);
    if exact {
        sign_in_progress(&app, &label, state.get("signIn").and_then(|v| v.as_bool()).unwrap_or(false));
    }
}

/// Sign out of a site widget: its sign-in cookies go (the site's own, and its sign-in
/// provider's), and the page reloads signed out. If the site still shows you signed in
/// after that, Luna's built-in browser forgets everything instead.
#[tauri::command]
pub(crate) async fn widget_sign_out(app: AppHandle, index: usize) -> R<()> {
    let (sc, Some(url)) = site_bubble(&app, index)? else { return Ok(()) };
    let label = widgets::web_label(&url);
    let provider = lock(&app.state::<SharedAgent>().inner).cfg.sign_in_hosts.get(&label).cloned();
    let page = web_window(&app, &url, &sc.name)?.get_webview(&label).ok_or("The page isn't open.")?;
    let home: tauri::Url = url.parse().map_err(|_| "That address doesn't look right.".to_string())?;
    // cookies can only be read off the main thread (WebView2 would otherwise lock up)
    tauri::async_runtime::spawn_blocking(move || -> R<()> {
        let mut domains = vec![widgets::site_tail(&url)];
        domains.extend(provider.map(|h| widgets::site_tail(&format!("https://{h}/"))));
        for c in page.cookies().map_err(|e| e.to_string())? {
            let d = c.domain().unwrap_or("").trim_start_matches('.').to_lowercase();
            if domains.iter().any(|t| d == *t || d.ends_with(&format!(".{t}"))) {
                let _ = page.delete_cookie(c);
            }
        }
        if let Ok(mut m) = WIDGET_STATE.lock() {
            if let Some(m) = m.as_mut() {
                m.remove(&label);
            }
        }
        let _ = page.navigate(home.clone());
        // signed out? the site offers "Sign in" again within a few seconds
        for _ in 0..16 {
            std::thread::sleep(Duration::from_millis(500));
            let _ = page.eval("window.__luna && window.__luna.report(true)");
            let state = last_state(&label);
            if state.and_then(|s| s.get("signIn").and_then(|v| v.as_bool())) == Some(true) {
                return Ok(());
            }
        }
        page.clear_all_browsing_data().map_err(|e| e.to_string())?;
        page.navigate(home).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

/// A site's own icon (PNG), kept for its bubble in Luna's menu.
#[tauri::command]
pub(crate) fn widget_icon(app: AppHandle, label: String, png: String) {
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

/// The kinds there are, for "Add a bubble" in Settings, with the ending of the file each
/// keeps; where bubbles keep their files unless you choose (`keepIn`); and the folder kinds
/// are in (where you, or an agent, make a new one).
#[tauri::command]
pub(crate) fn list_kinds() -> serde_json::Value {
    let kinds: Vec<serde_json::Value> = kinds::list()
        .into_iter()
        .map(|k| {
            let version = kind_package::installed_version(&k.id).unwrap_or(0);
            let caps = kinds::capabilities(&k, kinds::has_animations(&k.id));
            json!({ "id": k.id, "name": k.name, "about": k.about, "ext": kinds::extension(&k), "glyph": kind_glyph(&k.id), "version": version, "caps": caps })
        })
        .collect();
    json!({ "kinds": kinds, "keepIn": kinds::keep_dir(), "folder": kinds::dir() })
}

/// A kind's picture in her line style (as on its bubble), for the gallery in Settings.
fn kind_glyph(id: &str) -> Option<String> {
    png_glyph(&std::fs::read(kinds::icon(id)?).ok()?)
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

/// Recycle the installed widget first; only then forget its bubbles and update Luna's menu.
#[tauri::command]
pub(crate) async fn delete_kind(app: AppHandle, id: String) -> R<Value> {
    tauri::async_runtime::spawn_blocking(move || {
        let agent = app.state::<SharedAgent>();
        let cfg = {
            let mut g = lock(&agent.inner);
            let all = || g.cfg.shortcuts.iter().chain(&g.cfg.archived_shortcuts);
            kinds::delete(&id, all().filter(|s| !s.kind.is_empty()).map(|s| s.target.as_str()))?;
            let targets: std::collections::HashSet<_> = all()
                .filter(|s| s.kind == id).map(|s| s.target.clone()).collect();
            // its bubbles are gone for good: so are their preferences
            if let Some(root) = config::config_dir() {
                for target in &targets {
                    kinds::forget_preferences(&root, &id, target);
                }
            }
            for target in &targets {
                forget_error(&id, target);
            }
            g.cfg.shortcuts.retain(|s| s.kind != id);
            g.cfg.archived_shortcuts.retain(|s| s.kind != id);
            g.cfg.widget_grants.remove(&id);
            g.cfg.widget_background.retain(|k| *k != id);
            g.cfg.menu_order.retain(|key| !targets.contains(key));
            let prefix = format!("{id}@");
            g.cfg.seen_downloads.retain(|key| !key.starts_with(&prefix));
            config::save(&g.cfg);
            g.cfg.clone()
        };
        sync_shortcuts(&app, &cfg);
        Ok(get_settings(agent))
    }).await.map_err(|e| e.to_string())?
}

/// Widget downloads waiting in the Downloads folder, for **Add a bubble** (see
/// kind_package.rs): what each says about itself, its version, and its picture.
#[tauri::command]
pub(crate) async fn list_downloads() -> serde_json::Value {
    tauri::async_runtime::spawn_blocking(|| {
        kind_package::downloads()
            .into_iter()
            .map(|d| {
                let glyph = d.icon.as_deref().and_then(png_glyph);
                json!({ "file": d.path, "id": d.kind.id, "name": d.kind.name, "about": d.kind.about,
                        "ext": kinds::extension(&d.kind), "version": d.version, "glyph": glyph, "fingerprint": d.fingerprint,
                        "caps": kinds::capabilities(&d.kind, d.animations) })
            })
            .collect::<Vec<_>>()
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
        if kinds::background_page(&k).is_none() || !g.cfg.widget_grants.contains_key(&k.id) {
            g.cfg.widget_background.retain(|id| *id != k.id);
        }
        config::save(&g.cfg);
        Ok(k.id)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Move a widget download you don't want to the Recycle Bin (Settings: the gallery's ⋯).
#[tauri::command]
pub(crate) async fn discard_download(file: String, fingerprint: String) -> R<()> {
    tauri::async_runtime::spawn_blocking(move || {
        let path = std::path::PathBuf::from(file);
        if !kind_package::is_download(&path) {
            return Err("That isn't a widget download.".to_string());
        }
        kind_package::discard(&path, &fingerprint)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Resolve the mounted kind's exact kept file; an index can move when another bubble is removed.
fn kept_file(app: &AppHandle, kind: &str, target: &str) -> R<(std::path::PathBuf, bool)> {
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

/// A kind's page reading its bubble's file.
#[tauri::command]
pub(crate) fn widget_read(window: tauri::Window, app: AppHandle, kind: String, target: String) -> R<kinds::Kept> {
    crate::background::check_shared_access(&window, &app, &kind, &target)?;
    let (path, checklist) = kept_file(&app, &kind, &target)?;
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
    let (path, checklist) = kept_file(&app, &kind, &target)?;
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
    let root = crate::config::config_dir().ok_or("Luna's profile is unavailable.")?;
    kinds::preferences(&root, &kind, &target, text.as_deref())
}

/// ...and whether it has changed elsewhere since (its stamp now).
#[tauri::command]
pub(crate) fn widget_stamp(app: AppHandle, kind: String, target: String) -> R<u64> {
    let (path, _) = kept_file(&app, &kind, &target)?;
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
    if !sites.is_empty() && (sites != kinds::network_hosts(&kind) || kinds::needs_newer(&kind).is_some()
        || background != kinds::background_page(&kind).is_some()) {
        return Err("The widget's permissions changed. Review them again.".into());
    }
    let agent = app.state::<SharedAgent>();
    {
        let mut g = lock(&agent.inner);
        // a background page is allowed with the sites it may contact, and stops with them
        g.cfg.widget_background.retain(|k| *k != id);
        if sites.is_empty() {
            g.cfg.widget_grants.remove(&id);
        } else {
            if background {
                g.cfg.widget_background.push(id.clone());
            }
            g.cfg.widget_grants.insert(id, sites);
        }
        config::save(&g.cfg);
    }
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
pub(crate) fn widget_launch(app: AppHandle, index: usize) {
    if let Some(sc) = shortcut_at(&app, index) {
        open_shortcut(&app, &sc);
    }
}

#[cfg(test)]
mod sign_in_tests {
    use super::sign_in_tick;

    #[test]
    fn signed_in_only_after_the_site_stops_offering_sign_in_for_a_while() {
        let mut w = vec![("web-1".to_string(), 0)];
        // the page loads back on the site: not drawn yet, then "Sign in" still there
        assert!(!sign_in_tick(&mut w, "web-1", false));
        assert!(!sign_in_tick(&mut w, "web-1", true));
        // three in a row without it: done, and no longer watched
        assert!(!sign_in_tick(&mut w, "web-1", false));
        assert!(!sign_in_tick(&mut w, "web-1", false));
        assert!(sign_in_tick(&mut w, "web-1", false));
        assert!(w.is_empty());
        // a page nobody's signing in to is ignored
        assert!(!sign_in_tick(&mut w, "web-2", false));
    }
}
