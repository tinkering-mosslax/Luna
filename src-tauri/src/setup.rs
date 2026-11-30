//! Getting an agent you added ready to use: installed, then signed in.
//!
//! Luna can't sign in for you (each tool signs in its own way, often in a browser), so she
//! opens a terminal window that runs the tool's own install or sign-in, waits for you to
//! close it, and checks again. For the tools in the presets she knows the commands and how
//! to tell they're signed in; any other tool's sign-in is simply running it once.

use crate::config::CustomAgent;
use serde::Serialize;
use std::path::PathBuf;

/// How to install an agent, sign it in, and tell it's signed in.
#[derive(Clone, Debug, PartialEq)]
pub struct Steps {
    pub install: String,
    pub login: String,
    /// Any of: `run:<command>` (succeeds; what it prints says how), `file:<path>` (exists),
    /// `env:<NAME>` (set), separated by `|`. Empty: unknown.
    pub check: String,
    /// How it deletes one of its conversations (for a tool that can't be asked over ACP):
    /// `run:<its command, with {id}>` (in the project folder), or `find:<folder>|<end of the
    /// file's name, with {id}>` (to the Recycle Bin). Empty: it can't.
    pub delete: String,
}

/// The steps for the well-known tools, by the program's name; for anything else, signing
/// in is running the program once (most tools ask on their first run).
pub fn steps_for(agent: &CustomAgent) -> Steps {
    let program = program(agent);
    let s = |install: &str, login: &str, check: &str, delete: &str| Steps { install: install.into(), login: login.into(), check: check.into(), delete: delete.into() };
    match program.as_str() {
        // Codex speaks ACP through its adapter, signs in with Codex itself, and keeps each
        // conversation in one file named after it
        "codex-acp" => s("npm install -g @agentclientprotocol/codex-acp @openai/codex", "codex login", "run:codex login status", "find:~/.codex/sessions|-{id}.jsonl"),
        "gemini" => s("npm install -g @google/gemini-cli", "gemini", "file:~/.gemini/oauth_creds.json|env:GEMINI_API_KEY|env:GOOGLE_API_KEY", "run:gemini --delete-session {id}"),
        "opencode" => s("npm install -g opencode-ai", "opencode auth login", "file:~/.local/share/opencode/auth.json", "run:opencode session delete {id}"),
        "aider" => s(
            "python -m pip install aider-install; aider-install",
            "aider",
            "file:~/.aider/oauth-keys.env|env:OPENAI_API_KEY|env:ANTHROPIC_API_KEY|env:OPENROUTER_API_KEY|env:GEMINI_API_KEY|env:DEEPSEEK_API_KEY",
            "",
        ),
        _ => s("", agent.command.trim(), "", ""),
    }
}

/// The program's own name: "C:\\...\\npm\\gemini.cmd" -> "gemini".
pub fn program(agent: &CustomAgent) -> String {
    let cmd = agent.command.trim().trim_matches('"');
    let file = cmd.rsplit(['/', '\\']).next().unwrap_or(cmd);
    file.rsplit_once('.').map(|(stem, _)| stem).unwrap_or(file).to_lowercase()
}

/// How Luna talks to an agent, and where its conversations are: "pi" and "claude" (their
/// files, see `sessions`), "acp" (the agent lists its own), or "" for one that takes one
/// message at a time.
pub fn conversation_kind(cfg: &crate::config::Config, agent: &str) -> &'static str {
    match agent {
        "pi" => "pi",
        "claude" => "claude",
        id => {
            let id = id.strip_prefix("custom:").unwrap_or(id);
            match cfg.custom_agents.iter().find(|a| a.id == id) {
                Some(a) if a.acp() => "acp",
                _ => "",
            }
        }
    }
}

/// Where an agent stands.
#[derive(Serialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Readiness {
    pub installed: bool,
    /// Signed in: yes, no, or can't tell.
    pub signed_in: Option<bool>,
    /// How, in the tool's own words ("Logged in using ChatGPT"), or what was found.
    pub how: Option<String>,
    /// What installing it needs first and isn't there: "Node.js" or "Python".
    pub needs: Option<String>,
    pub can_install: bool,
    pub can_sign_in: bool,
}

