//! Runs your agent as a hidden background process and turns what it says into chat
//! bubbles. Each agent brings its own commands and settings (the "/" list), so the chat
//! offers whatever the agent you're talking to can do.
//!
//! Claude Code: `claude -p --input-format stream-json --output-format stream-json ...`;
//!   it lists its commands and models when asked (`initialize`), runs every command you
//!   type itself, and asks for approvals with `control_request` (as the Agent SDK does).
//! Pi: `pi --mode rpc`; it lists its skills, templates and extension commands, and its
//!   built-in commands are its RPC calls (`/model` is `set_model`, ...).
//! Agents you add: ACP, the Agent Client Protocol (see `acp`); or, for a tool without
//!   it, one run per message.
//!
//! The process only lives while you're chatting; after a few idle minutes it is
//! closed to free memory, and the next message resumes the same conversation.

mod acp;
pub use acp::list_everywhere as acp_list_everywhere;
mod questions;

use crate::config::{self, Config, CustomAgent, Selection};
use crate::sessions;
use crate::util::{find_executable, hide_console, now_ms, one_line};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{HashMap, VecDeque};
use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    pub id: u64,
    /// user | assistant | tool | permission | error | info
    pub role: String,
    pub text: String,
    #[serde(skip_serializing_if = "Value::is_null")]
    pub meta: Value,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub selection: Selection,
    pub items: Vec<Item>,
    pub busy: bool,
    pub running: bool,
    pub unread: bool,
    /// What Luna calls the chosen agent (as in the chat's "Ask Claude").
    pub agent_name: String,
}

/// How Luna talks to an agent.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Proto {
    Pi,
    Claude,
    Acp,
    /// A tool without ACP: one run per message.
    OneShot,
}

pub fn proto_of(cfg: &Config, agent: &str) -> Proto {
    match crate::setup::conversation_kind(cfg, agent) {
        "pi" => Proto::Pi,
        "claude" => Proto::Claude,
        "acp" => Proto::Acp,
        _ => Proto::OneShot,
    }
}

/// Something you attached to a message: a picture or a file, from where it is (`path`)
/// or pasted (`data`, base64).
#[derive(Deserialize, Serialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Attachment {
    pub name: String,
    pub path: String,
    pub mime: String,
    pub data: String,
}

/// Pictures up to this size go with a message (agents take a few MB at most).
const MAX_IMAGE: u64 = 8 * 1024 * 1024;

impl Attachment {
    pub fn is_image(&self) -> bool {
        let ext = self.path.rsplit('.').next().unwrap_or("").to_lowercase();
        self.mime.starts_with("image/") || ["png", "jpg", "jpeg", "gif", "webp"].contains(&ext.as_str())
    }

    /// A picture as (type, base64): pasted, or read from its file. None: not a picture.
    pub fn image(&self) -> Option<Result<(String, String), String>> {
        if !self.is_image() {
            return None;
        }
        let ext = self.path.rsplit('.').next().unwrap_or("").to_lowercase();
        let mime = if self.mime.starts_with("image/") { self.mime.clone() } else { format!("image/{}", if ext == "jpg" { "jpeg" } else { &ext }) };
        if !self.data.is_empty() {
            return Some(Ok((mime, self.data.clone())));
        }
        let too_big = std::fs::metadata(&self.path).map(|m| m.len() > MAX_IMAGE).unwrap_or(false);
        if too_big {
            return Some(Err(format!("{} is too big to send (pictures up to 8 MB).", self.name)));
        }
        Some(std::fs::read(&self.path).map(|b| (mime, base64::Engine::encode(&base64::engine::general_purpose::STANDARD, b))).map_err(|e| format!("Couldn't read {}: {e}", self.name)))
    }
}

/// Your words, with where the files are (`sent`: the ones that go another way, as pictures).
fn with_paths(text: &str, files: &[Attachment], sent: fn(&Attachment) -> bool) -> String {
    let paths: Vec<&str> = files.iter().filter(|f| !sent(f) && !f.path.is_empty()).map(|f| f.path.as_str()).collect();
    match (text.is_empty(), paths.is_empty()) {
        (_, true) => text.to_string(),
        (true, false) => format!("Attached:\n{}", paths.join("\n")),
        (false, false) => format!("{text}\n\nAttached:\n{}", paths.join("\n")),
    }
}

struct Proc {
    proto: Proto,
    child: Child,
    stdin: Option<ChildStdin>,
    stderr_tail: Arc<Mutex<String>>,
}

pub struct Inner {
    pub cfg: Config,
    pub sel: Selection,
    items: Vec<Item>,
    next_id: u64,
    pub busy: bool,
    proc: Option<Proc>,
    generation: u64,
    streaming: Option<u64>,
    tool_items: HashMap<String, u64>,
    /// Approvals waiting for you, by request: how to answer each (it differs per agent).
    pending_perms: HashMap<String, Value>,
    /// Questions the agent asked you, by question: how to answer each.
    questions: HashMap<String, Value>,
    /// Messages you sent while it was working, waiting for the reply to finish (and their items).
    waiting: VecDeque<(String, Vec<Attachment>, u64)>,
    pub unread: bool,
    pub chat_open: bool,
    last_activity: Instant,
    req_counter: u64,
    /// Answers to the requests Luna is waiting on (see `ask`), by request id.
    answers: HashMap<String, Value>,
    /// Pi's built-in commands on their way (request id -> the command), to say how they went.
    pi_acts: HashMap<String, String>,
    /// What Claude Code said about itself: its commands and models.
    claude_init: Option<Value>,
    acp: acp::Acp,
    /// When Luna's own agent last wrote to each conversation (ms), so a change she made
    /// herself is never mistaken for Orca's.
    own_writes: HashMap<String, u64>,
}

/// Sends an event to the UI windows (a closure so the logic can be tested without a window).
pub type EmitFn = Box<dyn Fn(&str, Value) + Send + Sync>;

pub struct Agent {
    pub inner: Mutex<Inner>,
    emit: EmitFn,
    /// A reply's words waiting to go to the chat: everything that streams in within one
    /// frame goes as one message (an agent sends a word or two at a time).
    outbox: Mutex<Option<(u64, String)>>,
    outbox_ready: std::sync::Condvar,
    /// Woken whenever the agent says something (see `wait_for`).
    heard: std::sync::Condvar,
}

pub type SharedAgent = Arc<Agent>;

