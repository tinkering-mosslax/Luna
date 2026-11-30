//! Runs Claude Code or Pi as a hidden background process and turns their output
//! into chat bubbles.
//!
//! Claude Code: `claude -p --input-format stream-json --output-format stream-json ...`
//!   approvals arrive as `control_request` / `can_use_tool` and are answered with
//!   `control_response` (same channel the official Agent SDK uses).
//! Pi: `pi --mode rpc` with JSON commands on stdin and events on stdout.
//!
//! The process only lives while you're chatting; after a few idle minutes it is
//! closed to free memory, and the next message resumes the same conversation.

use crate::config::{self, Config, Selection};
use crate::sessions;
use crate::util::{find_executable, hide_console, now_ms, one_line};
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::HashMap;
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

struct Proc {
    kind: String,
    /// When it started (an agent you added: to find the conversation it made).
    started_ms: u64,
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
    pending_perms: HashMap<String, (Value, Value)>,
    pub unread: bool,
    pub chat_open: bool,
    last_activity: Instant,
    req_counter: u64,
    /// What Pi says it can run (skills, prompt templates, extension commands), once asked.
    pi_commands: Option<Vec<Value>>,
    /// Pi's models (each {id: "provider/model", name, detail}), once asked, and the one it uses.
    pi_models: Option<Vec<Value>>,
    pi_model_now: String,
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
                unread: false,
                chat_open: false,
                last_activity: Instant::now(),
                req_counter: 0,
                pi_commands: None,
                pi_models: None,
                pi_model_now: String::new(),
                own_writes: HashMap::new(),
            }),
            emit,
            outbox: Mutex::new(None),
            outbox_ready: std::sync::Condvar::new(),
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
                "waitingForYou": !g.pending_perms.is_empty(),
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

    pub fn select(&self, sel: Selection) -> Snapshot {
        let mut g = lock(&self.inner);
        if g.proc.is_some() {
            note_own_write(&mut g);
        }
        self.stop_proc(&mut g);
        g.busy = false;
        g.sel = sel;
        g.cfg.last = g.sel.clone();
        config::save(&g.cfg);
        self.load_selection_history(&mut g);
        if !g.sel.conversation.is_empty() {
            let kind = crate::setup::conversation_kind(&g.cfg, &g.sel.agent);
            let mtime = sessions::conversation_mtime(kind, &g.sel.worktree, &g.sel.conversation).unwrap_or(0);
            let age_ms = now_ms().saturating_sub(mtime);
            if mtime == 0 || luna_wrote_last(mtime, g.own_writes.get(&g.sel.conversation).copied()) {
                // nothing to warn about: it's quiet, or the last word in it was Luna's
            } else if age_ms < 120_000 {
                self.push(&mut g, "info", "This conversation was active in the last 2 minutes. If it's still open in Orca, close it there first, so the two don't write over each other.".into(), json!({ "warn": true }));
            } else if age_ms < 12 * 3_600_000 && crate::util::orca_running() {
                // Orca keeps agent sessions open in the background, so a quiet file can still be in use.
                self.push(&mut g, "info", "Orca is open. If this conversation is also open in an Orca tab, close it there first, so the two don't write over each other.".into(), json!({ "warn": true }));
            }
        }
        self.emit_reset(&g);
        snapshot(&g)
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
        if sel.agent.starts_with("custom:") {
            return Err("This agent runs one message at a time.".into());
        }
        let (exe_name, override_path) = match sel.agent.as_str() {
            "pi" => ("pi", g.cfg.pi_path.clone()),
            _ => ("claude", g.cfg.claude_path.clone()),
        };
        let exe = find_executable(exe_name, &override_path).ok_or_else(|| {
            format!("Couldn't find `{exe_name}`. Install it, or set its full path in Settings.")
        })?;

        let mut args: Vec<String> = vec![];
        if sel.agent == "pi" {
            args.extend(["--mode", "rpc"].map(String::from));
            // the model you chose with /model (provider and id apart: an id can hold a ':')
            if let Some((provider, model)) = g.cfg.pi_model.split_once('/') {
                args.extend(["--provider", provider, "--model", model].map(String::from));
            }
            if !sel.conversation.is_empty() {
                args.push("--session".into());
                args.push(sel.conversation.clone());
            }
        } else {
            args.extend(
                ["-p", "--input-format", "stream-json", "--output-format", "stream-json", "--verbose", "--include-partial-messages"]
                    .map(String::from),
            );
            match g.cfg.claude_permission_mode.as_str() {
                "bypass" => args.push("--dangerously-skip-permissions".into()),
                "acceptEdits" => {
                    args.extend(["--permission-mode", "acceptEdits", "--permission-prompt-tool", "stdio"].map(String::from))
                }
                _ => args.extend(["--permission-prompt-tool", "stdio"].map(String::from)),
            }
            if !g.cfg.claude_model.is_empty() {
                args.push("--model".into());
                args.push(g.cfg.claude_model.clone());
            }
            if !sel.conversation.is_empty() {
                args.push("--resume".into());
                args.push(sel.conversation.clone());
            }
        }

        let mut child = start_piped(Command::new(&exe), &args, &sel.worktree).map_err(|e| format!("Couldn't start {}: {e}", exe.display()))?;

        g.generation += 1;
        let gen = g.generation;
        let stdout = child.stdout.take().ok_or("no stdout")?;
        let stderr = child.stderr.take().ok_or("no stderr")?;
        let stdin = child.stdin.take();
        let stderr_tail = keep_tail(stderr);

        // stdout: one JSON record per line.
        {
            let me = self.clone();
            let kind = sel.agent.clone();
            std::thread::spawn(move || {
                let mut r = BufReader::new(stdout);
                let mut line = Vec::new();
                loop {
                    line.clear();
                    match r.read_until(b'\n', &mut line) {
                        Ok(0) | Err(_) => break,
                        Ok(_) => {
                            let s = String::from_utf8_lossy(&line);
                            let s = s.trim();
                            if s.is_empty() {
                                continue;
                            }
                            if let Ok(v) = serde_json::from_str::<Value>(s) {
                                me.on_record(gen, &kind, v);
                            }
                        }
                    }
                }
                me.on_exit(gen);
            });
        }

        g.proc = Some(Proc { kind: sel.agent.clone(), started_ms: now_ms(), child, stdin, stderr_tail });
        g.pi_commands = None;
        g.pi_models = None;
        g.pi_model_now.clear();
        if sel.agent == "pi" {
            // Ask Pi which session file it is using, so we can resume it later.
            let _ = write_line(g, &json!({ "id": "luna-state", "type": "get_state" }));
        }
        Ok(())
    }

    pub fn send(self: &Arc<Self>, text: String) -> Result<(), String> {
        let text = text.trim().to_string();
        if text.is_empty() {
            return Ok(());
        }
        let mut g = lock(&self.inner);
        if g.busy {
            return Err("Still working · press Stop first".into());
        }
        if g.sel.agent.starts_with("custom:") {
            self.push(&mut g, "user", text.clone(), Value::Null);
            if let Err(e) = self.run_custom(&mut g, &text) {
                self.push(&mut g, "error", e.clone(), Value::Null);
                self.emit_status(&g);
                return Err(e);
            }
            g.busy = true;
            g.streaming = None;
            g.last_activity = Instant::now();
            self.emit_status(&g);
            return Ok(());
        }
        if g.proc.is_none() {
            if let Err(e) = self.spawn(&mut g) {
                self.push(&mut g, "error", e.clone(), Value::Null);
                return Err(e);
            }
        }
        self.push(&mut g, "user", text.clone(), Value::Null);
        g.req_counter += 1;
        let record = if g.proc.as_ref().map(|p| p.kind.as_str()) == Some("pi") {
            json!({ "id": format!("luna-{}", g.req_counter), "type": "prompt", "message": text })
        } else {
            json!({ "type": "user", "message": { "role": "user", "content": text } })
        };
        if let Err(e) = write_line(&mut g, &record) {
            self.stop_proc(&mut g);
            let msg = format!("Couldn't talk to the agent ({e}). Try again.");
            self.push(&mut g, "error", msg.clone(), Value::Null);
            self.emit_status(&g);
            return Err(msg);
        }
        g.busy = true;
        g.streaming = None;
        g.last_activity = Instant::now();
        self.emit_status(&g);
        Ok(())
    }

    /// The skills and commands you can run here by typing "/" (what the agent itself
    /// reports for Pi; Claude Code's skill and command folders for Claude).
    pub fn commands(self: &Arc<Self>) -> Result<Vec<Value>, String> {
        let (agent, cwd) = {
            let g = lock(&self.inner);
            (g.sel.agent.clone(), g.sel.worktree.clone())
        };
        match agent.as_str() {
            "pi" => {
                {
                    let mut g = lock(&self.inner);
                    if let Some(c) = &g.pi_commands {
                        return Ok(c.clone());
                    }
                    if g.proc.is_none() {
                        self.spawn(&mut g)?;
                    }
                    write_line(&mut g, &json!({ "id": "luna-commands", "type": "get_commands" }))?;
                }
                // Pi answers within a moment (a little longer if it was just started)
                for _ in 0..120 {
                    std::thread::sleep(Duration::from_millis(50));
                    if let Some(c) = &lock(&self.inner).pi_commands {
                        return Ok(c.clone());
                    }
                }
                Err("Pi didn't list its skills in time.".into())
            }
            "claude" => Ok(claude_commands(std::path::Path::new(&cwd), dirs::home_dir().as_deref())),
            _ => Ok(vec![]),
        }
    }

    /// The models the chosen agent can use, and the one it's using ("" = its default).
    pub fn models(self: &Arc<Self>) -> Result<Value, String> {
        let agent = lock(&self.inner).sel.agent.clone();
        match agent.as_str() {
            "claude" => {
                let now = lock(&self.inner).cfg.claude_model.clone();
                // Claude Code's names for its models: each always means the latest of its kind
                let models: Vec<Value> = CLAUDE_MODELS.iter().map(|(id, name, detail)| json!({ "id": id, "name": name, "detail": detail })).collect();
                Ok(json!({ "current": if now.is_empty() { "default".to_string() } else { now }, "models": models }))
            }
            "pi" => {
                {
                    let mut g = lock(&self.inner);
                    if g.pi_models.is_none() {
                        if g.proc.is_none() {
                            self.spawn(&mut g)?;
                        }
                        write_line(&mut g, &json!({ "id": "luna-models", "type": "get_available_models" }))?;
                    }
                }
                for _ in 0..160 {
                    {
                        let g = lock(&self.inner);
                        if let Some(m) = &g.pi_models {
                            let now = if g.pi_model_now.is_empty() { g.cfg.pi_model.clone() } else { g.pi_model_now.clone() };
                            return Ok(json!({ "current": now, "models": m }));
                        }
                    }
                    std::thread::sleep(Duration::from_millis(50));
                }
                Err("Pi didn't list its models in time.".into())
            }
            _ => Err("Choose this agent's model in its own settings.".into()),
        }
    }

    /// Use another model from now on (and next time too). Pi switches on the spot; Claude
    /// Code starts again on it with your next message, in the same conversation.
    pub fn set_model(&self, id: &str) -> Result<(), String> {
        let mut g = lock(&self.inner);
        if g.busy {
            return Err("Still working · change the model once she's done".into());
        }
        match g.sel.agent.clone().as_str() {
            "claude" => {
                let name = CLAUDE_MODELS.iter().find(|m| m.0 == id).map(|m| m.1).ok_or("Claude Code doesn't have that model.")?;
                g.cfg.claude_model = if id == "default" { String::new() } else { id.to_string() };
                config::save(&g.cfg);
                self.stop_proc(&mut g);
                self.push(&mut g, "info", format!("Claude Code uses {name} from now on."), Value::Null);
                self.emit_status(&g);
            }
            "pi" => {
                let (provider, model) = id.split_once('/').ok_or("Pi doesn't have that model.")?;
                g.cfg.pi_model = id.to_string();
                config::save(&g.cfg);
                if g.proc.is_some() {
                    // Pi answers with the model (or why not), and Luna says so then
                    write_line(&mut g, &json!({ "id": "luna-set-model", "type": "set_model", "provider": provider, "modelId": model }))?;
                } else {
                    let name = model_name(g.pi_models.as_deref(), id);
                    g.pi_model_now = id.to_string();
                    self.push(&mut g, "info", format!("Pi uses {name} from now on."), Value::Null);
                }
            }
            _ => return Err("Choose this agent's model in its own settings.".into()),
        }
        Ok(())
    }

    pub fn interrupt(&self) {
        let mut g = lock(&self.inner);
        if g.proc.is_none() {
            return;
        }
        if g.proc.as_ref().map(|p| p.kind.starts_with("custom:")).unwrap_or(false) {
            // one-shot agents: stopping means ending the process
            self.stop_proc(&mut g);
            self.push(&mut g, "info", "Stopped.".into(), Value::Null);
            self.finish_turn(&mut g);
            return;
        }
        let is_pi = g.proc.as_ref().map(|p| p.kind == "pi").unwrap_or(false);
        let rec = if is_pi {
            json!({ "type": "abort" })
        } else {
            json!({ "type": "control_request", "request_id": format!("luna-int-{}", now_ms()), "request": { "subtype": "interrupt" } })
        };
        if write_line(&mut g, &rec).is_err() {
            self.stop_proc(&mut g);
            self.emit_status(&g);
        }
    }

    pub fn answer_permission(&self, request_id: &str, decision: &str) -> Result<(), String> {
        let mut g = lock(&self.inner);
        let Some((input, suggestions)) = g.pending_perms.remove(request_id) else {
            return Err("That request has already been answered or expired.".into());
        };
        let response = if decision == "deny" {
            json!({ "behavior": "deny", "message": "The user said no to this action from Luna." })
        } else if decision == "always" && suggestions.is_array() {
            json!({ "behavior": "allow", "updatedInput": input, "updatedPermissions": suggestions })
        } else {
            json!({ "behavior": "allow", "updatedInput": input })
        };
        let rec = json!({
            "type": "control_response",
            "response": { "subtype": "success", "request_id": request_id, "response": response }
        });
        write_line(&mut g, &rec)?;
        g.last_activity = Instant::now();
        let item_id = g
            .items
            .iter()
            .rev()
            .find(|i| i.role == "permission" && i.meta.get("requestId").and_then(|r| r.as_str()) == Some(request_id))
            .map(|i| i.id);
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
        let id = sel.agent.trim_start_matches("custom:");
        let def = g
            .cfg
            .custom_agents
            .iter()
            .find(|a| a.id == id)
            .cloned()
            .ok_or("That agent was removed. Pick another one.")?;
        // a tool installed since Luna started is found too
        crate::setup::refresh_path();
        let exe = crate::util::find_command(&def.command)
            .ok_or_else(|| format!("{} isn't installed yet. Install it from Settings → Your agents.", def.name))?;
        let mut args = crate::util::split_args(&def.args);
        // Codex keeps conversations: carry on with the one you're in. `resume <id>` goes
        // after Codex's own options and right before your message (it takes no options).
        if crate::setup::program(&def) == "codex" && !sel.conversation.is_empty() && args.first().map(|a| a == "exec").unwrap_or(false) {
            let at = args.iter().position(|a| a.contains("{prompt}")).unwrap_or(args.len());
            args.splice(at..at, ["resume".to_string(), sel.conversation.clone()]);
        }
        let via_stdin = !args.iter().any(|a| a.contains("{prompt}"));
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
        let mut stdin = child.stdin.take();
        if let Some(si) = stdin.as_mut() {
            if via_stdin {
                let _ = si.write_all(text.as_bytes());
                let _ = si.write_all(b"\n");
            }
        }
        drop(stdin); // nothing more to say: close input so the agent knows the message is complete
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
        g.proc = Some(Proc { kind: sel.agent.clone(), started_ms: now_ms(), child, stdin: None, stderr_tail });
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

    fn on_exit(&self, gen: u64) {
        let mut g = lock(&self.inner);
        if g.generation != gen {
            return; // we stopped it on purpose
        }
        let Some(mut p) = g.proc.take() else { return };
        let code = p.child.wait().ok().and_then(|s| s.code());
        let tail = p.stderr_tail.lock().map(|t| t.clone()).unwrap_or_default();
        if p.kind.starts_with("custom:") {
            // a one-shot agent finished its message
            let replied = g.streaming.is_some();
            if let Some(id) = g.streaming {
                self.update(&mut g, id, |i| i.text = i.text.trim_end().to_string());
            }
            // its first message started a conversation (Codex): keep going in that one
            if code == Some(0) && g.sel.conversation.is_empty() && crate::setup::conversation_kind(&g.cfg, &p.kind) == "codex" {
                if let Some(id) = sessions::newest_codex_conversation(&g.sel.worktree, p.started_ms) {
                    self.remember_conversation(&mut g, id);
                }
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
            return;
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
    }

    fn on_record(&self, gen: u64, kind: &str, v: Value) {
        let mut g = lock(&self.inner);
        if g.generation != gen {
            return;
        }
        g.last_activity = Instant::now();
        if kind == "pi" {
            self.on_pi(&mut g, v);
        } else {
            self.on_claude(&mut g, v);
        }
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
                if let Some(blocks) = v["message"]["content"].as_array() {
                    for b in blocks {
                        if b["type"] == "tool_use" {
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
                if req["subtype"] == "can_use_tool" {
                    let tool = req["tool_name"].as_str().unwrap_or("tool");
                    let input = req.get("input").cloned().unwrap_or(json!({}));
                    let suggestions = req.get("permission_suggestions").cloned().unwrap_or(Value::Null);
                    let mut text = sessions::tool_summary(tool, &input);
                    if let Some(d) = req["description"].as_str().or(req["decision_reason"].as_str()) {
                        if !d.is_empty() && !text.contains(d) {
                            text = format!("{text}\n{}", one_line(d, 160));
                        }
                    }
                    g.pending_perms.insert(request_id.clone(), (input, suggestions.clone()));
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
                if cmd == "get_commands" && ok {
                    g.pi_commands = Some(v["data"]["commands"].as_array().cloned().unwrap_or_default());
                } else if cmd == "get_available_models" && ok {
                    g.pi_models = Some(v["data"]["models"].as_array().map(|a| a.iter().map(pi_model).collect()).unwrap_or_default());
                } else if cmd == "set_model" {
                    if ok {
                        g.pi_model_now = pi_model(&v["data"])["id"].as_str().unwrap_or("").to_string();
                        let name = pi_model(&v["data"])["name"].as_str().unwrap_or("that model").to_string();
                        self.push(g, "info", format!("Pi uses {name} from now on."), Value::Null);
                    } else {
                        // not saved after all: Pi keeps the one it had
                        g.cfg.pi_model = g.pi_model_now.clone();
                        config::save(&g.cfg);
                        let why = v["error"].as_str().unwrap_or("Pi couldn't switch to that model.").to_string();
                        self.push(g, "error", why, Value::Null);
                    }
                } else if cmd == "get_state" && ok {
                    if let Some(f) = v["data"]["sessionFile"].as_str() {
                        self.remember_conversation(g, f.to_string());
                    }
                    if v["data"]["model"].is_object() {
                        g.pi_model_now = pi_model(&v["data"]["model"])["id"].as_str().unwrap_or("").to_string();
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
            "agent_settled" => self.finish_turn(g),
            "extension_ui_request" => {
                let id = v["id"].as_str().unwrap_or("").to_string();
                match v["method"].as_str().unwrap_or("") {
                    "select" | "confirm" | "input" | "editor" => {
                        // Luna has no UI for extension dialogs yet: decline so Pi doesn't wait forever.
                        let _ = write_line(g, &json!({ "type": "extension_ui_response", "id": id, "cancelled": true }));
                        let title = v["title"].as_str().unwrap_or("a question");
                        self.push(g, "info", format!("A Pi extension asked \"{}\" — answer it in Orca; Luna skipped it.", one_line(title, 80)), Value::Null);
                    }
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

/// Claude Code's model names: (what it takes, what Luna shows, a few words about it).
const CLAUDE_MODELS: &[(&str, &str, &str)] = &[
    ("default", "Default", "Claude Code's own choice"),
    ("opus", "Opus", "the most capable"),
    ("sonnet", "Sonnet", "fast and capable"),
    ("haiku", "Haiku", "the quickest"),
];

/// One of Pi's models as Luna lists it: {id: "provider/model", name, detail: provider}.
fn pi_model(m: &Value) -> Value {
    let (provider, id) = (m["provider"].as_str().unwrap_or(""), m["id"].as_str().unwrap_or(""));
    json!({ "id": format!("{provider}/{id}"), "name": m["name"].as_str().unwrap_or(id), "detail": provider })
}

fn model_name(models: Option<&[Value]>, id: &str) -> String {
    models
        .and_then(|ms| ms.iter().find(|m| m["id"] == id))
        .and_then(|m| m["name"].as_str())
        .unwrap_or_else(|| id.rsplit('/').next().unwrap_or(id))
        .to_string()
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
/// from the project and from your home folder, as `/name` entries.
pub fn claude_commands(cwd: &std::path::Path, home: Option<&std::path::Path>) -> Vec<Value> {
    let mut out: Vec<Value> = vec![];
    let mut seen = std::collections::HashSet::new();
    let roots: Vec<(std::path::PathBuf, &str)> =
        [Some((cwd.join(".claude"), "project")), home.map(|h| (h.join(".claude"), "user"))].into_iter().flatten().collect();
    for (root, location) in &roots {
        if let Ok(rd) = std::fs::read_dir(root.join("skills")) {
            let mut dirs: Vec<_> = rd.flatten().map(|e| e.path()).filter(|p| p.join("SKILL.md").is_file()).collect();
            dirs.sort();
            for d in dirs {
                let (name, desc) = frontmatter(&d.join("SKILL.md"));
                let name = name.unwrap_or_else(|| d.file_name().unwrap_or_default().to_string_lossy().to_string());
                if seen.insert(name.clone()) {
                    out.push(json!({ "name": name, "description": desc.unwrap_or_default(), "source": "skill", "location": location }));
                }
            }
        }
        let cmds = root.join("commands");
        let mut stack = vec![cmds.clone()];
        let mut files = vec![];
        while let Some(dir) = stack.pop() {
            if let Ok(rd) = std::fs::read_dir(&dir) {
                for e in rd.flatten() {
                    let p = e.path();
                    if p.is_dir() {
                        stack.push(p);
                    } else if p.extension().map(|x| x == "md").unwrap_or(false) {
                        files.push(p);
                    }
                }
            }
        }
        files.sort();
        for f in files {
            // commands/frontend/test.md is /frontend:test
            let rel = f.strip_prefix(&cmds).unwrap_or(&f).with_extension("");
            let name = rel.to_string_lossy().replace(['\\', '/'], ":");
            if seen.insert(name.clone()) {
                let (_, desc) = frontmatter(&f);
                out.push(json!({ "name": name, "description": desc.unwrap_or_default(), "source": "command", "location": location }));
            }
        }
    }
    out
}

/// `name:` and `description:` from a Markdown file's front matter (or its first line).
fn frontmatter(path: &std::path::Path) -> (Option<String>, Option<String>) {
    let Ok(text) = std::fs::read_to_string(path) else { return (None, None) };
    let mut name = None;
    let mut desc = None;
    let mut lines = text.lines();
    if lines.next().map(|l| l.trim() == "---").unwrap_or(false) {
        for l in lines.by_ref() {
            let l = l.trim();
            if l == "---" {
                break;
            }
            if let Some(v) = l.strip_prefix("name:") {
                name = Some(v.trim().trim_matches('"').to_string());
            } else if let Some(v) = l.strip_prefix("description:") {
                desc = Some(v.trim().trim_matches('"').to_string());
            }
        }
    }
    if desc.is_none() {
        desc = text.lines().map(|l| l.trim().trim_start_matches('#').trim()).find(|l| !l.is_empty() && *l != "---").map(|l| l.to_string());
    }
    (name.filter(|n| !n.is_empty()), desc.map(|d| d.chars().take(140).collect()))
}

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

#[cfg(test)]
mod model_tests {
    use super::*;

    #[test]
    fn claude_codes_model_is_one_of_its_names_and_sticks() {
        let _cfg = crate::tests::env_lock();
        std::env::set_var("XDG_CONFIG_HOME", std::env::temp_dir().join(format!("luna-model-{}", std::process::id())));
        let cfg = Config { last: Selection { agent: "claude".into(), ..Selection::default() }, ..Config::default() };
        let a = Agent::new(Box::new(|_, _| {}), cfg);
        let l = a.models().unwrap();
        assert_eq!(l["current"], "default");
        assert!(l["models"].as_array().unwrap().iter().any(|m| m["id"] == "opus"));
        a.set_model("opus").unwrap();
        assert_eq!(lock(&a.inner).cfg.claude_model, "opus");
        assert_eq!(a.models().unwrap()["current"], "opus");
        assert!(a.snapshot().items.last().unwrap().text.contains("Opus"));
        assert!(a.set_model("gpt-9").is_err());
        a.set_model("default").unwrap();
        assert_eq!(lock(&a.inner).cfg.claude_model, "");
    }
}