pub fn readiness(agent: &CustomAgent) -> Readiness {
    refresh_path();
    let steps = steps_for(agent);
    let installed = crate::util::find_command(&agent.command).is_some();
    let first = steps.install.split_whitespace().next().unwrap_or("");
    let needs = if installed {
        None
    } else if first == "npm" && crate::util::find_executable("npm", "").is_none() {
        Some("Node.js".to_string())
    } else if (first == "python" || first == "pip") && crate::util::find_executable("python", "").is_none() && crate::util::find_executable("py", "").is_none() {
        Some("Python".to_string())
    } else {
        None
    };
    let (signed_in, how) = if installed { sign_in_state(&steps.check) } else { (None, None) };
    Readiness {
        installed,
        signed_in,
        how,
        needs,
        can_install: !steps.install.is_empty(),
        can_sign_in: !steps.login.is_empty(),
    }
}

/// Whether any of the check's signs is there (None: no way to tell), and how.
pub fn sign_in_state(check: &str) -> (Option<bool>, Option<String>) {
    let signs: Vec<&str> = check.split('|').map(str::trim).filter(|s| !s.is_empty()).collect();
    if signs.is_empty() {
        return (None, None);
    }
    for s in &signs {
        if let Some(cmd) = s.strip_prefix("run:") {
            if let Some((ok, said)) = run_check(cmd) {
                if ok {
                    return (Some(true), said);
                }
            }
        } else if let Some(p) = s.strip_prefix("file:") {
            if expand_home(p).is_file() {
                return (Some(true), Some("Signed in".into()));
            }
        } else if let Some(name) = s.strip_prefix("env:") {
            if env_value(name).map(|v| !v.trim().is_empty()).unwrap_or(false) {
                return (Some(true), Some(format!("Using an API key ({name})")));
            }
        }
    }
    (Some(false), None)
}

/// Run a tool's own status check: did it succeed, and its first line.
fn run_check(cmd: &str) -> Option<(bool, Option<String>)> {
    let (ok, out, err) = run_tool(&crate::util::split_args(cmd), None)?;
    Some((ok, first_words(&format!("{out}\n{err}"))))
}

/// Run one of a tool's own commands, hidden, for at most 30 s: did it succeed, and what it
/// printed (output, errors).
fn run_tool(parts: &[String], cwd: Option<&std::path::Path>) -> Option<(bool, String, String)> {
    let (prog, args) = parts.split_first()?;
    let exe = crate::util::find_executable(prog, "")?;
    let mut c = std::process::Command::new(exe);
    c.args(args).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped());
    if let Some(d) = cwd {
        c.current_dir(d);
    }
    crate::util::hide_console(&mut c);
    let mut child = c.spawn().ok()?;
    let start = std::time::Instant::now();
    loop {
        if let Ok(Some(status)) = child.try_wait() {
            let read = |r: Option<&mut dyn std::io::Read>| {
                let mut s = String::new();
                if let Some(r) = r {
                    let _ = r.read_to_string(&mut s);
                }
                s
            };
            let out = read(child.stdout.as_mut().map(|o| o as &mut dyn std::io::Read));
            let err = read(child.stderr.as_mut().map(|e| e as &mut dyn std::io::Read));
            return Some((status.success(), out, err));
        }
        if start.elapsed() > std::time::Duration::from_secs(30) {
            let _ = child.kill();
            return None;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}

/// A tool's own words: its first line that isn't a warning.
fn first_words(said: &str) -> Option<String> {
    said.lines().map(str::trim).find(|l| !l.is_empty() && !l.to_uppercase().starts_with("WARNING")).map(String::from)
}

/// Delete one of an agent's conversations its own way (see `Steps::delete`).
pub fn delete_conversation(agent: &CustomAgent, cwd: &str, id: &str) -> Result<(), String> {
    // an id is a name, never a path or more words
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric() || "-_.:".contains(c)) {
        return Err("Couldn't find that conversation.".into());
    }
    let how = steps_for(agent).delete;
    if let Some(cmd) = how.strip_prefix("run:") {
        let parts: Vec<String> = crate::util::split_args(cmd).into_iter().map(|p| p.replace("{id}", id)).collect();
        let (ok, out, err) = run_tool(&parts, Some(std::path::Path::new(cwd))).ok_or_else(|| format!("{} didn't answer.", agent.name))?;
        // a tool that says nothing but an error didn't do it, whatever its exit code
        if ok && !(out.trim().is_empty() && first_words(&err).is_some()) {
            return Ok(());
        }
        return Err(first_words(&err).or_else(|| first_words(&out)).unwrap_or_else(|| format!("{} couldn't delete it.", agent.name)));
    }
    if let Some((dir, ending)) = how.strip_prefix("find:").and_then(|f| f.split_once('|')) {
        let ending = ending.replace("{id}", id);
        let mut stack = vec![expand_home(dir)];
        while let Some(d) = stack.pop() {
            for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
                let p = e.path();
                if p.is_dir() {
                    stack.push(p);
                } else if p.file_name().map(|n| n.to_string_lossy().ends_with(&ending)).unwrap_or(false) {
                    return crate::util::to_recycle_bin(&p);
                }
            }
        }
        return Err("Couldn't find that conversation.".into());
    }
    Err(format!("{} can't delete conversations yet.", agent.name))
}

