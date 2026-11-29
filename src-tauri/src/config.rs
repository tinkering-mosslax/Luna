//! User settings, saved as JSON in %APPDATA%\luna\config.json.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Selection {
    /// Project folder (the Orca project / repo root).
    pub project: String,
    /// Worktree folder the agent runs in. Conversations are tied to this folder.
    pub worktree: String,
    /// "claude" or "pi".
    pub agent: String,
    /// Empty = new conversation. Claude: session id. Pi: session file path.
    pub conversation: String,
    /// Open a copy of the conversation instead of continuing the original.
    pub fork: bool,
}

/// One of your own bubbles in Luna's menu: opens an app, a folder or a website.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Shortcut {
    pub name: String,
    /// A program (.exe), a folder, a file or a web address.
    pub target: String,
}

/// You can add up to this many bubbles of your own (six in all with Chat, Orca, Settings).
pub const MAX_SHORTCUTS: usize = 3;

/// An extra command-line agent you add yourself (Codex, Gemini CLI, OpenCode, Aider…).
/// Each message runs `command args`, with `{prompt}` in the args replaced by your message
/// (or, if there's no `{prompt}`, the message is typed into the agent's input).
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
    /// Shut the agent down after this many idle minutes (0 = keep running).
    pub idle_minutes: u64,
    /// Let the cat walk around the screen.
    pub wander: bool,
    /// Keep the cat on the bottom edge of the screen instead of anywhere.
    pub stay_on_floor: bool,
    /// Walking speed multiplier (0.5 – 2).
    pub speed: f64,
    /// Cat size multiplier (0.75 – 1.5).
    pub cat_scale: f64,
    /// Extra project folders added by hand (on top of Orca's list).
    pub extra_projects: Vec<String>,
    /// Optional full paths to the agent programs.
    pub claude_path: String,
    pub pi_path: String,
    /// Optional full path to Orca.exe (found automatically otherwise).
    pub orca_path: String,
    /// Agents you've added yourself.
    pub custom_agents: Vec<CustomAgent>,
    /// Your own bubbles in Luna's menu (up to MAX_SHORTCUTS).
    pub shortcuts: Vec<Shortcut>,
    /// Remember the last choice so you can just open and type.
    pub last: Selection,
    /// Last cat position (physical pixels).
    pub cat_x: Option<i32>,
    pub cat_y: Option<i32>,
    /// Set once Luna has turned on "Start with Windows" for the first time. After that
    /// the user's own choice is respected.
    pub autostart_initialized: bool,
    /// Use the browser-drawn cat instead of the lightweight native one (Windows).
    pub classic_cat: bool,
    /// Luna may hop onto the top of the window you're using.
    pub perch: bool,
    /// Greetings ("Good morning!"), and little reactions.
    pub talk_greetings: bool,
    /// "Claude finished!", "Pi needs your OK".
    pub talk_agent: bool,
    /// Stretch / water / late-night nudges (at most one per 45 minutes).
    pub talk_wellbeing: bool,
    /// Pi became the default agent; switch older settings over once.
    /// (Missing in older settings files → false, so they get switched.)
    #[serde(default)]
    pub pi_default_applied: bool,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            claude_permission_mode: "ask".into(),
            idle_minutes: 5,
            wander: true,
            stay_on_floor: true,
            speed: 1.0,
            cat_scale: 1.0,
            extra_projects: vec![],
            claude_path: String::new(),
            pi_path: String::new(),
            orca_path: String::new(),
            custom_agents: vec![],
            shortcuts: vec![],
            last: Selection { agent: "pi".into(), ..Default::default() },
            cat_x: None,
            cat_y: None,
            autostart_initialized: false,
            classic_cat: false,
            perch: true,
            talk_greetings: true,
            talk_agent: true,
            talk_wellbeing: true,
            pi_default_applied: true,
        }
    }
}

fn config_path() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(crate::util::home_dir)
        .join("luna")
        .join("config.json")
}

pub fn load() -> Config {
    let read = |p: PathBuf| std::fs::read_to_string(p).ok().and_then(|s| serde_json::from_str::<Config>(&s).ok());
    let pi_default = |mut c: Config| {
        if !c.pi_default_applied {
            // Pi is the default agent now. Switch once; after that the last choice sticks.
            c.pi_default_applied = true;
            if c.last.agent != "pi" {
                c.last.agent = "pi".into();
                c.last.conversation.clear();
                c.last.fork = false;
            }
            save(&c);
        }
        c
    };
    if let Some(c) = read(config_path()) {
        return pi_default(c);
    }
    // Coming from the earlier "Purrca" build: carry the settings over once.
    let old = config_path().parent().and_then(|d| d.parent()).map(|d| d.join("purrca").join("config.json"));
    if let Some(mut c) = old.and_then(read) {
        c.cat_x = None; // the new cat is a different size; start in the corner
        c.cat_y = None;
        save(&c);
        return pi_default(c);
    }
    Config::default()
}

pub fn save(cfg: &Config) {
    let path = config_path();
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(s) = serde_json::to_string_pretty(cfg) {
        let tmp = path.with_extension("json.tmp");
        if std::fs::write(&tmp, s).is_ok() {
            let _ = std::fs::rename(&tmp, &path);
        }
    }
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
    key.set_value(RUN_VALUE, &format!("\"{}\"", exe.display())).map_err(|e| e.to_string())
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

/// True when Luna will really start at sign-in.
pub fn autostart_enabled() -> bool {
    #[cfg(windows)]
    {
        run_value_exists() && !disabled_in_task_manager()
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// Start with Windows is on by default: switch it on at first launch. On later launches,
/// keep the entry pointing at the current .exe (in case Luna was moved), without
/// overriding a choice made in Luna or in Task Manager.
pub fn ensure_autostart(cfg: &mut Config) {
    #[cfg(windows)]
    {
        remove_old_purrca_entry();
        if !cfg.autostart_initialized {
            if set_autostart(true).is_ok() {
                cfg.autostart_initialized = true;
                save(cfg);
            }
        } else if run_value_exists() {
            let _ = write_run_value();
        }
    }
    #[cfg(not(windows))]
    {
        let _ = cfg;
    }
}

/// Explicit on/off (from Settings or the tray menu).
pub fn set_autostart(enable: bool) -> Result<(), String> {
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
        if enable {
            write_run_value()?;
            // Clear a "Disabled" set in Task Manager, so turning it on here really turns it on.
            if let Ok(k) = hkcu.open_subkey_with_flags(APPROVED_KEY, winreg::enums::KEY_SET_VALUE) {
                ignore_missing(k.delete_value(RUN_VALUE))?;
            }
            Ok(())
        } else {
            let key = hkcu.open_subkey_with_flags(RUN_KEY, winreg::enums::KEY_SET_VALUE);
            match key {
                Ok(k) => ignore_missing(k.delete_value(RUN_VALUE)),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
                Err(e) => Err(e.to_string()),
            }
        }
    }
    #[cfg(not(windows))]
    {
        let _ = enable;
        Err("Start with Windows is only available on Windows.".into())
    }
}
