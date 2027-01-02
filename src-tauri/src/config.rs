//! User settings, saved as JSON in %APPDATA%\luna\config.json.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Selection {
    /// Project folder selected in Luna.
    pub project: String,
    /// Worktree folder the agent runs in. Conversations are tied to this folder.
    pub worktree: String,
    /// "claude" or "pi".
    pub agent: String,
    /// Empty = new conversation. Claude and Codex: session id. Pi: session file path.
    pub conversation: String,
}

/// A saved entry in Open chats. Running agents and transcripts are not stored here.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SavedOpenChat {
    pub selection: Selection,
    pub title: String,
    #[serde(default)]
    pub unread: bool,
}

/// One of your own bubbles in Luna's menu: a link (an app, a folder or a website), or a
/// kind of bubble (a to-do list…: see kinds.rs).
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Shortcut {
    pub name: String,
    /// A link: a program (.exe), a folder, a file or a web address. A kind: the file it keeps.
    pub target: String,
    /// Empty for a link; otherwise the kind it is (its folder's name).
    pub kind: String,
    /// Present only when a website or app has its own editable launch card.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub launch_label: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub features: Option<WidgetFeatures>,
    /// Its Customize folder under `widget-workspaces` (see widget_workspace.rs), once made.
    /// Its chats live with the agents, by that folder, so it never moves.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workspace: Option<String>,
    /// A widget page made from a website or app keeps where it came from: its Open button
    /// and `luna.open()` open this instead of its saved file.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub opens: Option<String>,
    /// The preference namespace before this bubble switched to a private code revision.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preference_kind: Option<String>,
}

impl Shortcut {
    pub(crate) fn preference_kind(&self) -> &str {
        self.preference_kind.as_deref().unwrap_or(&self.kind)
    }
}

/// Luna-owned controls only. None preserves the behavior of existing profiles.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct WidgetFeatures {
    pub open_directly: Option<bool>,
    pub open_button_label: Option<String>,
    pub hide_destination: bool,
    pub hide_open: bool,
    /// Read once from older profiles (the built-in Music player's choices), then moved to
    /// the YouTube Music widget's own `options` (see `migrate_music`).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub hide_turntable: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub hide_search: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub hide_position: bool,
    pub disable_preload: bool,
    /// The widget's own on/off choices (kind.json `options`), by id; missing: its default.
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub options: std::collections::BTreeMap<String, bool>,
    /// A launch card's own text, shown above its open button.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// You can add up to this many bubbles of your own (eight in all with Chat and Settings).
/// The one place this is decided: Luna's menu and Settings both go by it.
pub const MAX_SHORTCUTS: usize = 6;

/// Each widget has one bubble (on Luna, or taken off her and faded). A change that would
/// give one a second is refused, saying why. Settings from before this rule that already
/// hold two keep them, but never gain another.
pub fn second_widget_bubble(before: &Config, after: &Config) -> Option<String> {
    let count = |c: &Config, kind: &str| c.shortcuts.iter().chain(&c.archived_shortcuts).filter(|s| s.kind == kind).count();
    after.shortcuts.iter().chain(&after.archived_shortcuts)
        .filter(|s| !s.kind.is_empty())
        .find(|s| {
            let n = count(after, &s.kind);
            n > 1 && n > count(before, &s.kind)
        })
        .map(|s| format!("{} already has its bubble. Each widget has one.", if s.name.is_empty() { &s.kind } else { &s.name }))
}

/// An agent you add yourself (Codex, Gemini CLI, OpenCode, Aider…). Most speak ACP, the
/// Agent Client Protocol: `command args` starts it, and it brings its own commands,
/// settings and conversations. A tool that doesn't takes one message at a time: `{prompt}`
/// in its args is replaced by your message.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct CustomAgent {
    pub id: String,
    pub name: String,
    pub command: String,
    pub args: String,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct Config {
    /// "ask" | "acceptEdits" | "bypass"
    pub claude_permission_mode: String,
    /// What you chose with each agent's own settings commands (/model, /thinking, /mode…),
    /// by agent ("pi", "claude", "custom:…") and setting, so it sticks next time too.
    pub agent_options: std::collections::BTreeMap<String, std::collections::BTreeMap<String, String>>,
    /// Shut the agent down after this many idle minutes (0 = keep running).
    pub idle_minutes: u64,
    /// Let the cat walk around the screen.
    pub wander: bool,
    /// Recognize a pointer circle to call Luna (opt-in).
    pub mouse_summon: bool,
    pub summon_hotkey: String,
    /// Keep the cat on the bottom edge of the screen instead of anywhere.
    pub stay_on_floor: bool,
    /// Walking speed multiplier (0.5 – 2).
    pub speed: f64,
    /// Cat size multiplier (0.75 – 1.5).
    pub cat_scale: f64,
    /// Light or dark: "light", "dark", or "system" (as Windows is set).
    pub theme: String,
    /// The chat's size, as you dragged it (logical px; 0 = its own size).
    pub chat_width: f64,
    pub chat_height: f64,
    /// The New Widget draft's own size after a manual drag (logical px; 0 = compact default).
    pub widget_draft_width: f64,
    pub widget_draft_height: f64,
    /// Page geometry by host-owned page and stable widget identity, never row index.
    pub page_sizes: std::collections::BTreeMap<String, [f64; 2]>,
    /// A site's player's own size, once you've sized it (0: as big as the player).
    pub player_width: f64,
    pub player_height: f64,
    /// Project folders added by hand.
    pub extra_projects: Vec<String>,
    /// Folders removed from Luna, even if they still have saved chats.
    pub hidden_projects: Vec<String>,
    pub open_chats: Vec<SavedOpenChat>,
    /// Automatic build card destinations by registered worktree. This does not grant build access.
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub build_chats: std::collections::BTreeMap<String, Selection>,
    /// Optional full paths to the agent programs.
    pub claude_path: String,
    pub pi_path: String,
    /// Agents you've added yourself.
    pub custom_agents: Vec<CustomAgent>,
    /// Your own bubbles in Luna's menu (up to MAX_SHORTCUTS).
    pub shortcuts: Vec<Shortcut>,
    /// Removed shortcuts, kept for restoration. Never loaded as desktop widgets.
    pub archived_shortcuts: Vec<Shortcut>,
    /// The sites you allowed each installed widget to contact, by widget id (see kinds.rs
    /// `network`). A widget can reach only sites it asks for and you allowed.
    pub widget_grants: std::collections::BTreeMap<String, Vec<String>>,
    /// The website each installed widget may work with signed in as you, by widget id
    /// (see kinds.rs `site`): its origin, once you allowed it. Nothing runs there without.
    pub widget_sites: std::collections::BTreeMap<String, String>,
    /// Do not convert ordinary Music links created after the built-in player was removed.
    pub music_package_migrated: bool,
    /// Widgets you allowed to keep their background page running while Luna runs (see
    /// background.rs), by id. Allowed with their sites; revoking those stops it too.
    pub widget_background: Vec<String>,
    /// The order of the bubbles in her menu, left to right, as you arranged them:
    /// "chat", "settings", or one of yours by its target.
    pub menu_order: Vec<String>,
    /// Retained for older Luna versions. The current host does not clear cookies at a
    /// sign-in provider named in a page report.
    pub sign_in_hosts: std::collections::BTreeMap<String, String>,
    /// Remember the last choice so you can just open and type.
    pub last: Selection,
    /// Last cat position (physical pixels).
    pub cat_x: Option<i32>,
    pub cat_y: Option<i32>,
    /// Set once Luna has turned on "Start with Windows" for the first time. After that
    /// the user's own choice is respected.
    pub autostart_initialized: bool,
    /// Luna may hop onto the top of the window you're using.
    pub perch: bool,
    /// Greetings ("Good morning!"), and little reactions.
    pub talk_greetings: bool,
    /// "Claude finished!", "Pi needs your OK".
    pub talk_agent: bool,
    /// Stretch / water / late-night nudges (at most one per 45 minutes).
    pub talk_wellbeing: bool,
    /// The newest version she has told you about (so she says it once).
    pub update_told: String,
    /// Settings this version doesn't know (written by a newer Luna): kept as they are, so
    /// running an older version never throws them away.
    #[serde(flatten)]
    pub unknown: Unknown,
    /// Native Pi/Claude integrations the user connected. None marks a legacy profile.
    #[serde(default)]
    pub connected_builtins: Option<Vec<String>>,
}