fn expand_home(p: &str) -> PathBuf {
    match p.strip_prefix("~/") {
        Some(rest) => crate::util::home_dir().join(rest),
        None => PathBuf::from(p),
    }
}

/// A variable as Windows has it now (set since Luna started counts too).
fn env_value(name: &str) -> Option<String> {
    if let Ok(v) = std::env::var(name) {
        return Some(v);
    }
    #[cfg(windows)]
    {
        use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
        use winreg::RegKey;
        for (hive, key) in [(HKEY_CURRENT_USER, "Environment"), (HKEY_LOCAL_MACHINE, r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment")] {
            if let Ok(v) = RegKey::predef(hive).open_subkey(key).and_then(|k| k.get_value::<String, _>(name)) {
                return Some(v);
            }
        }
    }
    None
}

/// Windows only tells programs about new install folders when they start. Read the
/// current list, so a tool (or Node.js) installed while Luna runs is found straight away.
pub fn refresh_path() {
    #[cfg(windows)]
    {
        let expand = |s: String| -> String {
            s.split('%').enumerate().map(|(i, part)| if i % 2 == 1 { std::env::var(part).unwrap_or_else(|_| format!("%{part}%")) } else { part.to_string() }).collect()
        };
        use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
        use winreg::RegKey;
        let machine: String = RegKey::predef(HKEY_LOCAL_MACHINE)
            .open_subkey(r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment")
            .and_then(|k| k.get_value("Path"))
            .unwrap_or_default();
        let user: String = RegKey::predef(HKEY_CURRENT_USER).open_subkey("Environment").and_then(|k| k.get_value("Path")).unwrap_or_default();
        if machine.is_empty() && user.is_empty() {
            return;
        }
        // keep anything Luna was started with, then add what's new
        let mut parts: Vec<String> = std::env::var("PATH").unwrap_or_default().split(';').map(String::from).collect();
        for p in expand(machine).split(';').chain(expand(user).split(';')) {
            if !p.is_empty() && !parts.iter().any(|x| x.eq_ignore_ascii_case(p)) {
                parts.push(p.to_string());
            }
        }
        std::env::set_var("PATH", parts.join(";"));
    }
}

/// The PowerShell a setup window runs: a title, the step, then "done" and a pause, so you
/// can read what happened before closing it.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn script(name: &str, what: &str, command: &str) -> String {
    let title = format!("Luna: {what} {name}").replace('\'', "''");
    format!(
        "$Host.UI.RawUI.WindowTitle = '{title}'\nWrite-Host ''\nWrite-Host '  {title}' -ForegroundColor White\nWrite-Host ''\n{command}\nWrite-Host ''\nRead-Host '  Done. Press Enter to close this window and go back to Luna'"
    )
}

/// Open a terminal window running `step` ("install" or "login") for this agent; `done`
/// runs when you close it.
pub fn open_window(agent: &CustomAgent, step: &str, done: impl FnOnce() + Send + 'static) -> Result<(), String> {
    let steps = steps_for(agent);
    let (what, command) = match step {
        "install" => ("installing", steps.install),
        _ => ("signing in to", steps.login),
    };
    if command.trim().is_empty() {
        return Err("Luna doesn't know how to do that for this tool.".into());
    }
    refresh_path();
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NEW_CONSOLE: u32 = 0x0000_0010;
        let mut c = std::process::Command::new("powershell");
        c.args(["-NoLogo", "-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", &script(&agent.name, what, &command)])
            .current_dir(crate::util::home_dir())
            .creation_flags(CREATE_NEW_CONSOLE);
        let mut child = c.spawn().map_err(|e| format!("Couldn't open a terminal: {e}"))?;
        std::thread::spawn(move || {
            let _ = child.wait();
            refresh_path();
            done();
        });
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = (what, done);
        Err("Setting up agents from Luna works on Windows.".into())
    }
}