pub fn lock(m: &Mutex<Inner>) -> MutexGuard<'_, Inner> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Agent {
    pub fn new(emit: EmitFn, cfg: Config) -> SharedAgent {
        let sel = cfg.last.clone();
        let agent = Arc::new(Agent {
            inner: Mutex::new(Inner {
                cfg,
                sel,
                items: vec![],
                next_id: 1,
                busy: false,
                proc: None,
                generation: 0,
                streaming: None,
                tool_items: HashMap::new(),
                pending_perms: HashMap::new(),
                questions: HashMap::new(),
                waiting: VecDeque::new(),
                unread: false,
                chat_open: false,
                last_activity: Instant::now(),
                req_counter: 0,
                answers: HashMap::new(),
                pi_acts: HashMap::new(),
                claude_init: None,
                acp: Default::default(),
                own_writes: HashMap::new(),
            }),
            emit,
            outbox: Mutex::new(None),
            outbox_ready: std::sync::Condvar::new(),
            heard: std::sync::Condvar::new(),
        });
        // Sends waiting words a frame after the first of them arrives.
        let weak = Arc::downgrade(&agent);
        std::thread::spawn(move || loop {
            let Some(a) = weak.upgrade() else { break };
            let waiting = {
                let o = a.outbox.lock().unwrap_or_else(|e| e.into_inner());
                let (o, _) = a.outbox_ready.wait_timeout_while(o, Duration::from_secs(2), |o| o.is_none()).unwrap_or_else(|e| e.into_inner());
                o.is_some()
            };
            drop(a);
            if waiting {
                std::thread::sleep(Duration::from_millis(16));
                if let Some(a) = weak.upgrade() {
                    a.send_words(&mut a.outbox.lock().unwrap_or_else(|e| e.into_inner()));
                }
            }
        });
        // Load the history of the last conversation so the chat isn't empty on first open.
        {
            let mut g = lock(&agent.inner);
            agent.load_selection_history(&mut g);
        }
        // Idle watchdog.
        let weak = Arc::downgrade(&agent);
        std::thread::spawn(move || loop {
            std::thread::sleep(Duration::from_secs(20));
            let Some(a) = weak.upgrade() else { break };
            let mut g = lock(&a.inner);
            let idle = g.cfg.idle_minutes;
            if idle > 0
                && g.proc.is_some()
                && !g.busy
                && g.pending_perms.is_empty()
                && g.last_activity.elapsed() > Duration::from_secs(idle * 60)
            {
                a.stop_proc(&mut g);
                a.emit_status(&g);
            }
        });
        agent
    }

    // ---------- events to the UI ----------

    /// Send an event to the chat, after any words still waiting (everything stays in order).
    fn tell_chat(&self, payload: Value) {
        let mut o = self.outbox.lock().unwrap_or_else(|e| e.into_inner());
        self.send_words(&mut o);
        (self.emit)("chat", payload);
    }

    fn send_words(&self, o: &mut Option<(u64, String)>) {
        if let Some((id, text)) = o.take() {
            (self.emit)("chat", json!({ "kind": "delta", "id": id, "text": text }));
        }
    }

    /// More of a reply: it joins the words waiting to be sent.
    fn queue_words(&self, id: u64, text: &str) {
        let mut o = self.outbox.lock().unwrap_or_else(|e| e.into_inner());
        match o.as_mut() {
            Some((at, waiting)) if *at == id => waiting.push_str(text),
            _ => {
                self.send_words(&mut o);
                *o = Some((id, text.to_string()));
                self.outbox_ready.notify_one();
            }
        }
    }

    fn emit_item(&self, item: &Item) {
        self.tell_chat(json!({ "kind": "item", "item": item }));
    }

    pub fn emit_status(&self, g: &Inner) {
        self.tell_chat(
            json!({
                "kind": "status",
                "busy": g.busy,
                "unread": g.unread,
                "waitingForYou": !g.pending_perms.is_empty() || !g.questions.is_empty(),
                "selection": g.sel,
                "agentName": g.cfg.spoken_name(&g.sel.agent),
            }),
        );
    }

    fn emit_reset(&self, g: &Inner) {
        self.tell_chat(json!({ "kind": "reset", "snapshot": snapshot(g) }));
    }

    fn push(&self, g: &mut Inner, role: &str, text: String, meta: Value) -> u64 {
        let id = g.next_id;
        g.next_id += 1;
        let item = Item { id, role: role.into(), text, meta };
        self.emit_item(&item);
        g.items.push(item);
        // Keep memory bounded for very long chats.
        if g.items.len() > 400 {
            let drop = g.items.len() - 400;
            g.items.drain(0..drop);
        }
        id
    }

    fn update<F: FnOnce(&mut Item)>(&self, g: &mut Inner, id: u64, f: F) {
        if let Some(item) = g.items.iter_mut().rev().find(|i| i.id == id) {
            f(item);
            let copy = item.clone();
            self.emit_item(&copy);
        }
    }

    fn append_assistant(&self, g: &mut Inner, delta: &str) {
        match g.streaming {
            Some(id) => {
                // Send only the new text; the UI appends it. Re-sending the whole
                // message on every token made long replies cost O(n²).
                if let Some(item) = g.items.iter_mut().rev().find(|i| i.id == id) {
                    item.text.push_str(delta);
                    self.queue_words(id, delta);
                }
            }
            None => {
                let id = self.push(g, "assistant", delta.to_string(), Value::Null);
                g.streaming = Some(id);
            }
        }
    }

    fn finish_turn(&self, g: &mut Inner) {
        note_own_write(g);
        g.busy = false;
        g.streaming = None;
        if !g.chat_open {
            g.unread = true;
        }
        self.emit_status(g);
    }

    // ---------- selection ----------

    fn load_selection_history(&self, g: &mut Inner) {
        g.items.clear();
        g.streaming = None;
        g.tool_items.clear();
        g.pending_perms.clear();
        let sel = g.sel.clone();
        if sel.worktree.is_empty() || sel.conversation.is_empty() {
            return;
        }
        let kind = crate::setup::conversation_kind(&g.cfg, &sel.agent);
        let history = sessions::load_history(kind, &sel.worktree, &sel.conversation, 40);
        for h in history {
            let id = g.next_id;
            g.next_id += 1;
            g.items.push(Item { id, role: h.role, text: h.text, meta: json!({ "history": true }) });
        }
    }

    pub fn select(self: &Arc<Self>, sel: Selection) -> Snapshot {
        let mut g = lock(&self.inner);
        self.reselect(&mut g, sel);
        snapshot(&g)
    }

    /// Switch to another project, agent or conversation (`/new` and `/resume` too).
    fn reselect(self: &Arc<Self>, g: &mut Inner, sel: Selection) {
        if g.proc.is_some() {
            note_own_write(g);
        }
        self.stop_proc(g);
        g.busy = false;
        g.waiting.clear(); // they were for the conversation you left
        g.sel = sel;
        g.cfg.last = g.sel.clone();
        config::save(&g.cfg);
        self.load_selection_history(g);
        if !g.sel.conversation.is_empty() {
            let kind = crate::setup::conversation_kind(&g.cfg, &g.sel.agent);
            let mtime = sessions::conversation_mtime(kind, &g.sel.worktree, &g.sel.conversation).unwrap_or(0);
            let age_ms = now_ms().saturating_sub(mtime);
            if mtime == 0 || luna_wrote_last(mtime, g.own_writes.get(&g.sel.conversation).copied()) {
                // nothing to warn about: it's quiet, or the last word in it was Luna's
            } else if age_ms < 120_000 {
                self.push(g, "info", "This conversation was active in the last 2 minutes. If it's still open in Orca, close it there first, so the two don't write over each other.".into(), json!({ "warn": true }));
            } else if age_ms < 12 * 3_600_000 && crate::util::orca_running() {
                // Orca keeps agent sessions open in the background, so a quiet file can still be in use.
                self.push(g, "info", "Orca is open. If this conversation is also open in an Orca tab, close it there first, so the two don't write over each other.".into(), json!({ "warn": true }));
            }
        }
        self.emit_reset(g);
        // an ACP agent tells its own conversation's story: open it, and it plays it back
        if proto_of(&g.cfg, &g.sel.agent) == Proto::Acp && !g.sel.conversation.is_empty() {
            match self.spawn(g) {
                Ok(()) => self.acp_opening(g),
                Err(e) => {
                    self.push(g, "error", e, Value::Null);
                }
            }
        }
    }

    pub fn snapshot(&self) -> Snapshot {
        snapshot(&lock(&self.inner))
    }

    pub fn mark_read(&self) {
        let mut g = lock(&self.inner);
        if g.unread {
            g.unread = false;
            self.emit_status(&g);
        }
    }

    // ---------- process control ----------

    fn stop_proc(&self, g: &mut Inner) {
        g.generation += 1;
        if let Some(mut p) = g.proc.take() {
            drop(p.stdin.take()); // closing stdin asks both agents to exit cleanly
            std::thread::spawn(move || {
                for _ in 0..30 {
                    if let Ok(Some(_)) = p.child.try_wait() {
                        return;
                    }
                    std::thread::sleep(Duration::from_millis(100));
                }
                kill_tree(&mut p.child);
            });
        }
        g.busy = false;
        g.streaming = None;
        g.pending_perms.clear();
    }

    pub fn shutdown(&self) {
        let mut g = lock(&self.inner);
        g.generation += 1;
        if let Some(mut p) = g.proc.take() {
            drop(p.stdin.take());
            for _ in 0..20 {
                if let Ok(Some(_)) = p.child.try_wait() {
                    return;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            kill_tree(&mut p.child);
        }
    }

    fn spawn(self: &Arc<Self>, g: &mut Inner) -> Result<(), String> {
        let sel = g.sel.clone();
        if sel.worktree.is_empty() {
            return Err("Pick a project first.".into());
        }
        if !std::path::Path::new(&sel.worktree).is_dir() {
            return Err(format!("Folder not found: {}", sel.worktree));
        }
        let proto = proto_of(&g.cfg, &sel.agent);
        let options = g.cfg.options(&sel.agent);
        let opt = |k: &str| options.get(k).filter(|v| !v.is_empty());
        let mut args: Vec<String> = vec![];
        let cmd = match proto {
            Proto::OneShot => return Err("This agent runs one message at a time.".into()),
            Proto::Acp => {
                let def = self.custom_def(g)?;
                args = crate::util::split_args(&def.args);
                let mut c = Command::new(find_program(&def)?);
                c.env("NO_COLOR", "1");
                c
            }
            Proto::Pi | Proto::Claude => {
                let (name, path) = if proto == Proto::Pi { ("pi", &g.cfg.pi_path) } else { ("claude", &g.cfg.claude_path) };
                let exe = find_executable(name, path).ok_or_else(|| format!("Couldn't find `{name}`. Install it, or set its full path in Settings."))?;
                Command::new(exe)
            }
        };
        if proto == Proto::Pi {
            args.extend(["--mode", "rpc"].map(String::from));
            // what you chose before (provider and id apart: an id can hold a ':')
            if let Some((provider, model)) = opt("model").and_then(|m| m.split_once('/')) {
                args.extend(["--provider", provider, "--model", model].map(String::from));
            }
            if let Some(level) = opt("thinking") {
                args.extend(["--thinking".into(), level.clone()]);
            }
            if !sel.conversation.is_empty() {
                args.extend(["--session".into(), sel.conversation.clone()]);
            }
        } else if proto == Proto::Claude {
            args.extend(["-p", "--input-format", "stream-json", "--output-format", "stream-json", "--verbose", "--include-partial-messages"].map(String::from));
            match g.cfg.claude_permission_mode.as_str() {
                "bypass" => args.push("--dangerously-skip-permissions".into()),
                "acceptEdits" => args.extend(["--permission-mode", "acceptEdits", "--permission-prompt-tool", "stdio"].map(String::from)),
                _ => args.extend(["--permission-prompt-tool", "stdio"].map(String::from)),
            }
            for key in ["model", "effort"] {
                if let Some(v) = opt(key) {
                    args.extend([format!("--{key}"), v.clone()]);
                }
            }
            if !sel.conversation.is_empty() {
                args.extend(["--resume".into(), sel.conversation.clone()]);
            }
        }
        let mut child = start_piped(cmd, &args, &sel.worktree)
            .map_err(|e| format!("Couldn't start {}: {e}", g.cfg.agent_name(&sel.agent)))?;

        g.generation += 1;
        let gen = g.generation;
        let stdout = child.stdout.take().ok_or("no stdout")?;
        let stderr = child.stderr.take().ok_or("no stderr")?;
        let stdin = child.stdin.take();
        let stderr_tail = keep_tail(stderr);

        // stdout: one JSON record per line.
        {
            let me = self.clone();
            std::thread::spawn(move || {
                let mut r = BufReader::new(stdout);
                let mut line = Vec::new();
                loop {
                    line.clear();
                    match r.read_until(b'\n', &mut line) {
                        Ok(0) | Err(_) => break,
                        Ok(_) => {
                            if let Ok(v) = serde_json::from_slice::<Value>(line.trim_ascii()) {
                                me.on_record(gen, proto, v);
                            }
                        }
                    }
                }
                me.on_exit(gen);
            });
        }

        g.proc = Some(Proc { proto, child, stdin, stderr_tail });
        g.answers.clear();
        g.pi_acts.clear();
        g.claude_init = None;
        g.acp = Default::default();
        match proto {
            // which session file Pi is using, so it can be resumed later
            Proto::Pi => write_line(g, &json!({ "id": "luna-state", "type": "get_state" }))?,
            // what Claude Code can do: its commands and models
            Proto::Claude => write_line(g, &json!({ "type": "control_request", "request_id": "luna-init", "request": { "subtype": "initialize" } }))?,
            Proto::Acp => self.acp_start(g)?,
            Proto::OneShot => {}
        }
        Ok(())
    }

    /// The agent you added that's chosen now.
    fn custom_def(&self, g: &Inner) -> Result<CustomAgent, String> {
        let id = g.sel.agent.trim_start_matches("custom:");
        g.cfg.custom_agents.iter().find(|a| a.id == id).cloned().ok_or_else(|| "That agent was removed. Pick another one.".into())
    }

    /// Wait (up to `secs`) until the agent has said what `f` looks for.
    fn wait_for<T>(&self, secs: u64, mut f: impl FnMut(&mut Inner) -> Option<T>) -> Option<T> {
        let until = Instant::now() + Duration::from_secs(secs);
        let mut g = lock(&self.inner);
        loop {
            if let Some(v) = f(&mut g) {
                return Some(v);
            }
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return None;
            }
            g = self.heard.wait_timeout(g, left).map(|r| r.0).unwrap_or_else(|e| e.into_inner().0);
        }
    }

    /// Ask the agent something and wait for its answer (starting it if it isn't running).
    /// `write` sends the request with the id it's given.
    fn ask(self: &Arc<Self>, write: impl FnOnce(&mut Inner, &str) -> Result<(), String>) -> Result<Value, String> {
        let key = {
            let mut g = lock(&self.inner);
            if g.proc.is_none() {
                self.spawn(&mut g)?;
            }
            g.req_counter += 1;
            let key = format!("luna-q-{}", g.req_counter);
            write(&mut g, &key)?;
            key
        };
        self.wait_for(20, |g| g.answers.remove(&key)).ok_or_else(|| {
            let g = lock(&self.inner);
            format!("{} didn't answer in time.", g.cfg.spoken_name(&g.sel.agent))
        })
    }

    /// Your message (and anything you attached). While the agent is working it still goes:
    /// Pi takes it at once ("steer": before its next step), Claude Code queues it itself, and
    /// for the others Luna holds it until the reply is done.
    pub fn send(self: &Arc<Self>, text: String, files: Vec<Attachment>) -> Result<(), String> {
        let text = text.trim().to_string();
        if text.is_empty() && files.is_empty() {
            return Ok(());
        }
        let mut g = lock(&self.inner);
        let proto = proto_of(&g.cfg, &g.sel.agent);
        let names: Vec<&str> = files.iter().map(|f| f.name.as_str()).collect();
        let meta = if names.is_empty() { Value::Null } else { json!({ "files": names }) };
        let native = g.busy && g.proc.is_some() && command_in(&text).is_none() && matches!(proto, Proto::Pi | Proto::Claude);
        if g.busy && !native {
            let mut meta = meta;
            meta["queued"] = json!(true);
            let item = self.push(&mut g, "user", text.clone(), meta);
            g.waiting.push_back((text, files, item));
            return Ok(());
        }
        self.push(&mut g, "user", text.clone(), meta);
        let result = self.deliver(&mut g, proto, &text, &files);
        g.last_activity = Instant::now();
        self.emit_status(&g);
        result
    }

    /// Hand a message to the agent (starting it if need be); an error is said in the chat.
    fn deliver(self: &Arc<Self>, g: &mut Inner, proto: Proto, text: &str, files: &[Attachment]) -> Result<(), String> {
        let result = if proto == Proto::OneShot {
            self.run_custom(g, &with_paths(text, files, |_| false))
        } else if let Err(e) = if g.proc.is_none() { self.spawn(g) } else { Ok(()) } {
            Err(e)
        } else {
            match command_in(text) {
                // a command Luna carries out with the agent (Pi's built-ins, an ACP agent's settings)
                Some((name, arg)) if proto == Proto::Pi && PI_COMMANDS.iter().any(|c| c.0 == name) => self.pi_command(g, name, arg),
                Some((name, arg)) if proto == Proto::Acp && acp::setting(&g.acp, name).is_some() => self.acp_set(g, name, arg),
                // everything else is the agent's own: it runs it, skills and all
                command => {
                    if let (Proto::Claude, Some((name, arg))) = (proto, command) {
                        remember_claude_choice(g, name, arg);
                    }
                    let sent = self.prompt(g, proto, text, files);
                    if sent.is_err() {
                        self.stop_proc(g); // it stopped listening: start afresh next time
                    }
                    sent
                }
            }
        };
        if let Err(e) = &result {
            self.push(g, "error", e.clone(), Value::Null);
        }
        result
    }

    /// The reply is done: the next message you sent meanwhile goes now.
    fn send_waiting(self: &Arc<Self>, g: &mut Inner) {
        if g.busy {
            return;
        }
        let Some((text, files, item)) = g.waiting.pop_front() else { return };
        self.update(g, item, |i| {
            i.meta.as_object_mut().map(|m| m.remove("queued"));
        });
        let proto = proto_of(&g.cfg, &g.sel.agent);
        let _ = self.deliver(g, proto, &text, &files);
        g.last_activity = Instant::now();
        self.emit_status(g);
    }

    /// Your message, to the agent: its words, with pictures the way it takes them and files
    /// as where they are (it reads them itself).
    fn prompt(&self, g: &mut Inner, proto: Proto, text: &str, files: &[Attachment]) -> Result<(), String> {
        g.req_counter += 1;
        let steer = g.busy;
        let images: Vec<(String, String)> = files.iter().filter_map(Attachment::image).collect::<Result<_, _>>()?;
        let record = match proto {
            Proto::Pi => {
                let mut r = json!({ "id": format!("luna-{}{}", if steer { "steer-" } else { "" }, g.req_counter), "type": "prompt", "message": with_paths(text, files, Attachment::is_image) });
                if !images.is_empty() {
                    r["images"] = json!(images.iter().map(|(mime, data)| json!({ "type": "image", "data": data, "mimeType": mime })).collect::<Vec<_>>());
                }
                if steer {
                    r["streamingBehavior"] = json!("steer");
                }
                r
            }
            Proto::Acp => return self.acp_prompt(g, text, files).map(|_| g.busy = true),
            _ => {
                let words = with_paths(text, files, Attachment::is_image);
                let content = if images.is_empty() {
                    json!(words)
                } else {
                    let mut blocks = vec![json!({ "type": "text", "text": words })];
                    blocks.extend(images.iter().map(|(mime, data)| json!({ "type": "image", "source": { "type": "base64", "media_type": mime, "data": data } })));
                    json!(blocks)
                };
                json!({ "type": "user", "message": { "role": "user", "content": content } })
            }
        };
        write_line(g, &record).map_err(|e| format!("Couldn't talk to the agent ({e}). Try again."))?;
        g.busy = true;
        if !steer {
            g.streaming = None;
        }
        Ok(())
    }

    /// Everything you can type "/" for with the agent you're talking to, as it describes it:
    /// `{name, description, hint, choices?: [{value, name, detail}], current?}`.
    pub fn commands(self: &Arc<Self>) -> Result<Vec<Value>, String> {
        let proto = { let g = lock(&self.inner); proto_of(&g.cfg, &g.sel.agent) };
        match proto {
            Proto::Pi => self.pi_commands(),
            Proto::Claude => self.claude_commands(),
            Proto::Acp => self.acp_commands(),
            Proto::OneShot => Ok(vec![]),
        }
    }

    fn claude_commands(self: &Arc<Self>) -> Result<Vec<Value>, String> {
        {
            let mut g = lock(&self.inner);
            if g.proc.is_none() {
                self.spawn(&mut g)?;
            }
        }
        let init = self.wait_for(20, |g| g.claude_init.clone()).ok_or("Claude Code didn't list its commands in time.")?;
        let options = lock(&self.inner).cfg.options("claude");
        Ok(init["commands"].as_array().into_iter().flatten().map(|c| claude_command(c, &init, &options)).collect())
    }

    fn pi_commands(self: &Arc<Self>) -> Result<Vec<Value>, String> {
        let pi = |ty: &str| {
            let ty = ty.to_string();
            self.ask(move |g, id| write_line(g, &json!({ "id": id, "type": ty })))
                .and_then(|v| if v["success"].as_bool() == Some(true) { Ok(v["data"].clone()) } else { Err(v["error"].as_str().unwrap_or("Pi said no.").to_string()) })
        };
        let state = pi("get_state")?;
        let models = pi("get_available_models")?;
        let levels = pi("get_available_thinking_levels").unwrap_or(Value::Null);
        let own = pi("get_commands")?;
        let (cwd, conversation) = { let g = lock(&self.inner); (g.sel.worktree.clone(), g.sel.conversation.clone()) };
        let mut list: Vec<Value> = PI_COMMANDS
            .iter()
            .map(|(name, hint, description)| {
                let mut c = json!({ "name": name, "description": description, "hint": hint });
                let choices: Option<(Vec<Value>, String)> = match *name {
                    "model" => Some((
                        models["models"].as_array().into_iter().flatten().map(|m| json!({ "value": pi_model_id(m), "name": m["name"].as_str().unwrap_or(""), "detail": m["provider"] })).collect(),
                        pi_model_id(&state["model"]),
                    )),
                    "thinking" => Some((
                        levels["levels"].as_array().into_iter().flatten().map(|l| json!({ "value": l, "name": l })).collect(),
                        state["thinkingLevel"].as_str().unwrap_or("").to_string(),
                    )),
                    "resume" => Some((
                        sessions::list_conversations("pi", &cwd).into_iter().map(|c| json!({ "value": c.id, "name": c.title })).collect(),
                        conversation.clone(),
                    )),
                    _ => None,
                };
                if let Some((choices, current)) = choices {
                    c["choices"] = json!(choices);
                    c["current"] = json!(current);
                }
                c
            })
            .collect();
        for c in own["commands"].as_array().into_iter().flatten() {
            list.push(json!({ "name": c["name"], "description": c["description"].as_str().unwrap_or(""), "hint": "" }));
        }
        Ok(list)
    }

    /// One of Pi's built-in commands, as its RPC call; how it went comes back in `on_pi`.
    fn pi_command(self: &Arc<Self>, g: &mut Inner, name: &str, arg: &str) -> Result<(), String> {
        let sel = g.sel.clone();
        let rec = match (name, arg) {
            ("new", _) | ("resume", _) if name == "new" || !arg.is_empty() => {
                self.reselect(g, Selection { conversation: if name == "new" { String::new() } else { arg.to_string() }, ..sel });
                return Ok(());
            }
            ("resume", _) => return Err("Pick one: type /resume and choose a conversation.".into()),
            ("model", m) => {
                let (provider, model) = m.split_once('/').ok_or("Pick a model: type /model and choose one.")?;
                json!({ "type": "set_model", "provider": provider, "modelId": model })
            }
            ("thinking", "") => return Err("Pick a level: type /thinking and choose one.".into()),
            ("thinking", level) => json!({ "type": "set_thinking_level", "level": level }),
            ("compact", "") => json!({ "type": "compact" }),
            ("compact", how) => json!({ "type": "compact", "customInstructions": how }),
            ("name", "") => json!({ "type": "get_state" }),
            ("name", n) => json!({ "type": "set_session_name", "name": n }),
            ("session", _) => json!({ "type": "get_session_stats" }),
            ("copy", _) => json!({ "type": "get_last_assistant_text" }),
            ("export", "") => json!({ "type": "export_html" }),
            ("export", path) => json!({ "type": "export_html", "outputPath": path }),
            ("clone", _) => json!({ "type": "clone" }),
            _ => return Err(format!("Pi can't /{name} here.")),
        };
        g.req_counter += 1;
        let id = format!("luna-act-{}", g.req_counter);
        let mut rec = rec;
        rec["id"] = json!(id);
        write_line(g, &rec)?;
        g.pi_acts.insert(id, format!("{name} {arg}").trim().to_string());
        // compacting takes a while (it's a summary by the model)
        if name == "compact" {
            g.busy = true;
        }
        Ok(())
    }

    /// How one of Pi's built-in commands went.
    fn pi_command_done(&self, g: &mut Inner, act: &str, v: &Value) {
        let (name, arg) = act.split_once(' ').unwrap_or((act, ""));
        if v["success"].as_bool() != Some(true) {
            let why = v["error"].as_str().unwrap_or("Pi couldn't do that.").to_string();
            self.push(g, "error", why, Value::Null);
            if name == "compact" {
                self.finish_turn(g);
            }
            return;
        }
        let d = &v["data"];
        let mut meta = Value::Null;
        let said = match name {
            "model" => {
                remember_choice(g, "model", arg);
                format!("Pi uses {} from now on.", d["name"].as_str().unwrap_or(arg))
            }
            "thinking" => {
                remember_choice(g, "thinking", arg);
                format!("Pi thinks at {arg} from now on.")
            }
            "compact" => {
                self.finish_turn(g);
                match (d["tokensBefore"].as_u64(), d["estimatedTokensAfter"].as_u64()) {
                    (Some(a), Some(b)) => format!("Compacted the conversation: {} down to about {} tokens.", tokens(a), tokens(b)),
                    _ => "Compacted the conversation.".into(),
                }
            }
            "name" if arg.is_empty() => match d["sessionName"].as_str() {
                Some(n) => format!("This conversation is named \u{201c}{n}\u{201d}."),
                None => "This conversation has no name yet. Type /name and one to give it one.".into(),
            },
            "name" => format!("Named this conversation \u{201c}{arg}\u{201d}."),
            "session" => session_stats(d),
            "copy" => match d["text"].as_str() {
                Some(t) => {
                    meta = json!({ "copy": t });
                    "Copied the last reply.".into()
                }
                None => "There's no reply to copy yet.".into(),
            },
            "export" => format!("Saved the conversation to {}", d["path"].as_str().unwrap_or("a file")),
            "clone" if d["cancelled"] == true => "Pi didn't make the copy.".into(),
            "clone" => {
                // carry on in the copy: Pi says which file it is
                let _ = write_line(g, &json!({ "id": "luna-state", "type": "get_state" }));
                "Carrying on in a copy of this conversation.".into()
            }
            _ => return,
        };
        self.push(g, "info", said, meta);
    }

    pub fn interrupt(&self) {
        let mut g = lock(&self.inner);
        let Some(proto) = g.proc.as_ref().map(|p| p.proto) else { return };
        let rec = match proto {
            Proto::OneShot => {
                // one-shot agents: stopping means ending the process
                self.stop_proc(&mut g);
                self.push(&mut g, "info", "Stopped.".into(), Value::Null);
                return self.finish_turn(&mut g);
            }
            Proto::Acp => return self.acp_cancel(&mut g),
            Proto::Pi => json!({ "type": "abort" }),
            Proto::Claude => json!({ "type": "control_request", "request_id": format!("luna-int-{}", now_ms()), "request": { "subtype": "interrupt" } }),
        };
        if write_line(&mut g, &rec).is_err() {
            self.stop_proc(&mut g);
            self.emit_status(&g);
        }
    }

    pub fn answer_permission(&self, request_id: &str, decision: &str) -> Result<(), String> {
        let mut g = lock(&self.inner);
        let Some(how) = g.pending_perms.remove(request_id) else {
            return Err("That request has already been answered or expired.".into());
        };
        if how["acp"] == true {
            self.acp_answer(&mut g, &how, decision)?;
        } else {
            let (input, suggestions) = (&how["input"], &how["suggestions"]);
            let response = if decision == "deny" {
                json!({ "behavior": "deny", "message": "The user said no to this action from Luna." })
            } else if decision == "always" && suggestions.is_array() {
                json!({ "behavior": "allow", "updatedInput": input, "updatedPermissions": suggestions })
            } else {
                json!({ "behavior": "allow", "updatedInput": input })
            };
            write_line(&mut g, &json!({ "type": "control_response", "response": { "subtype": "success", "request_id": request_id, "response": response } }))?;
        }
        g.last_activity = Instant::now();
        let item_id = g.items.iter().rev().find(|i| i.role == "permission" && i.meta["requestId"] == request_id).map(|i| i.id);
        if let Some(id) = item_id {
            let status = if decision == "deny" { "denied" } else { "allowed" };
            self.update(&mut g, id, |i| i.meta["status"] = json!(status));
        }
        self.emit_status(&g);
        Ok(())
    }

    /// Run an agent you added yourself for one message, streaming what it prints.
    fn run_custom(self: &Arc<Self>, g: &mut Inner, text: &str) -> Result<(), String> {
        let sel = g.sel.clone();
        if sel.worktree.is_empty() || !std::path::Path::new(&sel.worktree).is_dir() {
            return Err("Pick a project first.".into());
        }
        let def = self.custom_def(g)?;
        let exe = find_program(&def)?;
        let mut args = crate::util::split_args(&def.args);
        for a in args.iter_mut() {
            *a = a.replace("{prompt}", text);
        }
        let mut cmd = Command::new(&exe);
        // plain output, no colours or pagers
        cmd.env("NO_COLOR", "1").env("TERM", "dumb").env("PAGER", "cat");
        let mut child = start_piped(cmd, &args, &sel.worktree).map_err(|e| format!("Couldn't start {}: {e}", def.name))?;
        g.generation += 1;
        let gen = g.generation;
        let stdout = child.stdout.take().ok_or("no stdout")?;
        let stderr = child.stderr.take().ok_or("no stderr")?;
        drop(child.stdin.take()); // the message is in its arguments: nothing to type in
        let stderr_tail = keep_tail(stderr);
        {
            let me = self.clone();
            std::thread::spawn(move || {
                let mut r = BufReader::new(stdout);
                let mut buf = [0u8; 2048];
                let mut pending: Vec<u8> = vec![];
                while let Ok(n) = r.read(&mut buf) {
                    if n == 0 {
                        break;
                    }
                    pending.extend_from_slice(&buf[..n]);
                    // pass on complete UTF-8 only; keep a split character for the next read
                    let valid = match std::str::from_utf8(&pending) {
                        Ok(_) => pending.len(),
                        Err(e) if e.error_len().is_none() => e.valid_up_to(),
                        Err(_) => pending.len(),
                    };
                    let chunk = String::from_utf8_lossy(&pending[..valid]).to_string();
                    pending.drain(..valid);
                    me.on_text(gen, &chunk);
                }
                if !pending.is_empty() {
                    me.on_text(gen, &String::from_utf8_lossy(&pending));
                }
                me.on_exit(gen);
            });
        }
        g.proc = Some(Proc { proto: Proto::OneShot, child, stdin: None, stderr_tail });
        g.busy = true;
        g.streaming = None;
        Ok(())
    }

    fn on_text(&self, gen: u64, chunk: &str) {
        let mut g = lock(&self.inner);
        if g.generation != gen {
            return;
        }
        let clean = crate::util::strip_ansi(chunk);
        if clean.is_empty() {
            return;
        }
        g.last_activity = Instant::now();
        // don't start a reply with blank lines
        if g.streaming.is_none() && clean.trim().is_empty() {
            return;
        }
        self.append_assistant(&mut g, &clean);
    }

    // ---------- reading agent output ----------

    fn on_exit(self: &Arc<Self>, gen: u64) {
        let mut g = lock(&self.inner);
        if g.generation != gen {
            return; // we stopped it on purpose
        }
        let Some(mut p) = g.proc.take() else { return };
        let code = p.child.wait().ok().and_then(|s| s.code());
        let tail = p.stderr_tail.lock().map(|t| t.clone()).unwrap_or_default();
        if p.proto == Proto::OneShot {
            // a one-shot agent finished its message
            let replied = g.streaming.is_some();
            if let Some(id) = g.streaming {
                self.update(&mut g, id, |i| i.text = i.text.trim_end().to_string());
            }
            if code != Some(0) || !replied {
                let detail = one_line(crate::util::strip_ansi(tail.trim()).trim(), 400);
                let msg = match (replied, detail.is_empty()) {
                    (true, true) => format!("The agent exited with code {}.", code.map(|c| c.to_string()).unwrap_or("?".into())),
                    (false, true) => "The agent finished without replying.".to_string(),
                    (_, false) => detail,
                };
                self.push(&mut g, if code == Some(0) { "info" } else { "error" }, msg, Value::Null);
            }
            self.finish_turn(&mut g);
            return self.send_waiting(&mut g);
        }
        let was_busy = g.busy;
        g.busy = false;
        g.streaming = None;
        g.pending_perms.clear();
        if was_busy || code.map(|c| c != 0).unwrap_or(false) {
            let detail = one_line(tail.trim(), 400);
            let msg = if detail.is_empty() {
                format!("The agent stopped unexpectedly (exit code {}).", code.map(|c| c.to_string()).unwrap_or("?".into()))
            } else {
                format!("The agent stopped: {detail}")
            };
            self.push(&mut g, "error", msg, Value::Null);
            if !g.chat_open {
                g.unread = true;
            }
        }
        self.emit_status(&g);
        self.send_waiting(&mut g);
    }

    fn on_record(self: &Arc<Self>, gen: u64, proto: Proto, v: Value) {
        let mut g = lock(&self.inner);
        if g.generation != gen {
            return;
        }
        g.last_activity = Instant::now();
        match proto {
            Proto::Pi => self.on_pi(&mut g, v),
            Proto::Claude => self.on_claude(&mut g, v),
            Proto::Acp => self.on_acp(&mut g, v),
            Proto::OneShot => {}
        }
        // whoever is waiting for what it said (see `wait_for`), and the message you sent meanwhile
        self.heard.notify_all();
        self.send_waiting(&mut g);
    }

    fn remember_conversation(&self, g: &mut Inner, id: String) {
        if id.is_empty() || g.sel.conversation == id {
            return;
        }
        g.sel.conversation = id;
        g.cfg.last = g.sel.clone();
        config::save(&g.cfg);
        self.emit_status(g);
    }

    fn on_claude(&self, g: &mut Inner, v: Value) {
        let ty = v.get("type").and_then(|t| t.as_str()).unwrap_or("");
        // Ignore output from sub-agents; only show the main conversation.
        let from_subagent = v.get("parent_tool_use_id").map(|p| !p.is_null()).unwrap_or(false);
        match ty {
            "system" => {
                if v.get("subtype").and_then(|s| s.as_str()) == Some("init") {
                    if let Some(id) = v.get("session_id").and_then(|s| s.as_str()) {
                        self.remember_conversation(g, id.to_string());
                    }
                }
            }
            "stream_event" if !from_subagent => {
                let ev = &v["event"];
                match ev.get("type").and_then(|t| t.as_str()).unwrap_or("") {
                    "message_start" | "content_block_stop" => g.streaming = None,
                    "content_block_start" => {
                        g.streaming = None;
                    }
                    "content_block_delta" if ev["delta"]["type"] == "text_delta" => {
                        if let Some(t) = ev["delta"]["text"].as_str() {
                            self.append_assistant(g, t);
                        }
                    }
                    _ => {}
                }
            }
            "assistant" if !from_subagent => {
                // the answer to one of its own commands (/context, /usage…) arrives whole
                let whole = v["message"]["model"] == "<synthetic>";
                if let Some(blocks) = v["message"]["content"].as_array() {
                    for b in blocks {
                        if whole && b["type"] == "text" {
                            if let Some(t) = b["text"].as_str().filter(|t| !t.trim().is_empty()) {
                                self.push(g, "assistant", t.to_string(), Value::Null);
                            }
                        } else if b["type"] == "tool_use" {
                            let name = b["name"].as_str().unwrap_or("tool");
                            let text = sessions::tool_summary(name, &b["input"]);
                            let id = self.push(g, "tool", text, Value::Null);
                            if let Some(tid) = b["id"].as_str() {
                                g.tool_items.insert(tid.to_string(), id);
                            }
                        }
                    }
                }
                g.streaming = None;
            }
            "user" if !from_subagent => {
                if let Some(blocks) = v["message"]["content"].as_array() {
                    for b in blocks {
                        if b["type"] == "tool_result" && b["is_error"].as_bool() == Some(true) {
                            if let Some(item_id) = b["tool_use_id"].as_str().and_then(|t| g.tool_items.get(t).copied()) {
                                self.update(g, item_id, |i| i.meta = json!({ "failed": true }));
                            }
                        }
                    }
                }
            }
            "control_request" => {
                let req = &v["request"];
                let request_id = v["request_id"].as_str().unwrap_or("").to_string();
                if req["subtype"] == "can_use_tool" && req["tool_name"] == "AskUserQuestion" {
                    // a question for you, not an approval: its answers go back with the "yes"
                    self.claude_question(g, &request_id, &req["input"]);
                } else if req["subtype"] == "can_use_tool" {
                    let tool = req["tool_name"].as_str().unwrap_or("tool");
                    let input = req.get("input").cloned().unwrap_or(json!({}));
                    let suggestions = req.get("permission_suggestions").cloned().unwrap_or(Value::Null);
                    let mut text = sessions::tool_summary(tool, &input);
                    if let Some(d) = req["description"].as_str().or(req["decision_reason"].as_str()) {
                        if !d.is_empty() && !text.contains(d) {
                            text = format!("{text}\n{}", one_line(d, 160));
                        }
                    }
                    g.pending_perms.insert(request_id.clone(), json!({ "input": input, "suggestions": suggestions }));
                    self.push(
                        g,
                        "permission",
                        text,
                        json!({ "requestId": request_id, "tool": tool, "status": "pending", "canAlways": suggestions.is_array() }),
                    );
                    g.streaming = None;
                    if !g.chat_open {
                        g.unread = true;
                    }
                    self.emit_status(g);
                } else {
                    let rec = json!({
                        "type": "control_response",
                        "response": { "subtype": "error", "request_id": request_id, "error": "Not supported by Luna" }
                    });
                    let _ = write_line(g, &rec);
                }
            }
            // what it said about itself when Luna asked (`initialize`): its commands and models
            "control_response" if v["response"]["request_id"] == "luna-init" => {
                g.claude_init = Some(v["response"]["response"].clone());
            }
            "control_cancel_request" => {
                if let Some(id) = v["request_id"].as_str() {
                    g.pending_perms.remove(id);
                }
            }
            "result" => {
                let is_error = v["is_error"].as_bool().unwrap_or(false);
                if is_error {
                    let msg = v["result"]
                        .as_str()
                        .map(String::from)
                        .or_else(|| {
                            v["errors"].as_array().map(|a| {
                                a.iter().filter_map(|e| e.as_str()).collect::<Vec<_>>().join("; ")
                            })
                        })
                        .filter(|s| !s.is_empty())
                        .unwrap_or_else(|| "Claude Code reported an error.".into());
                    self.push(g, "error", msg, Value::Null);
                }
                self.expire_permissions(g);
                self.finish_turn(g);
            }
            _ => {}
        }
    }

    fn expire_permissions(&self, g: &mut Inner) {
        self.expire_questions(g);
        g.pending_perms.clear();
        let ids: Vec<u64> = g
            .items
            .iter()
            .filter(|i| i.role == "permission" && i.meta["status"] == "pending")
            .map(|i| i.id)
            .collect();
        for id in ids {
            self.update(g, id, |i| i.meta["status"] = json!("expired"));
        }
    }

    fn on_pi(&self, g: &mut Inner, v: Value) {
        let ty = v.get("type").and_then(|t| t.as_str()).unwrap_or("");
        match ty {
            "response" => {
                let cmd = v["command"].as_str().unwrap_or("");
                let ok = v["success"].as_bool().unwrap_or(false);
                let id = v["id"].as_str().unwrap_or("").to_string();
                if cmd == "get_state" && ok {
                    if let Some(f) = v["data"]["sessionFile"].as_str() {
                        self.remember_conversation(g, f.to_string());
                    }
                }
                if id.starts_with("luna-q-") {
                    g.answers.insert(id, v);
                } else if let Some(act) = g.pi_acts.remove(&id) {
                    self.pi_command_done(g, &act, &v);
                } else if cmd == "prompt" && id.starts_with("luna-steer-") {
                    // a message sent while it worked: only a refusal needs saying
                    if !ok {
                        let msg = v["error"].as_str().unwrap_or("Pi didn't take that message.").to_string();
                        self.push(g, "error", msg, Value::Null);
                    }
                } else if cmd == "prompt" {
                    if !ok {
                        let msg = v["error"].as_str().unwrap_or("Pi rejected the message.").to_string();
                        self.push(g, "error", msg, Value::Null);
                        self.finish_turn(g);
                    } else if v["data"]["disposition"] == "handled" {
                        self.finish_turn(g);
                    }
                    // A new session's file appears after the first prompt; ask again.
                    let _ = write_line(g, &json!({ "id": "luna-state", "type": "get_state" }));
                }
            }
            "message_update" => {
                let e = &v["assistantMessageEvent"];
                match e["type"].as_str().unwrap_or("") {
                    "text_start" => g.streaming = None,
                    "text_delta" => {
                        if let Some(d) = e["delta"].as_str() {
                            self.append_assistant(g, d);
                        }
                    }
                    "text_end" => {
                        if let (Some(id), Some(c)) = (g.streaming, e["content"].as_str()) {
                            let c = c.to_string();
                            self.update(g, id, |i| i.text = c);
                        }
                        g.streaming = None;
                    }
                    _ => {}
                }
            }
            "message_end" => {
                let m = &v["message"];
                if m["role"] == "assistant" {
                    match m["stopReason"].as_str() {
                        Some("error") => {
                            let msg = m["errorMessage"].as_str().unwrap_or("Pi reported an error.").to_string();
                            self.push(g, "error", msg, Value::Null);
                        }
                        Some("aborted") => {
                            self.push(g, "info", "Stopped.".into(), Value::Null);
                        }
                        _ => {}
                    }
                }
                g.streaming = None;
            }
            "tool_execution_start" => {
                let name = v["toolName"].as_str().unwrap_or("tool");
                let text = sessions::tool_summary(name, &v["args"]);
                let id = self.push(g, "tool", text, Value::Null);
                if let Some(tid) = v["toolCallId"].as_str() {
                    g.tool_items.insert(tid.to_string(), id);
                }
                g.streaming = None;
            }
            "tool_execution_end" => {
                if v["isError"].as_bool() == Some(true) {
                    if let Some(item_id) = v["toolCallId"].as_str().and_then(|t| g.tool_items.get(t).copied()) {
                        self.update(g, item_id, |i| i.meta = json!({ "failed": true }));
                    }
                }
            }
            "auto_retry_end" => {
                if v["success"].as_bool() == Some(false) {
                    let msg = v["finalError"].as_str().unwrap_or("Pi gave up retrying.").to_string();
                    self.push(g, "error", msg, Value::Null);
                }
            }
            "agent_settled" => {
                self.expire_questions(g);
                self.finish_turn(g);
            }
            "extension_ui_request" => {
                match v["method"].as_str().unwrap_or("") {
                    "select" | "confirm" | "input" | "editor" => self.pi_question(g, &v),
                    // it puts words in your message box
                    "set_editor_text" => self.tell_chat(json!({ "kind": "draft", "text": v["text"] })),
                    "notify" => {
                        if let Some(m) = v["message"].as_str() {
                            self.push(g, "info", one_line(m, 300), Value::Null);
                        }
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }
}

/// Pi's built-in commands that work outside its own terminal: (name, what it takes, what
/// it does), in Pi's words. Each is carried out with Pi's RPC call for it.
const PI_COMMANDS: &[(&str, &str, &str)] = &[
    ("model", "[provider/model]", "Select a model"),
    ("thinking", "[level]", "Set the thinking level"),
    ("new", "", "Start a new session"),
    ("resume", "", "Resume another session"),
    ("name", "[name]", "Set the session display name, or show the current name when omitted"),
    ("session", "", "Show current session information and statistics"),
    ("compact", "[instructions]", "Compact the current context, optionally with custom instructions"),
    ("clone", "", "Duplicate the current session at its current position"),
    ("copy", "", "Copy the last assistant message"),
    ("export", "[path]", "Export the session as HTML"),
];

/// A command you typed: "/name what follows" -> ("name", "what follows").
fn command_in(text: &str) -> Option<(&str, &str)> {
    let rest = text.strip_prefix('/')?;
    let (name, arg) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
    (!name.is_empty()).then(|| (name, arg.trim()))
}

/// Keep a choice you made with the agent's own command, so it's the same next time.
fn remember_choice(g: &mut Inner, key: &str, value: &str) {
    let agent = g.sel.agent.clone();
    g.cfg.agent_options.entry(agent).or_default().insert(key.to_string(), value.to_string());
    config::save(&g.cfg);
}

/// Claude Code keeps /model and /effort for the session; Luna keeps them for next time
/// too, once she knows them to be among its own choices.
fn remember_claude_choice(g: &mut Inner, name: &str, arg: &str) {
    let Some(init) = g.claude_init.clone() else { return };
    let known = init["commands"].as_array().into_iter().flatten().find(|c| c["name"] == name).map(|c| claude_command(c, &init, &Default::default()));
    if known.map(|c| c["choices"].as_array().into_iter().flatten().any(|o| o["value"] == arg)).unwrap_or(false) && ["model", "effort"].contains(&name) {
        remember_choice(g, name, arg);
    }
}

/// One of Claude Code's commands for the "/" list: its own name, words and argument hint,
/// with the choices it offers (its models; or options written `[a|b|c]`).
fn claude_command(c: &Value, init: &Value, options: &std::collections::BTreeMap<String, String>) -> Value {
    let name = c["name"].as_str().unwrap_or("");
    let hint = c["argumentHint"].as_str().unwrap_or("");
    let mut out = json!({ "name": name, "description": c["description"].as_str().unwrap_or(""), "hint": hint });
    let choices: Vec<Value> = if name == "model" {
        init["models"].as_array().into_iter().flatten().map(|m| json!({ "value": m["value"], "name": m["displayName"], "detail": m["description"] })).collect()
    } else {
        hint_choices(hint).into_iter().map(|v| json!({ "value": v, "name": v })).collect()
    };
    if !choices.is_empty() {
        out["choices"] = json!(choices);
        let current = options.get(name).cloned().unwrap_or_else(|| if name == "model" { "default".into() } else { String::new() });
        out["current"] = json!(current);
    }
    out
}

/// "[low|medium|high]" -> its options; anything else (free text) -> none.
fn hint_choices(hint: &str) -> Vec<&str> {
    let inner = hint.trim().strip_prefix('[').and_then(|h| h.strip_suffix(']')).unwrap_or("");
    let parts: Vec<&str> = inner.split('|').map(str::trim).collect();
    if parts.len() > 1 && parts.iter().all(|p| !p.is_empty() && !p.contains([' ', '<', '['])) { parts } else { vec![] }
}

/// A Pi model's id as Pi takes it: "provider/model".
fn pi_model_id(m: &Value) -> String {
    match (m["provider"].as_str(), m["id"].as_str()) {
        (Some(p), Some(id)) => format!("{p}/{id}"),
        _ => String::new(),
    }
}

/// 150000 -> "150k".
fn tokens(n: u64) -> String {
    if n >= 1000 { format!("{}k", (n + 500) / 1000) } else { n.to_string() }
}

/// Pi's /session, in a few lines.
fn session_stats(d: &Value) -> String {
    let n = |k: &str| d[k].as_u64().unwrap_or(0);
    let mut lines = vec![format!("{} messages from you, {} replies, {} tool calls.", n("userMessages"), n("assistantMessages"), n("toolCalls"))];
    if let Some(t) = d["tokens"]["total"].as_u64() {
        let cost = d["cost"].as_f64().map(|c| format!(" · ${c:.2}")).unwrap_or_default();
        lines.push(format!("{} tokens{cost}.", tokens(t)));
    }
    if let (Some(used), Some(window)) = (d["contextUsage"]["tokens"].as_u64(), d["contextUsage"]["contextWindow"].as_u64()) {
        lines.push(format!("Context: {} of {} used.", tokens(used), tokens(window)));
    }
    lines.join("\n")
}

/// The program of an agent you added (one installed since Luna started is found too).
fn find_program(def: &CustomAgent) -> Result<std::path::PathBuf, String> {
    crate::setup::refresh_path();
    crate::util::find_command(&def.command).ok_or_else(|| format!("{} isn't installed yet. Install it from Settings › Your agents.", def.name))
}

/// Luna's agent has (just) written to the conversation it's in.
fn note_own_write(g: &mut Inner) {
    if !g.sel.conversation.is_empty() {
        let c = g.sel.conversation.clone();
        g.own_writes.insert(c, now_ms());
    }
}

/// The last change to a conversation was Luna's own agent (so it isn't open in Orca because
/// of it). A few seconds' leeway covers the agent finishing its write as it stops.
fn luna_wrote_last(mtime: u64, own: Option<u64>) -> bool {
    own.map(|o| mtime <= o + 3_000).unwrap_or(false)
}

fn snapshot(g: &Inner) -> Snapshot {
    Snapshot {
        selection: g.sel.clone(),
        items: g.items.clone(),
        busy: g.busy,
        running: g.proc.is_some(),
        unread: g.unread,
        agent_name: g.cfg.spoken_name(&g.sel.agent),
    }
}

/// Start an agent's program in the project, talking over pipes, with no console window.
fn start_piped(mut cmd: Command, args: &[String], cwd: &str) -> std::io::Result<Child> {
    as_plain_process(&mut cmd);
    cmd.args(args).current_dir(cwd).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    hide_console(&mut cmd);
    cmd.spawn()
}

/// What a program says on its error output: the last few KB, for telling you what went wrong.
fn keep_tail(stderr: std::process::ChildStderr) -> Arc<Mutex<String>> {
    let tail = Arc::new(Mutex::new(String::new()));
    let t2 = tail.clone();
    std::thread::spawn(move || {
        let mut r = BufReader::new(stderr);
        let mut buf = [0u8; 4096];
        while let Ok(n) = r.read(&mut buf) {
            if n == 0 {
                break;
            }
            let mut t = t2.lock().unwrap_or_else(|e| e.into_inner());
            t.push_str(&String::from_utf8_lossy(&buf[..n]));
            if t.len() > 4000 {
                let cut = (t.len() - 4000..t.len()).find(|i| t.is_char_boundary(*i)).unwrap_or(t.len());
                t.drain(..cut);
            }
        }
    });
    tail
}

fn write_line(g: &mut Inner, v: &Value) -> Result<(), String> {
    let p = g.proc.as_mut().ok_or("The agent isn't running.")?;
    let stdin = p.stdin.as_mut().ok_or("The agent's input is closed.")?;
    let mut s = serde_json::to_string(v).map_err(|e| e.to_string())?;
    s.push('\n');
    stdin.write_all(s.as_bytes()).map_err(|e| e.to_string())?;
    stdin.flush().map_err(|e| e.to_string())
}

/// If Luna was started from an Orca terminal it inherited that pane's ORCA_* identity.
/// Orca's Claude hooks and Pi extension would then report our agent as that Orca tab
/// (and Claude's hook could even weigh in on approvals). Start agents as plain processes.
fn as_plain_process(cmd: &mut Command) {
    for (key, _) in std::env::vars_os() {
        let k = key.to_string_lossy().to_ascii_uppercase();
        if k.starts_with("ORCA_") || k == "CLAUDECODE" || k == "CLAUDE_CODE_ENTRYPOINT" {
            cmd.env_remove(&key);
        }
    }
}

/// Kill the agent and anything it started (on Windows `claude.cmd`/`pi.cmd` run through cmd.exe).
fn kill_tree(child: &mut Child) {
    #[cfg(windows)]
    {
        let mut cmd = Command::new("taskkill");
        cmd.args(["/PID", &child.id().to_string(), "/T", "/F"]);
        hide_console(&mut cmd);
        let _ = cmd.output();
    }
    let _ = child.kill();
    let _ = child.wait();
}

/// Claude Code's skills (`skills/<name>/SKILL.md`) and custom commands (`commands/**.md`),
#[cfg(test)]
mod own_write_tests {
    use super::luna_wrote_last;

    #[test]
    fn her_own_writes_never_look_like_orca() {
        let t = 1_000_000;
        // nothing of hers in it: someone else's
        assert!(!luna_wrote_last(t, None));
        // her agent's last write, even as it stopped a moment later
        assert!(luna_wrote_last(t, Some(t)));
        assert!(luna_wrote_last(t + 2_000, Some(t)));
        // changed after she'd finished: someone else (Orca, a terminal)
        assert!(!luna_wrote_last(t + 30_000, Some(t)));
    }
}

#[cfg(test)]
mod outbox_tests {
    use super::*;

    #[test]
    fn a_replys_words_go_together_and_in_order() {
        let got: Arc<Mutex<Vec<Value>>> = Arc::default();
        let sink = got.clone();
        let a = Agent::new(Box::new(move |_, v| sink.lock().unwrap().push(v)), Config::default());
        {
            let mut g = lock(&a.inner);
            a.append_assistant(&mut g, "Hel"); // the reply's first words make its bubble
            for w in ["lo", ", ", "there", "!"] {
                a.append_assistant(&mut g, w);
            }
            g.busy = false;
            a.emit_status(&g); // the turn ends straight after
        }
        let kinds: Vec<String> = got.lock().unwrap().iter().map(|v| v["kind"].as_str().unwrap_or("").to_string()).collect();
        let evs = got.lock().unwrap().clone();
        let at = kinds.iter().position(|k| k == "delta").expect("words were sent");
        // four pieces, one message, before the status
        assert_eq!(kinds.iter().filter(|k| *k == "delta").count(), 1);
        assert_eq!(evs[at]["text"], "lo, there!");
        assert!(at < kinds.iter().rposition(|k| k == "status").unwrap());
        // and words left waiting go on their own a frame later
        {
            let mut g = lock(&a.inner);
            a.append_assistant(&mut g, " More.");
        }
        std::thread::sleep(Duration::from_millis(120));
        let last = got.lock().unwrap().last().cloned().unwrap();
        assert_eq!((last["kind"].as_str(), last["text"].as_str()), (Some("delta"), Some(" More.")));
    }
}