impl CustomAgent {
    /// It speaks ACP (no `{prompt}`: it isn't run once per message).
    pub fn acp(&self) -> bool {
        !self.args.contains("{prompt}")
    }
}

impl Config {
    /// Dark (Some(true)) or light by your choice in Settings; None: as Windows is set.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub fn dark(&self) -> Option<bool> {
        match self.theme.as_str() {
            "dark" => Some(true),
            "light" => Some(false),
            _ => None,
        }
    }

    /// What an agent is called everywhere: in the chat, in what Luna says, on her hover lines.
    pub fn builtin_connected(&self, id: &str) -> bool {
        self.connected_builtins.as_ref().is_some_and(|agents| agents.iter().any(|agent| agent == id))
    }

    pub(crate) fn ensure_agent_connected(&self, id: &str) -> Result<(), String> {
        if id.is_empty() || (matches!(id, "pi" | "claude") &&
            self.connected_builtins.is_some() && !self.builtin_connected(id)) {
            return Err("Connect an agent in Chat first.".into());
        }
        Ok(())
    }

    pub fn agent_name(&self, id: &str) -> String {
        match id {
            "pi" => "Pi".into(),
            "claude" => "Claude Code".into(),
            other => {
                let own = other.strip_prefix("custom:").unwrap_or(other);
                self.custom_agents.iter().find(|c| c.id == own).map(|c| c.name.clone()).unwrap_or_default()
            }
        }
    }
    /// What Luna calls it when she talks, like the chat's "Ask Claude".
    pub fn options(&self, agent: &str) -> std::collections::BTreeMap<String, String> {
        self.agent_options.get(agent).cloned().unwrap_or_default()
    }

    pub fn spoken_name(&self, id: &str) -> String {
        if id == "claude" {
            "Claude".into()
        } else {
            self.agent_name(id)
        }
    }
}

impl Default for Config {
    fn default() -> Self {
        Config {
            claude_permission_mode: "ask".into(),
            agent_options: Default::default(),
            idle_minutes: 5,
            wander: true,
            stay_on_floor: true,
            speed: 1.0,
            cat_scale: 1.0,
            mouse_summon: false,
            summon_hotkey: "Ctrl+Alt+L".into(),
            theme: "system".into(),
            chat_width: 0.0,
            chat_height: 0.0,
            widget_draft_width: 0.0,
            widget_draft_height: 0.0,
            page_sizes: Default::default(),
            player_width: 0.0,
            player_height: 0.0,
            extra_projects: vec![],
            hidden_projects: vec![],
            open_chats: vec![],
            build_chats: Default::default(),
            claude_path: String::new(),
            pi_path: String::new(),
            custom_agents: vec![],
            shortcuts: vec![],
            archived_shortcuts: vec![],
            widget_grants: Default::default(),
            widget_sites: Default::default(),
            music_package_migrated: false,
            widget_background: vec![],
            menu_order: vec![],
            sign_in_hosts: Default::default(),
            last: Selection::default(),
            cat_x: None,
            cat_y: None,
            autostart_initialized: false,
            perch: true,
            talk_greetings: true,
            talk_agent: true,
            talk_wellbeing: true,
            connected_builtins: None,
            update_told: String::new(),
            unknown: Default::default(),
        }
    }
}

/// Luna's own folder (%APPDATA%\luna): her settings, log and what she keeps.
pub fn config_dir() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("LUNA_ISOLATED_PROFILE").map(PathBuf::from).filter(|p| p.is_absolute()) {
        return Some(dir);
    }
    Some(dirs::config_dir().unwrap_or_else(crate::util::home_dir).join("luna"))
}

fn config_path() -> PathBuf {
    config_dir().unwrap_or_default().join("config.json")
}

/// Forget a removed bubble's place in the menu and its saved size (Luna-only settings),
/// never its target or site profile. Files and folders go in `forget_removed_bubbles`.
pub(crate) fn forget_removed_shortcut_state(cfg: &mut Config, target: &str) {
    if cfg.shortcuts.iter().chain(&cfg.archived_shortcuts).any(|s| s.target == target) { return; }
    cfg.menu_order.retain(|key| key != target);
    cfg.page_sizes.retain(|key, _| !page_size_key(key).is_some_and(|saved_target| saved_target == target));
}