// ---------- the commands ----------

use crate::agent::{lock, SharedAgent};
use tauri::{AppHandle, Emitter, Manager};
type R<T> = Result<T, String>;

fn custom_agent(app: &AppHandle, id: &str) -> Option<CustomAgent> {
    let id = id.strip_prefix("custom:").unwrap_or(id);
    lock(&app.state::<SharedAgent>().inner).cfg.custom_agents.iter().find(|a| a.id == id).cloned()
}

/// Is an agent you added installed and signed in?
#[tauri::command]
pub(crate) async fn agent_status(app: AppHandle, id: String) -> R<Readiness> {
    let agent = custom_agent(&app, &id).ok_or("That agent was removed.")?;
    tauri::async_runtime::spawn_blocking(move || readiness(&agent)).await.map_err(|e| e.to_string())
}

/// Install an agent you added, or sign it in: a terminal window runs the tool's own step;
/// when you close it, the chat and Settings check again ("agents-changed").
#[tauri::command]
pub(crate) fn agent_setup(app: AppHandle, id: String, step: String) -> R<()> {
    let agent = custom_agent(&app, &id).ok_or("That agent was removed.")?;
    if step == "prereq" {
        // what installing it needs first: its download page, in your browser
        let url = match readiness(&agent).needs.as_deref() {
            Some("Node.js") => "https://nodejs.org/en/download",
            Some("Python") => "https://www.python.org/downloads/",
            _ => return Ok(()),
        };
        return crate::util::open_with_windows(url);
    }
    let app2 = app.clone();
    open_window(&agent, &step, move || {
        let _ = app2.emit("agents-changed", ());
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn agent(command: &str) -> CustomAgent {
        CustomAgent { id: "x".into(), name: "X".into(), command: command.into(), args: String::new() }
    }

    #[test]
    fn knows_how_the_preset_tools_install_and_sign_in() {
        let codex = steps_for(&agent("codex-acp"));
        assert_eq!(codex.install, "npm install -g @agentclientprotocol/codex-acp @openai/codex");
        assert_eq!(codex.login, "codex login");
        // a full path to it counts too
        assert_eq!(steps_for(&agent(r"C:\Users\Me\AppData\Roaming\npm\gemini.cmd")).login, "gemini");
        // anything else: sign in by running it once; nothing to install
        let other = steps_for(&agent("mytool"));
        assert_eq!((other.install.as_str(), other.login.as_str(), other.check.as_str()), ("", "mytool", ""));
    }

    #[test]
    fn tells_signed_in_from_its_files_or_keys() {
        let dir = std::env::temp_dir().join(format!("luna-signin-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("auth.json");
        let check = format!("file:{}|env:LUNA_TEST_NO_SUCH_KEY", file.display());
        assert_eq!(sign_in_state(&check).0, Some(false));
        std::fs::write(&file, "{}").unwrap();
        assert_eq!(sign_in_state(&check).0, Some(true));
        assert_eq!(sign_in_state("").0, None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn asks_the_tool_itself_whether_it_is_signed_in_and_how() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("luna-status-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let tool = |name: &str, body: &str| {
            let p = dir.join(name);
            std::fs::write(&p, format!("#!/bin/sh\n{body}\n")).unwrap();
            std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
            p.display().to_string()
        };
        let yes = tool("yes-tool", "echo 'WARNING: something'; echo 'Logged in using ChatGPT'; exit 0");
        let no = tool("no-tool", "echo 'Not logged in'; exit 1");
        assert_eq!(sign_in_state(&format!("run:{yes} login status")), (Some(true), Some("Logged in using ChatGPT".into())));
        assert_eq!(sign_in_state(&format!("run:{no} login status")), (Some(false), None));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_setup_window_says_what_it_does_and_waits_to_be_closed() {
        let s = script("Codex", "signing in to", "codex login");
        assert!(s.contains("Luna: signing in to Codex"));
        assert!(s.contains("\ncodex login\n"));
        assert!(s.contains("Read-Host"));
        // a name with a quote can't break out of the title
        assert!(script("O'Brien", "installing", "x").contains("O''Brien"));
    }
}