/// A widget's one saved page size is keyed `["widget", kind, target]` (see `useSize` in
/// chat.js); Luna's Settings is `luna-settings`. Returns the widget's target.
fn page_size_key(key: &str) -> Option<String> {
    serde_json::from_str::<[String; 3]>(key).ok().filter(|[page, ..]| page == "widget").map(|[.., target]| target)
}

/// Sizes this version reads; earlier previews' per-panel sizes are let go.
fn current_page_size(key: &str) -> bool {
    key == "luna-settings" || page_size_key(key).is_some()
}

/// The menu's order as item numbers (0 Chat, 1 Settings, 2.. your bubbles).
#[cfg_attr(not(windows), allow(dead_code))]
pub fn menu_order_ids(saved: &[String], shortcuts: &[Shortcut]) -> Vec<usize> {
    saved
        .iter()
        .filter_map(|k| match k.as_str() {
            "chat" => Some(0),
            "orca" => None, // legacy built-in key
            "settings" => Some(1),
            t => shortcuts.iter().position(|s| s.target == t).map(|i| i + 2),
        })
        .collect()
}

/// ...and back, to save.
pub fn menu_order_keys(order: &[usize], shortcuts: &[Shortcut]) -> Vec<String> {
    order
        .iter()
        .filter_map(|&i| match i {
            0 => Some("chat".to_string()),
            1 => Some("settings".to_string()),
            k => shortcuts.get(k - 2).map(|s| s.target.clone()),
        })
        .collect()
}

/// Settings from a newer Luna, kept as they are; retired ones are let go.
#[derive(Serialize, Clone, Debug, Default, PartialEq)]
pub struct Unknown(pub serde_json::Map<String, serde_json::Value>);

/// Settings no version reads any more: dropped rather than carried forward.
const RETIRED: &[&str] = &["hiddenBubbles", "piDefaultApplied", "seenDownloads", "widgetEditAgents"];

impl<'de> Deserialize<'de> for Unknown {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let mut map = serde_json::Map::deserialize(d)?;
        map.retain(|k, _| !RETIRED.contains(&k.as_str()));
        Ok(Unknown(map))
    }
}

/// The last settings that were saved whole (restored if `config.json` is ever damaged).
fn backup_path() -> PathBuf {
    config_dir().unwrap_or_default().join("config.backup.json")
}

/// What happened to damaged settings at startup, to tell you once (see `lib.rs`).
pub static RECOVERY: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// Settings that can't be read are never silently replaced: put them aside (with the
/// time in the name), then use the last good copy, or start fresh if there's none.
fn recover(path: &Path, backup: &Path) -> Option<Config> {
    let metadata = path.symlink_metadata().ok()?;
    if !metadata.is_file() && !metadata.file_type().is_symlink() { return None; }
    let stamp = chrono::Local::now().format("%Y-%m-%d-%H%M%S");
    let aside = (1..).map(|n| path.with_file_name(if n == 1 { format!("config.damaged-{stamp}.json") } else { format!("config.damaged-{stamp}-{n}.json") }))
        .find(|p| !p.exists())?;
    let preserved = std::fs::rename(path, &aside).is_ok();
    let name = aside.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let restored = std::fs::read_to_string(backup).ok().and_then(|s| serde_json::from_str::<Config>(&s).ok());
    let note = if !preserved {
        "My settings file could not be read or moved. I left it alone; changes won't be saved until the file is fixed or moved.".into()
    } else if restored.is_some() {
        format!("My settings file was damaged, so I'm using the last good copy. The damaged one is saved as {name}.")
    } else {
        format!("My settings file was damaged and there was no good copy, so I started fresh. The damaged one is saved as {name}.")
    };
    crate::util::log(&note);
    *RECOVERY.lock().unwrap_or_else(|e| e.into_inner()) = Some(note);
    let c = restored.unwrap_or_default();
    if preserved { save(&c); }
    Some(c)
}

// Legacy profiles had implicit presets. Keep only integrations with evidence of
// use/configuration. An explicit empty list must never reconnect an agent on load.
fn migrate_agent_connections(c: &mut Config) -> bool {
    if c.connected_builtins.is_some() { return false; }
    let used = |id: &str| {
        (c.last.agent == id && !c.last.conversation.is_empty()) ||
            c.open_chats.iter().any(|chat| chat.selection.agent == id && !chat.selection.conversation.is_empty()) ||
            !c.options(id).is_empty() ||
            if id == "pi" { !c.pi_path.is_empty() } else { !c.claude_path.is_empty() }
    };
    c.connected_builtins = Some(["pi", "claude"].into_iter().filter(|id| used(id)).map(str::to_owned).collect());
    if matches!(c.last.agent.as_str(), "pi" | "claude") && !c.builtin_connected(&c.last.agent) {
        c.last.agent.clear();
    }
    true
}

#[test]
fn agent_opt_in_migration_keeps_used_agents_not_implicit_defaults() {
    let mut c = Config::default();
    c.last.agent = "pi".into(); // implicit old default, with no conversation
    c.claude_path = "Claude.exe".into();
    assert!(migrate_agent_connections(&mut c));
    assert!(c.last.agent.is_empty());
    assert!(!c.builtin_connected("pi"));
    assert!(c.builtin_connected("claude"));
    assert!(c.ensure_agent_connected("pi").is_err());
    assert!(c.ensure_agent_connected("claude").is_ok());
    c.connected_builtins = Some(vec![]);
    assert!(!migrate_agent_connections(&mut c));
    assert!(!c.builtin_connected("claude"));
}

/// YouTube Music was a player built into Luna; it is now a widget of its own
/// (`youtube-music`, installed like any other). A bubble that was the built-in player
/// becomes one of that widget: same target (its address), workspace, chats and size,
/// with its player choices moved to the widget's options. Nothing is allowed for the
/// widget here: installing it asks, as for any widget.
pub(crate) const MUSIC_KIND: &str = "youtube-music";
fn migrate_music(c: &mut Config) -> bool {
    if c.music_package_migrated { return false; }
    c.music_package_migrated = true;
    let is_music = |s: &Shortcut| s.kind.is_empty() && crate::widgets::is_youtube_music(s);
    let mut moved: Vec<String> = Vec::new();
    for s in c.shortcuts.iter_mut().chain(c.archived_shortcuts.iter_mut()).filter(|s| is_music(s)) {
        s.kind = MUSIC_KIND.into();
        s.launch_label = None;
        if let Some(f) = s.features.as_mut() {
            for (old, id) in [(f.hide_search, "search"), (f.hide_turntable, "turntable"), (f.hide_position, "position")] {
                if old { f.options.insert(id.into(), false); }
            }
            (f.hide_search, f.hide_turntable, f.hide_position) = (false, false, false);
        }
        moved.push(s.target.clone());
    }
    for target in &moved {
        let widget = serde_json::json!(["widget", MUSIC_KIND, target]).to_string();
        for page in ["widget", "edit"] {
            let old = serde_json::json!([page, "web", target]).to_string();
            if let Some(size) = c.page_sizes.remove(&old) {
                c.page_sizes.entry(widget.clone()).or_insert(size);
            }
        }
        if c.player_width > 0.0 && c.player_height > 0.0 {
            c.page_sizes.entry(widget).or_insert([c.player_width, c.player_height]);
        }
    }
    true
}

pub fn load() -> Config {
    let read = |p: PathBuf| std::fs::read_to_string(p).ok().and_then(|s| serde_json::from_str::<Config>(&s).ok());
    // settings from older versions, brought up to date
    let migrate = |mut c: Config| {
        let overflow = if c.shortcuts.len() > MAX_SHORTCUTS {
            c.shortcuts.split_off(MAX_SHORTCUTS)
        } else {
            Vec::new()
        };
        let mut updated = !overflow.is_empty();
        c.archived_shortcuts.extend(overflow);
        // The presets once ran one message at a time; now they talk ACP, which brings each
        // tool's own commands, settings and conversations into the chat
        for a in c.custom_agents.iter_mut() {
            let acp = match (a.command.trim(), a.args.trim()) {
                ("codex", args) if args.starts_with("exec") && args.ends_with("{prompt}") => Some(("codex-acp", "")),
                ("gemini", "-p {prompt}") => Some(("gemini", "--acp")),
                ("opencode", "run {prompt}") => Some(("opencode", "acp")),
                _ => None,
            };
            if let Some((command, args)) = acp {
                (a.command, a.args) = (command.into(), args.into());
                updated = true;
            }
        }
        updated |= migrate_agent_connections(&mut c);
        updated |= migrate_music(&mut c);
        let sizes = c.page_sizes.len();
        c.page_sizes.retain(|key, _| current_page_size(key));
        updated |= c.page_sizes.len() != sizes;
        if updated { save(&c); }
        c
    };
    if let Some(c) = read(config_path()) {
        return migrate(c);
    }
    if config_path().symlink_metadata().is_ok() {
        if let Some(c) = recover(&config_path(), &backup_path()) {
            return migrate(c);
        }
    } else if let Some(c) = read(backup_path()) {
        save(&c);
        return migrate(c);
    }
    // Coming from the earlier "Purrca" build: carry the settings over once.
    let old = config_path().parent().and_then(|d| d.parent()).map(|d| d.join("purrca").join("config.json"));
    if let Some(mut c) = old.and_then(read) {
        c.cat_x = None; // the new cat is a different size; start in the corner
        c.cat_y = None;
        save(&c);
        return migrate(c);
    }
    Config { connected_builtins: Some(vec![]), music_package_migrated: true, ..Config::default() }
}

pub fn save(cfg: &Config) {
    if let Err(e) = persist(cfg) {
        crate::util::log(&format!("Settings not saved: {e}"));
    }
}

/// Commit the primary settings file before callers publish a new in-memory config.
pub(crate) fn persist(cfg: &Config) -> Result<(), String> {
    persist_at(cfg, &config_path(), &backup_path())
}

fn persist_at(cfg: &Config, path: &Path, backup: &Path) -> Result<(), String> {
    // Never overwrite settings we could not parse and put aside.
    if path.symlink_metadata().is_ok() && std::fs::read_to_string(path).ok()
        .and_then(|s| serde_json::from_str::<Config>(&s).ok()).is_none() {
        return Err("The existing file cannot be read as Luna settings.".into());
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let text = serde_json::to_string_pretty(cfg).map_err(|e| e.to_string())?;
    crate::util::write_atomic(path, text.as_bytes()).map_err(|e| e.to_string())?;
    // The settings commit remains the compatibility source until the registry
    // takes ownership of writes; an old Luna can still load the same profile.
    if let Some(dir) = path.parent() {
        if let Err(e) = write_widget_registry(cfg, dir) {
            crate::util::log(&format!("Widget registry not refreshed: {e}"));
        }
    }
    // The primary has committed. A backup error must not roll back memory alone.
    if let Err(e) = crate::util::write_atomic(backup, text.as_bytes()) {
        crate::util::log(&format!("Settings backup not saved: {e}"));
    }
    Ok(())
}

pub(crate) fn refresh_widget_registry(cfg: &Config) {
    if let Some(dir) = config_dir() {
        if let Err(e) = write_widget_registry(cfg, &dir) {
            crate::util::log(&format!("Widget registry not refreshed: {e}"));
        }
    }
}

fn write_widget_registry(cfg: &Config, dir: &Path) -> Result<(), String> {
    // Project the committed active/archive records, keyed by kind and the exact
    // saved target. Never infer a widget's identity from its display name.
    let project = |items: &[Shortcut]| items.iter().filter_map(|s| {
        use crate::widgets::Widget;
        let kind = match crate::widgets::widget_of(s) {
            Widget::Kind { .. } => s.kind.as_str(),
            Widget::LaunchCard { .. } => "launch-card",
            _ => return None,
        };
        Some(serde_json::json!({ "kind": kind, "name": s.name, "target": s.target }))
    }).collect::<Vec<_>>();
    let registry = serde_json::json!({
        "version": 1,
        "active": project(&cfg.shortcuts),
        "archived": project(&cfg.archived_shortcuts),
    });
    let bytes = serde_json::to_vec_pretty(&registry).map_err(|e| e.to_string())?;
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let path = dir.join("widgets.json");
    if std::fs::read(&path).ok().as_deref() == Some(&bytes) { return Ok(()); }
    crate::util::write_atomic(&path, &bytes).map_err(|e| e.to_string())
}

#[test]
fn widget_registry_projects_built_ins_and_archive_without_collecting_shortcuts() {
    let dir = std::env::temp_dir().join(format!("luna-widget-registry-{}", std::process::id()));
    let mut cfg = Config::default();
    cfg.shortcuts.push(Shortcut { name: "Website".into(), target: "https://example.test".into(), ..Default::default() });
    cfg.archived_shortcuts.push(Shortcut { name: "Tasks".into(), kind: "todo".into(), target: "Tasks.md".into(), ..Default::default() });
    cfg.shortcuts.push(Shortcut { name: "My Music".into(), kind: MUSIC_KIND.into(), target: "https://music.youtube.com/library".into(), ..Default::default() });
    cfg.shortcuts.push(Shortcut { name: "Reference".into(), target: "https://example.test/book".into(), launch_label: Some("Read".into()), ..Default::default() });
    let before = cfg.shortcuts.clone();
    write_widget_registry(&cfg, &dir).unwrap();
    assert_eq!(cfg.shortcuts, before);
    let path = dir.join("widgets.json");
    let read = || serde_json::from_slice::<serde_json::Value>(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(read()["active"][0]["kind"], "youtube-music");
    assert_eq!(read()["active"][0]["target"], "https://music.youtube.com/library");
    assert_eq!(read()["active"][1]["kind"], "launch-card");
    assert_eq!(read()["active"].as_array().unwrap().len(), 2);
    assert_eq!(read()["archived"][0]["target"], "Tasks.md");
    cfg.shortcuts.push(cfg.archived_shortcuts.pop().unwrap());
    write_widget_registry(&cfg, &dir).unwrap();
    assert_eq!(read()["archived"], serde_json::json!([]));
    assert_eq!(read()["active"][2]["kind"], "todo");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn widget_draft_size_defaults_and_round_trips_separately() {
    let mut config: Config = serde_json::from_value(serde_json::json!({
        "chatWidth": 380.0, "chatHeight": 450.0, "playerWidth": 520.0
    })).unwrap();
    assert_eq!((config.widget_draft_width, config.widget_draft_height), (0.0, 0.0));
    config.widget_draft_width = 400.0;
    config.widget_draft_height = 214.0;
    let saved = serde_json::to_value(&config).unwrap();
    assert_eq!(saved["widgetDraftWidth"], serde_json::json!(400.0));
    assert_eq!(saved["widgetDraftHeight"], serde_json::json!(214.0));
    let reopened: Config = serde_json::from_value(saved).unwrap();
    assert_eq!((reopened.widget_draft_width, reopened.widget_draft_height), (400.0, 214.0));
    assert_eq!((reopened.chat_width, reopened.chat_height, reopened.player_width), (380.0, 450.0, 520.0));
}

#[cfg(test)]
#[test]
fn rejected_primary_save_leaves_existing_files_alone() {
    let dir = std::env::temp_dir().join(format!("luna-rejected-save-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let primary = dir.join("config.json");
    let backup = dir.join("config.backup.json");
    std::fs::write(&primary, "damaged").unwrap();
    std::fs::write(&backup, "previous backup").unwrap();
    assert!(persist_at(&Config::default(), &primary, &backup).is_err());
    assert_eq!(std::fs::read_to_string(&primary).unwrap(), "damaged");
    assert_eq!(std::fs::read_to_string(&backup).unwrap(), "previous backup");
    std::fs::remove_dir_all(dir).unwrap();
}

// ---------- Start with Windows ----------
//
// HKCU\...\Run\Luna holds the command. Task Manager's "Startup apps" can switch it off
// separately, in HKCU\...\Explorer\StartupApproved\Run\Luna (first byte odd = disabled).

#[cfg(windows)]
const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
#[cfg(windows)]
const APPROVED_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
#[cfg(windows)]
const RUN_VALUE: &str = "Luna";

#[cfg(windows)]
fn run_value_exists() -> bool {
    use winreg::enums::HKEY_CURRENT_USER;
    use winreg::RegKey;
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(RUN_KEY)
        .and_then(|k| k.get_value::<String, _>(RUN_VALUE))
        .is_ok()
}

#[cfg(windows)]
fn disabled_in_task_manager() -> bool {
    use winreg::enums::HKEY_CURRENT_USER;
    use winreg::RegKey;
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(APPROVED_KEY)
        .and_then(|k| k.get_raw_value(RUN_VALUE))
        .map(|v| v.bytes.first().map(|b| b % 2 == 1).unwrap_or(false))
        .unwrap_or(false)
}

#[cfg(windows)]
fn write_run_value() -> Result<(), String> {
    use winreg::enums::HKEY_CURRENT_USER;
    use winreg::RegKey;
    let (key, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(RUN_KEY).map_err(|e| e.to_string())?;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    // (started by Windows, not by you: she greets you instead of opening her chat)
    key.set_value(RUN_VALUE, &format!("\"{}\" --autostart", exe.display())).map_err(|e| e.to_string())
}

/// The app used to be called Purrca; drop its start-up entry so only Luna starts.
#[cfg(windows)]
fn remove_old_purrca_entry() {
    use winreg::enums::{HKEY_CURRENT_USER, KEY_SET_VALUE};
    use winreg::RegKey;
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    for key in [RUN_KEY, APPROVED_KEY] {
        if let Ok(k) = hkcu.open_subkey_with_flags(key, KEY_SET_VALUE) {
            let _ = k.delete_value("Purrca");
        }
    }
}

// Luna starts at sign-in through a Task Scheduler task that runs "at log on". Windows
// holds the ordinary Run-key start-up apps back for a while after you sign in; a logon
// task starts straight away. If the task can't be made, the Run key is the fallback.

#[cfg(windows)]
mod logon_task {
    use crate::util::hide_console;
    use std::path::Path;
    use std::process::Command;

    const NAME: &str = "Luna";

    fn schtasks(args: &[&str]) -> Result<String, String> {
        let mut c = Command::new("schtasks");
        c.args(args);
        hide_console(&mut c);
        let out = c.output().map_err(|e| e.to_string())?;
        if out.status.success() {
            Ok(String::from_utf8_lossy(&out.stdout).to_string())
        } else {
            Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
        }
    }

    /// The program the task starts, if there is a task.
    pub fn command() -> Option<String> {
        let xml = schtasks(&["/Query", "/TN", NAME, "/XML"]).ok()?;
        let a = xml.find("<Command>")? + "<Command>".len();
        let b = xml[a..].find("</Command>")? + a;
        Some(xml[a..b].trim_matches('"').replace("&amp;", "&"))
    }

    pub fn create(exe: &Path) -> Result<(), String> {
        let user = format!("{}\\{}", std::env::var("USERDOMAIN").unwrap_or_default(), std::env::var("USERNAME").unwrap_or_default());
        let xml = super::logon_task_xml(&user, &exe.display().to_string());
        // schtasks wants the file in UTF-16 with a byte-order mark
        let path = std::env::temp_dir().join(format!("luna-task-{}.xml", std::process::id()));
        let mut bytes = vec![0xFF, 0xFE];
        for u in xml.encode_utf16() {
            bytes.extend_from_slice(&u.to_le_bytes());
        }
        std::fs::write(&path, bytes).map_err(|e| e.to_string())?;
        let r = schtasks(&["/Create", "/TN", NAME, "/XML", &path.to_string_lossy(), "/F"]);
        let _ = std::fs::remove_file(&path);
        r.map(|_| ())
    }

    pub fn delete() {
        let _ = schtasks(&["/Delete", "/TN", NAME, "/F"]);
    }
}

/// The Task Scheduler definition that starts Luna when `user` signs in.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn logon_task_xml(user: &str, exe: &str) -> String {
    let esc = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    format!(
            r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo><Description>Starts Luna as soon as you sign in.</Description></RegistrationInfo>
  <Triggers><LogonTrigger><Enabled>true</Enabled><UserId>{user}</UserId></LogonTrigger></Triggers>
  <Principals><Principal id="Author"><UserId>{user}</UserId><LogonType>InteractiveToken</LogonType><RunLevel>LeastPrivilege</RunLevel></Principal></Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>
    <Priority>4</Priority>
    <AllowStartOnDemand>true</AllowStartOnDemand>
    <Enabled>true</Enabled>
    <IdleSettings><StopOnIdleEnd>false</StopOnIdleEnd><RestartOnIdle>false</RestartOnIdle></IdleSettings>
  </Settings>
  <Actions Context="Author"><Exec><Command>"{exe}"</Command><Arguments>--autostart</Arguments></Exec></Actions>
</Task>"#,
            user = esc(user),
            exe = esc(exe)
        )
}

/// 0 = not known yet, 1 = off, 2 = on. Asking Windows takes a moment, so remember it.
#[cfg(windows)]
static AUTOSTART: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

/// True when Luna will really start at sign-in.
pub fn autostart_enabled() -> bool {
    #[cfg(windows)]
    {
        use std::sync::atomic::Ordering;
        match AUTOSTART.load(Ordering::SeqCst) {
            1 => false,
            2 => true,
            _ => {
                let on = logon_task::command().is_some() || (run_value_exists() && !disabled_in_task_manager());
                AUTOSTART.store(if on { 2 } else { 1 }, Ordering::SeqCst);
                on
            }
        }
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// Start with Windows is on by default: switch it on at first launch. Later, keep it
/// pointing at this copy of Luna, and move an older Run-key setup over to the quicker
/// logon task, without overriding a choice made in Luna or in Task Manager.
pub fn ensure_autostart(cfg: &mut Config) {
    if std::env::var_os("LUNA_ISOLATED_PROFILE").is_some() { return; }
    #[cfg(windows)]
    {
        remove_old_purrca_entry();
        if !cfg.autostart_initialized {
            if set_autostart(true).is_ok() {
                cfg.autostart_initialized = true;
                save(cfg);
            }
            return;
        }
        let exe = std::env::current_exe().ok();
        match logon_task::command() {
            // (a Run-key entry beside the logon task, as an installer may add, would start her
            // twice at sign-in: set_autostart keeps just the task)
            Some(cmd) => {
                if exe.as_ref().map(|e| e.to_string_lossy() != cmd.as_str()).unwrap_or(false) || run_value_exists() {
                    let _ = set_autostart(true);
                }
            }
            None if run_value_exists() && !disabled_in_task_manager() => {
                let _ = set_autostart(true);
            }
            None => {}
        }
    }
    #[cfg(not(windows))]
    {
        let _ = cfg;
    }
}

/// Explicit on/off (from Settings or the tray menu).
pub fn set_autostart(enable: bool) -> Result<(), String> {
    if std::env::var_os("LUNA_ISOLATED_PROFILE").is_some() {
        return Err("An isolated preview cannot change Windows startup.".into());
    }
    #[cfg(windows)]
    {
        use winreg::enums::HKEY_CURRENT_USER;
        use winreg::RegKey;
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let ignore_missing = |r: std::io::Result<()>| match r {
            Ok(_) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e.to_string()),
        };
        let remove_run_value = || match hkcu.open_subkey_with_flags(RUN_KEY, winreg::enums::KEY_SET_VALUE) {
            Ok(k) => ignore_missing(k.delete_value(RUN_VALUE)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e.to_string()),
        };
        let result = if enable {
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            match logon_task::create(&exe) {
                // the quick way worked: drop the slower Run-key entry so she starts once
                Ok(()) => remove_run_value(),
                Err(_) => {
                    write_run_value()?;
                    // Clear a "Disabled" set in Task Manager, so turning it on here really turns it on.
                    if let Ok(k) = hkcu.open_subkey_with_flags(APPROVED_KEY, winreg::enums::KEY_SET_VALUE) {
                        ignore_missing(k.delete_value(RUN_VALUE))?;
                    }
                    Ok(())
                }
            }
        } else {
            logon_task::delete();
            remove_run_value()
        };
        AUTOSTART.store(0, std::sync::atomic::Ordering::SeqCst);
        result
    }
    #[cfg(not(windows))]
    {
        let _ = enable;
        Err("Start with Windows is only available on Windows.".into())
    }
}

#[cfg(test)]
mod autostart_tests {
    #[test]
    fn the_sign_in_task_starts_luna_at_once_for_this_user() {
        let xml = super::logon_task_xml("PC\\Me & You", r"C:\Users\Me\AppData\Local\Programs\Luna\Luna.exe");
        assert!(xml.contains("<LogonTrigger><Enabled>true</Enabled><UserId>PC\\Me &amp; You</UserId></LogonTrigger>"));
        assert!(xml.contains("<Priority>4</Priority>"), "normal priority, not Task Scheduler's below-normal default");
        assert!(xml.contains(r#"<Command>"C:\Users\Me\AppData\Local\Programs\Luna\Luna.exe"</Command><Arguments>--autostart</Arguments>"#));
        assert!(xml.contains("<ExecutionTimeLimit>PT0S</ExecutionTimeLimit>"), "never stopped after a while");
        assert!(xml.contains("<DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>"), "starts on battery too");
        if let Ok(dir) = std::env::var("LUNA_PREVIEW_DIR") {
            std::fs::write(format!("{dir}/task.xml"), &xml).unwrap();
        }
    }
}

#[cfg(test)]
mod menu_order_tests {
    use super::*;

    #[test]
    fn each_widget_has_one_bubble() {
        let sc = |name: &str, kind: &str| Shortcut { name: name.into(), target: format!("C:/{name}.md"), kind: kind.into(), ..Default::default() };
        let before = Config { shortcuts: vec![sc("Groceries", "todo"), sc("YouTube", "")], ..Default::default() };
        // a second to-do list, on Luna or added straight to the faded ones: refused
        let mut after = before.clone();
        after.shortcuts.push(sc("Work", "todo"));
        assert!(second_widget_bubble(&before, &after).unwrap().contains("already has its bubble"));
        let mut after = before.clone();
        after.archived_shortcuts.push(sc("Work", "todo"));
        assert!(second_widget_bubble(&before, &after).is_some());
        // taking it off Luna, another widget, websites and apps: all fine
        let mut after = before.clone();
        after.archived_shortcuts.push(after.shortcuts.remove(0));
        assert_eq!(second_widget_bubble(&before, &after), None);
        let mut after = before.clone();
        after.shortcuts.extend([sc("Matchday", "matchday"), sc("GitHub", "")]);
        assert_eq!(second_widget_bubble(&before, &after), None);
        // older settings that already hold two keep them (a change elsewhere still saves)
        let mut legacy = before.clone();
        legacy.archived_shortcuts.push(sc("Old", "todo"));
        let mut after = legacy.clone();
        after.theme = "dark".into();
        assert_eq!(second_widget_bubble(&legacy, &after), None);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn upgrading_legacy_settings_archives_overflow_without_losing_data() {
        let _env = crate::tests::env_lock();
        let root = std::env::temp_dir().join(format!("luna-config-upgrade-{}", std::process::id()));
        let profile = root.join("luna");
        std::fs::create_dir_all(&profile).unwrap();
        let saved = root.join("Groceries.md");
        std::fs::write(&saved, "- [x] Apples\n").unwrap();
        let mut shortcuts = (0..MAX_SHORTCUTS)
            .map(|i| serde_json::json!({ "target": format!("https://example.com/{i}") }))
            .collect::<Vec<_>>();
        shortcuts.push(serde_json::json!({ "name": "Groceries", "kind": "todo", "target": saved }));
        let chats = serde_json::json!([{
            "selection": { "project": "example", "agent": "pi", "conversation": "example.jsonl" },
            "title": "Keep this chat"
        }]);
        let fixture = serde_json::json!({
            "shortcuts": shortcuts, "theme": "dark", "openChats": chats,
            "piDefaultApplied": true, "hiddenBubbles": ["chat", "settings", "orca"]
        });
        let config = profile.join("config.json");
        std::fs::write(&config, fixture.to_string()).unwrap();
        let previous = std::env::var_os("XDG_CONFIG_HOME");
        std::env::set_var("XDG_CONFIG_HOME", &root);
        let actual_path = config_path();
        let loaded = (actual_path == config).then(|| (load(), load()));
        if let Some(value) = previous {
            std::env::set_var("XDG_CONFIG_HOME", value);
        } else {
            std::env::remove_var("XDG_CONFIG_HOME");
        }
        let (first, reloaded) = loaded.expect("the migration must use the disposable profile");
        for cfg in [first, reloaded] {
            assert_eq!(cfg.shortcuts.len(), MAX_SHORTCUTS);
            assert_eq!(cfg.archived_shortcuts.len(), 1);
            assert_eq!(cfg.archived_shortcuts[0].target, saved.to_str().unwrap());
            assert_eq!(cfg.archived_shortcuts[0].kind, "todo");
            assert_eq!(cfg.theme, "dark");
            let chat = &serde_json::to_value(cfg).unwrap()["openChats"][0];
            assert_eq!(chat["title"], "Keep this chat");
            assert_eq!(chat["selection"]["conversation"], "example.jsonl");
        }
        assert_eq!(std::fs::read_to_string(saved).unwrap(), "- [x] Apples\n");
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn settings_from_a_newer_luna_survive_an_older_one() {
        let cfg: Config = serde_json::from_str(r#"{"theme":"dark","futureThing":{"on":true},"hiddenBubbles":["chat"]}"#).unwrap();
        let back = serde_json::to_value(&cfg).unwrap();
        assert_eq!(back["futureThing"], serde_json::json!({ "on": true }));
        assert_eq!(back["theme"], "dark");
        assert!(back.get("hiddenBubbles").is_none());
        // and it reads back the same
        let again: Config = serde_json::from_value(back).unwrap();
        assert_eq!(again.unknown, cfg.unknown);
    }

    // (Linux only: elsewhere the profile can't be pointed at a disposable folder)
    #[cfg(target_os = "linux")]
    #[test]
    fn damaged_settings_are_put_aside_and_the_last_good_copy_restored() {
        let _env = crate::tests::env_lock();
        let root = std::env::temp_dir().join(format!("luna-config-damaged-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let profile = root.join("luna");
        std::fs::create_dir_all(&profile).unwrap();
        let previous = std::env::var_os("XDG_CONFIG_HOME");
        std::env::set_var("XDG_CONFIG_HOME", &root);
        let result = std::panic::catch_unwind(|| {
            assert_eq!(config_path(), profile.join("config.json"), "a disposable profile");
            // saving keeps a good copy beside it
            let good = Config { theme: "dark".into(), ..Default::default() };
            save(&good);
            assert!(profile.join("config.backup.json").exists());
            // the file gets damaged (cut off mid-write by something else, say)
            std::fs::write(config_path(), "{\"theme\": \"da").unwrap();
            *RECOVERY.lock().unwrap() = None;
            let loaded = load();
            assert_eq!(loaded.theme, "dark", "the last good copy is back");
            let aside: Vec<_> = std::fs::read_dir(&profile).unwrap().flatten()
                .filter(|e| e.file_name().to_string_lossy().starts_with("config.damaged-")).collect();
            assert_eq!(aside.len(), 1, "the damaged file is kept, not overwritten");
            assert_eq!(std::fs::read_to_string(aside[0].path()).unwrap(), "{\"theme\": \"da");
            assert!(RECOVERY.lock().unwrap().take().unwrap().contains("using the last good copy"));
            assert_eq!(load().theme, "dark", "and the restored copy is saved again");
            std::fs::remove_file(config_path()).unwrap();
            assert_eq!(load().theme, "dark", "a missing primary is restored from the backup");
            assert!(config_path().is_file());
            // no good copy at all: start fresh, still keep the damaged file, still say so
            std::fs::remove_file(profile.join("config.backup.json")).unwrap();
            std::fs::write(config_path(), "not json").unwrap();
            let fresh = load();
            assert_eq!(fresh.theme, Config::default().theme);
            assert!(RECOVERY.lock().unwrap().take().unwrap().contains("started fresh"));
        });
        if let Some(value) = previous {
            std::env::set_var("XDG_CONFIG_HOME", value);
        } else {
            std::env::remove_var("XDG_CONFIG_HOME");
        }
        let _ = std::fs::remove_dir_all(&root);
        result.unwrap();
    }

    #[test]
    fn earlier_previews_sizes_and_settings_are_let_go() {
        let cfg: Config = serde_json::from_str(r#"{"seenDownloads":["todo@2"],"widgetEditAgents":["pi"],"future":1}"#).unwrap();
        let saved = serde_json::to_value(&cfg).unwrap();
        assert!(saved.get("seenDownloads").is_none() && saved.get("widgetEditAgents").is_none());
        assert_eq!(saved["future"], 1, "a newer Luna's setting is still kept");
        for (key, current) in [
            ("luna-settings", true),
            (r#"["widget","todo","C:/List.md"]"#, true),
            (r#"["edit","web","https://music.youtube.com/"]"#, false),
            (r#"["widget-settings","launchCard","https://example.test/"]"#, false),
            ("settings", false),
        ] {
            assert_eq!(current_page_size(key), current, "{key}");
        }
    }

    #[test]
    fn a_built_in_music_bubble_becomes_the_music_widget_keeping_everything() {
        let target = "https://music.youtube.com/library";
        let mut c = Config::default();
        c.shortcuts.push(Shortcut { name: "Music".into(), target: target.into(), workspace: Some("w-1".into()),
            features: Some(WidgetFeatures { hide_search: true, hide_position: true, hide_open: true, ..Default::default() }), ..Default::default() });
        c.shortcuts.push(Shortcut { name: "Docs".into(), target: "https://example.test/".into(), ..Default::default() });
        c.archived_shortcuts.push(Shortcut { name: "Old".into(), target: "music.youtube.com".into(), ..Default::default() });
        c.page_sizes.insert(serde_json::json!(["widget", "web", target]).to_string(), [360.0, 300.0]);
        assert!(migrate_music(&mut c));
        let m = &c.shortcuts[0];
        assert_eq!((m.kind.as_str(), m.target.as_str(), m.workspace.as_deref()), (MUSIC_KIND, target, Some("w-1")));
        let f = m.features.as_ref().unwrap();
        assert_eq!(f.options.get("search"), Some(&false));
        assert_eq!(f.options.get("position"), Some(&false));
        assert_eq!(f.options.get("turntable"), None, "untouched choices keep the widget's default");
        assert!(f.hide_open, "the Open button stays Luna's own control");
        assert!(!f.hide_search && !f.hide_position);
        assert_eq!(c.archived_shortcuts[0].kind, MUSIC_KIND);
        assert!(c.shortcuts[1].kind.is_empty(), "another website stays a website");
        assert_eq!(c.page_sizes.get(&serde_json::json!(["widget", MUSIC_KIND, target]).to_string()), Some(&[360.0, 300.0]));
        assert!(c.widget_sites.is_empty(), "installing the widget asks; nothing is allowed here");
        let saved = serde_json::to_value(&c.shortcuts[0]).unwrap();
        assert!(saved["features"].get("hideSearch").is_none(), "the old choices are not written back");
        assert!(!migrate_music(&mut c), "once only");
    }

    #[test]
    fn legacy_hidden_bubbles_are_ignored() {
        let cfg: Config = serde_json::from_str(r#"{"hiddenBubbles":["chat","settings","orca"]}"#).unwrap();
        assert!(serde_json::to_value(cfg).unwrap().get("hiddenBubbles").is_none());
    }

    #[test]
    fn legacy_orca_key_does_not_move_or_remove_other_items() {
        let list = vec![Shortcut { target: "example.com".into(), ..Default::default() }];
        let saved = ["orca", "example.com", "chat", "settings"].map(str::to_string);
        assert_eq!(menu_order_ids(&saved, &list), vec![2, 0, 1]);
    }

    #[test]
    fn every_agent_has_one_name_everywhere() {
        let mut c = Config::default();
        c.custom_agents.push(CustomAgent { id: "codex".into(), name: "Codex".into(), command: "codex".into(), args: String::new() });
        assert_eq!(c.agent_name("claude"), "Claude Code");
        assert_eq!(c.spoken_name("claude"), "Claude");
        assert_eq!(c.agent_name("pi"), "Pi");
        assert_eq!(c.spoken_name("custom:codex"), "Codex");
        assert_eq!(c.agent_name("custom:gone"), "");
    }

    #[test]
    fn the_menu_order_is_saved_by_name_so_it_survives_changes() {
        let sc = |t: &str| Shortcut { target: t.into(), ..Default::default() };
        let list = vec![sc("music.youtube.com"), sc("C:\\Notes")];
        let keys = menu_order_keys(&[3, 0, 2, 1], &list);
        assert_eq!(keys, vec!["C:\\Notes", "chat", "music.youtube.com", "settings"]);
        assert_eq!(menu_order_ids(&keys, &list), vec![3, 0, 2, 1]);
        // the first bubble removed: the rest keep their places
        let fewer = vec![sc("C:\\Notes")];
        assert_eq!(menu_order_ids(&keys, &fewer), vec![2, 0, 1]);
    }
}
