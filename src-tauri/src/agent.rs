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
//!
//! Every open chat (`Chat`) has its own agent, transcript, queue and approvals: switching
//! to another conversation leaves the one you were in working in the background. One of
//! them is on screen (`Inner::shown`); `Inner` reads and writes as if it were the chat being
//! worked on (`Inner::cur`), which is the one on screen except while a background chat's
//! agent is heard or you act in a particular chat.

mod acp;
pub use acp::list_everywhere as acp_list_everywhere;
pub use acp::side_session_text as acp_side_session_text;
mod questions;

use crate::config::{self, Config, CustomAgent, SavedOpenChat, Selection};
use crate::sessions;
use crate::titles;
use crate::util::{find_executable, hide_console, now_ms, one_line};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::ops::{Deref, DerefMut};
use std::sync::atomic::{AtomicU64, Ordering};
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
    /// Which open chat this is.
    pub chat: u64,
    /// Every open chat, as the picker lists them.
    pub chats: Vec<ChatInfo>,
    pub selection: Selection,
    pub items: Vec<Item>,
    pub busy: bool,
    pub any_working: bool,
    pub working_elsewhere: bool,
    pub waiting_elsewhere: bool,
    pub running: bool,
    pub unread: bool,
    /// What Luna calls the chosen agent (as in the chat's "Ask Claude").
    pub agent_name: String,
}

/// An open chat, as the picker's "Open chats" shows it.
#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ChatInfo {
    pub id: u64,
    pub selection: Selection,
    /// What you first said in it (the picker prefers the conversation's own title).
    pub title: String,
    pub agent_name: String,
    pub busy: bool,
    pub unread: bool,
    pub waiting_for_you: bool,
}

/// A title for a listed file-backed conversation, scoped independently of selection.
#[derive(Serialize)]
pub struct OpenChatTitle {
    pub selection: Selection,
    pub title: String,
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

/// One open chat: a conversation with its own agent process, transcript, queue and
/// approvals.
pub struct Chat {
    pub sel: Selection,
    listed: bool,
    /// A restored entry whose history is loaded only when selected.
    lazy: bool,
    saved_title: Option<String>,
    last_shown: usize,
    sent: bool,
    items: Vec<Item>,
    pub busy: bool,
    proc: Option<Proc>,
    generation: u64,
    streaming: Option<u64>,
    turn_reply: Option<u64>,
    tool_items: HashMap<String, u64>,
    /// Approvals waiting for you, by request: how to answer each (it differs per agent).
    pending_perms: HashMap<String, Value>,
    /// Questions the agent asked you, by question: how to answer each.
    questions: HashMap<String, Value>,
    /// Messages you sent while it was working, waiting for the reply to finish (and their items).
    waiting: VecDeque<(String, Vec<Attachment>, u64)>,
    pub unread: bool,
    last_activity: Instant,
    req_counter: u64,
    /// Answers to the requests Luna is waiting on (see `ask`), by request id.
    answers: HashMap<String, Value>,
    /// Pi's built-in commands on their way (request id -> the command), to say how they went.
    pi_acts: HashMap<String, String>,
    /// What Claude Code said about itself: its commands and models.
    claude_init: Option<Value>,
    acp: acp::Acp,
    /// Settings its agent starts with changed while it was working: it restarts once done.
    restart: bool,
}

impl Chat {
    fn new(sel: Selection) -> Chat {
        Chat {
            sel,
            listed: false,
            lazy: false,
            saved_title: None,
            last_shown: 0,
            sent: false,
            items: vec![],
            busy: false,
            proc: None,
            generation: 0,
            streaming: None,
            turn_reply: None,
            tool_items: HashMap::new(),
            pending_perms: HashMap::new(),
            questions: HashMap::new(),
            waiting: VecDeque::new(),
            unread: false,
            last_activity: Instant::now(),
            req_counter: 0,
            answers: HashMap::new(),
            pi_acts: HashMap::new(),
            claude_init: None,
            acp: Default::default(),
            restart: false,
        }
    }

    fn title(&self) -> String {
        // the short title Luna wrote for it, once there is one
        let written = (!self.sel.conversation.is_empty()).then(|| crate::titles::get(&self.sel.agent, &self.sel.conversation)).flatten();
        written.or_else(|| self.saved_title.clone()).or_else(|| {
            self.items.iter().find(|i| i.role == "user" && !i.text.trim().is_empty())
                .map(|i| one_line(&i.text, 80))
        }).unwrap_or_else(|| {
            if self.sel.conversation.is_empty() { "New conversation" } else { "Saved conversation" }.into()
        })
    }

    fn waiting_for_you(&self) -> bool {
        !self.pending_perms.is_empty() || !self.questions.is_empty()
    }

    /// Worth keeping open when you leave it: it's working, waiting for you, has a reply you
    /// haven't seen, or you've said something in it (not just looked at its history).
    fn worth_keeping(&self) -> bool {
        self.listed
            || self.busy
            || self.unread
            || self.waiting_for_you()
            || !self.waiting.is_empty()
            || self.items.iter().any(|i| i.role == "user" && i.meta["history"] != true && !i.text.starts_with('/'))
    }
}

pub struct Inner {
    pub cfg: Config,
    /// Item ids are unique across chats, so a word for one chat never lands in another.
    next_id: u64,
    pub chat_open: bool,
    /// The transcript the focused bubble is actually showing, not its selected chat behind a panel.
    pub visible_chat: Option<u64>,
    /// The transcript on screen, regardless of keyboard focus (for the working shortcut).
    pub transcript_chat: Option<u64>,
    /// When Luna's own agent last wrote to each conversation (ms), so a change she made
    /// herself is never mistaken for Orca's.
    own_writes: HashMap<String, u64>,
    chats: BTreeMap<u64, Chat>,
    next_chat: u64,
    next_visit: usize,
    /// The chat on screen.
    shown: u64,
    /// The chat being worked on: the one on screen, except while a background chat's agent
    /// is heard (see `enter_run`) or you act in a particular chat (see `enter`).
    cur: u64,
}

/// `g.items`, `g.busy`, ... are the current chat's.
impl Deref for Inner {
    type Target = Chat;
    fn deref(&self) -> &Chat {
        &self.chats[&self.cur]
    }
}

impl DerefMut for Inner {
    fn deref_mut(&mut self) -> &mut Chat {
        self.chats.get_mut(&self.cur).expect("the current chat is open")
    }
}

impl Inner {
    /// Work in this chat (false: it was closed).
    fn enter(&mut self, chat: Option<u64>) -> bool {
        let chat = chat.unwrap_or(self.shown);
        let open = self.chats.contains_key(&chat);
        if open {
            self.cur = chat;
        }
        open
    }

    /// Work in the chat whose agent run this is (false: that run was stopped).
    fn enter_run(&mut self, gen: u64) -> bool {
        match self.chats.iter().find(|(_, c)| c.generation == gen) {
            Some((id, _)) => {
                self.cur = *id;
                true
            }
            None => false,
        }
    }

    /// Back to the chat on screen.
    fn leave(&mut self) {
        self.cur = self.shown;
    }

    /// You're looking at the current chat right now.
    fn seen(&self) -> bool {
        self.visible_chat == Some(self.cur) && self.cur == self.shown
    }

    fn save_chats(&mut self) {
        let shown = &self.chats[&self.shown];
        self.cfg.last = shown.sel.clone();
        // Only a listed conversation should be restored as selected on restart.
        if !shown.listed {
            self.cfg.last.conversation.clear();
        }
        self.cfg.open_chats = self.saved_open_chats();
        config::save(&self.cfg);
    }

    fn saved_open_chats(&self) -> Vec<SavedOpenChat> {
        // Store the order of visits, oldest first, without adding a setting or changing IDs.
        let mut chats: Vec<_> = self.chats.values()
            .filter(|c| c.listed && !c.sel.conversation.is_empty()).collect();
        chats.sort_by_key(|c| c.last_shown);
        chats.into_iter().map(|c| SavedOpenChat { selection: c.sel.clone(), title: c.title(), unread: c.unread }).collect()
    }

    fn visit(&mut self, id: u64) {
        self.next_visit += 1;
        self.chats.get_mut(&id).unwrap().last_shown = self.next_visit;
        self.visible_chat = self.visible_chat.filter(|chat| *chat == id);
        self.transcript_chat = self.transcript_chat.filter(|chat| *chat == id);
        self.shown = id;
        self.cur = id;
    }

    fn recent_chat(&self, sel: &Selection) -> Option<u64> {
        let worktree = crate::util::path_key(&sel.worktree);
        self.chats.iter().filter(|(_, chat)| {
            chat.listed && chat.sel.agent == sel.agent && crate::util::path_key(&chat.sel.worktree) == worktree
        }).max_by_key(|(_, chat)| chat.last_shown).map(|(&id, _)| id)
    }

    fn any_working(&self) -> bool {
        // Hiding a chat from the picker doesn't stop its agent.
        self.chats.values().any(|c| c.busy && !c.waiting_for_you())
    }

    fn working_target(&self) -> Option<u64> {
        self.chats.iter()
            .filter(|&(&id, chat)| Some(id) != self.transcript_chat && chat.listed && chat.busy && !chat.waiting_for_you())
            .max_by_key(|(_, chat)| chat.last_shown).map(|(&id, _)| id)
    }

    fn working_elsewhere(&self) -> bool {
        self.working_target().is_some()
    }

    /// Offer the desktop pill only for requests not already in the displayed transcript.
    fn approval_target(&self) -> Option<u64> {
        let waiting = |id: u64| Some(id) != self.transcript_chat
            && self.chats.get(&id).is_some_and(|c| c.listed && c.waiting_for_you());
        if waiting(self.shown) { Some(self.shown) }
        else { self.chats.keys().copied().filter(|&id| waiting(id)).min() }
    }

    fn chat_list(&self) -> Vec<ChatInfo> {
        self.chats
            .iter()
            .filter(|(_, c)| c.listed)
            .map(|(id, c)| ChatInfo {
                id: *id,
                selection: c.sel.clone(),
                title: c.title(),
                agent_name: self.cfg.spoken_name(&c.sel.agent),
                busy: c.busy,
                unread: c.unread,
                waiting_for_you: c.waiting_for_you(),
            })
            .collect()
    }
}

const CLOSED: &str = "That chat was closed.";

/// Each run of an agent has its own number, unique across chats, so what it says finds its
/// chat, and a stopped run is never heard.
static GENERATION: AtomicU64 = AtomicU64::new(1);
fn fresh_generation() -> u64 {
    GENERATION.fetch_add(1, Ordering::Relaxed)
}

/// Sends an event to the UI windows (a closure so the logic can be tested without a window).
pub type EmitFn = Box<dyn Fn(&str, Value) + Send + Sync>;

pub struct Agent {
    pub inner: Mutex<Inner>,
    emit: EmitFn,
    /// A reply's words waiting to go to the chat (chat, item, words): everything that streams
    /// in within one frame goes as one message (an agent sends a word or two at a time).
    outbox: Mutex<Option<(u64, u64, String)>>,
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
        let mut last = Chat::new(cfg.last.clone());
        last.listed = !last.sel.conversation.is_empty();
        last.lazy = last.listed && proto_of(&cfg, &last.sel.agent) == Proto::Acp;
        let mut chats = BTreeMap::from([(1, last)]);
        let mut next_chat = 2;
        for (visit, saved) in cfg.open_chats.iter().enumerate() {
            if saved.selection.conversation.is_empty() {
                continue;
            }
            if let Some(chat) = chats.values_mut().find(|c| same_conversation(&c.sel, &saved.selection)) {
                chat.listed = true;
                chat.saved_title = Some(saved.title.clone());
                chat.last_shown = visit;
                chat.unread = saved.unread;
                continue;
            }
            let mut chat = Chat::new(saved.selection.clone());
            chat.listed = true;
            chat.lazy = true;
            chat.saved_title = Some(saved.title.clone());
            chat.last_shown = visit;
            chat.unread = saved.unread;
            chats.insert(next_chat, chat);
            next_chat += 1;
        }
        let next_visit = cfg.open_chats.len();
        chats.get_mut(&1).unwrap().last_shown = next_visit;
        let agent = Arc::new(Agent {
            inner: Mutex::new(Inner {
                cfg,
                next_id: 1,
                chat_open: false,
                visible_chat: None,
                transcript_chat: None,
                own_writes: HashMap::new(),
                chats,
                next_chat,
                next_visit,
                shown: 1,
                cur: 1,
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
        // Idle watchdog, for every open chat.
        let weak = Arc::downgrade(&agent);
        std::thread::spawn(move || loop {
            std::thread::sleep(Duration::from_secs(20));
            let Some(a) = weak.upgrade() else { break };
            let mut g = lock(&a.inner);
            let idle = g.cfg.idle_minutes;
            let ids: Vec<u64> = g.chats.keys().copied().collect();
            for id in ids {
                g.cur = id;
                if idle > 0
                    && g.proc.is_some()
                    && !g.busy
                    && g.pending_perms.is_empty()
                    && g.last_activity.elapsed() > Duration::from_secs(idle * 60)
                {
                    a.stop_proc(&mut g);
                    a.emit_status(&g);
                }
            }
            g.leave();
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

    fn send_words(&self, o: &mut Option<(u64, u64, String)>) {
        if let Some((chat, id, text)) = o.take() {
            (self.emit)("chat", json!({ "kind": "delta", "chat": chat, "id": id, "text": text }));
        }
    }

    /// More of a reply: it joins the words waiting to be sent.
    fn queue_words(&self, chat: u64, id: u64, text: &str) {
        let mut o = self.outbox.lock().unwrap_or_else(|e| e.into_inner());
        match o.as_mut() {
            Some((_, at, waiting)) if *at == id => waiting.push_str(text),
            _ => {
                self.send_words(&mut o);
                *o = Some((chat, id, text.to_string()));
                self.outbox_ready.notify_one();
            }
        }
    }

    fn emit_item(&self, chat: u64, item: &Item) {
        self.tell_chat(json!({ "kind": "item", "chat": chat, "item": item }));
    }

    /// How the current chat is doing, with every open chat (`chats`).
    pub fn emit_status(&self, g: &Inner) {
        self.emit_status_with_reply(g, false);
    }

    fn emit_status_with_reply(&self, g: &Inner, completed_reply: bool) {
        self.tell_chat(json!({
            "kind": "status",
            "chat": g.cur,
            "shown": g.cur == g.shown,
            "busy": g.busy,
            "anyWorking": g.any_working(),
            "workingElsewhere": g.working_elsewhere(),
            "completedReply": completed_reply,
            "unread": g.unread,
            "waitingForYou": g.waiting_for_you(),
            "waitingElsewhere": g.approval_target().is_some(),
            "selection": g.sel,
            "agentName": g.cfg.spoken_name(&g.sel.agent),
            "chats": g.chat_list(),
        }));
    }

    /// The chat on screen, all over again (only ever the one on screen).
    fn emit_reset(&self, g: &Inner) {
        if g.cur == g.shown {
            self.tell_chat(json!({ "kind": "reset", "chat": g.cur, "snapshot": snapshot(g) }));
        }
    }

    fn push(&self, g: &mut Inner, role: &str, text: String, meta: Value) -> u64 {
        let id = g.next_id;
        g.next_id += 1;
        if role == "assistant" && !text.trim().is_empty() {
            g.turn_reply = Some(id);
        }
        let item = Item { id, role: role.into(), text, meta };
        self.emit_item(g.cur, &item);
        g.items.push(item);
        // Keep memory bounded for very long chats.
        if g.items.len() > 400 {
            let drop = g.items.len() - 400;
            g.items.drain(0..drop);
        }
        id
    }

    fn update<F: FnOnce(&mut Item)>(&self, g: &mut Inner, id: u64, f: F) {
        let chat = g.cur;
        if let Some(item) = g.items.iter_mut().rev().find(|i| i.id == id) {
            f(item);
            let copy = item.clone();
            self.emit_item(chat, &copy);
        }
    }

    fn append_assistant(&self, g: &mut Inner, delta: &str) {
        match g.streaming {
            Some(id) => {
                // Send only the new text; the UI appends it. Re-sending the whole
                // message on every token made long replies cost O(n²).
                let chat = g.cur;
                if let Some(item) = g.items.iter_mut().rev().find(|i| i.id == id) {
                    item.text.push_str(delta);
                    if !delta.trim().is_empty() {
                        g.turn_reply = Some(id);
                    }
                    self.queue_words(chat, id, delta);
                }
            }
            None => {
                let id = self.push(g, "assistant", delta.to_string(), Value::Null);
                g.streaming = Some(id);
            }
        }
    }

    fn finish_turn(&self, g: &mut Inner) {
        let reply = g.turn_reply.take();
        let completed_reply = g.busy && reply.is_some();
        let notify = completed_reply && !g.seen();
        note_own_write(g);
        g.busy = false;
        g.streaming = None;
        if notify {
            g.unread = true;
            g.save_chats(); // survive a quit or crash before you read it
        }
        self.emit_status_with_reply(g, completed_reply);
        if completed_reply {
            self.title_new_conversation(g);
        }
        if notify {
            // Use this turn's own reply, not the last text seen across all open chats.
            let preview = g.items.iter().rev().find(|item| Some(item.id) == reply)
                .and_then(|item| crate::companion::reply_preview(&item.text));
            self.tell_chat(json!({
                "kind": "finished", "chat": g.cur,
                "replyAgent": g.cfg.spoken_name(&g.sel.agent), "preview": preview,
            }));
        }
    }

    /// As soon as a new conversation's first message is on its way (or, failing that, once it is
    /// answered), hand Luna's title writer the job (see `titles`). Whichever agent it is, it asks
    /// that agent first. This only describes the job: it waits for nothing and can't change the chat.
    fn title_new_conversation(&self, g: &Inner) {
        let chosen = |agent: &str| g.cfg.options(agent).get("model").cloned().unwrap_or_default();
        let own = match proto_of(&g.cfg, &g.sel.agent) {
            Proto::Claude => titles::Writer::Claude { path: g.cfg.claude_path.clone(), model: chosen(&g.sel.agent) },
            Proto::Pi => titles::Writer::Pi { path: g.cfg.pi_path.clone(), model: chosen(&g.sel.agent) },
            Proto::Acp => match self.custom_def(g) {
                Ok(def) => titles::Writer::Acp(def),
                Err(_) => return,
            },
            Proto::OneShot => return, // keeps no conversation to reopen
        };
        let mut said = g.items.iter().filter(|i| i.role == "user" && !i.text.trim().is_empty());
        let (Some(first), None) = (said.next(), said.next()) else { return }; // only the first turn
        titles::start(titles::Job {
            agent: g.sel.agent.clone(),
            id: g.sel.conversation.clone(),
            first_said: first.text.clone(),
            writers: titles::chain(own, &g.cfg.claude_path, &g.cfg.pi_path),
        });
    }

    // ---------- selection ----------

    fn load_selection_history(&self, g: &mut Inner) {
        g.items.clear();
        g.streaming = None;
        g.turn_reply = None;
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
        g.leave();
        self.reselect(&mut g, sel);
        snapshot(&g)
    }

    /// On an agent switch, return to its last open chat in this worktree if there is one.
    pub fn select_agent(self: &Arc<Self>, sel: Selection) -> Snapshot {
        let mut g = lock(&self.inner);
        g.leave();
        if let Some(id) = g.recent_chat(&sel) {
            self.switch_to(&mut g, id);
        } else {
            self.reselect(&mut g, sel);
        }
        snapshot(&g)
    }

    /// Show another project, agent or conversation (`/new` and `/resume` too). The chat you
    /// leave carries on in the background; a conversation that's open already is shown as
    /// it is, with everything still going on in it.
    fn reselect(self: &Arc<Self>, g: &mut Inner, sel: Selection) {
        let leaving = g.shown;
        let open = g.chats.iter().find(|(_, c)| !sel.conversation.is_empty() && same_conversation(&c.sel, &sel)).map(|(id, _)| *id);
        match open {
            Some(id) => {
                g.chats.get_mut(&id).unwrap().listed = true;
                self.show(g, id);
            }
            None => {
                let id = g.next_chat;
                g.next_chat += 1;
                let mut chat = Chat::new(sel);
                chat.listed = !chat.sel.conversation.is_empty();
                g.chats.insert(id, chat);
                g.visit(id);
                self.open_conversation(g);
            }
        }
        if g.shown != leaving {
            self.drop_if_idle(g, leaving);
        }
        self.emit_status(g);
    }

    /// Put an open chat on screen, as it is.
    fn show(self: &Arc<Self>, g: &mut Inner, id: u64) {
        g.visit(id);
        if g.lazy {
            g.lazy = false;
            self.open_conversation(g);
            return;
        }
        g.save_chats();
        self.emit_reset(g);
    }

    /// The most recently visited open conversation working outside the displayed transcript.
    #[cfg(any(windows, test))]
    pub fn working_chat(&self) -> Option<u64> {
        lock(&self.inner).working_target()
    }

    /// Show an open chat by its id. Restored entries open only when selected.
    #[cfg(test)]
    pub fn show_chat(self: &Arc<Self>, chat: u64) -> Result<Snapshot, String> {
        self.show_chat_for(chat, false, || true)
    }

    pub fn show_chat_for(self: &Arc<Self>, chat: u64, notice: bool, still_current: impl FnOnce() -> bool) -> Result<Snapshot, String> {
        let mut g = lock(&self.inner);
        // Check after acquiring the chat lock so time spent waiting for it cannot
        // turn a superseded notice into a persisted selection. Don't hold the
        // panel lock across selection, storage, or event delivery.
        if !still_current() {
            return Err("That panel is no longer open.".into());
        }
        if !g.chats.get(&chat).is_some_and(|entry| !notice || entry.listed) {
            return Err(CLOSED.into());
        }
        self.switch_to(&mut g, chat);
        Ok(snapshot(&g))
    }

    fn switch_to(self: &Arc<Self>, g: &mut Inner, chat: u64) {
        let leaving = g.shown;
        self.show(g, chat);
        if chat != leaving {
            self.drop_if_idle(g, leaving);
        }
        self.emit_status(g);
    }

    /// Unlist a chat without interrupting its agent or touching history. If it was shown,
    /// select a new conversation so reopening the bubble does not bring it back.
    pub fn unlist_chat(self: &Arc<Self>, chat: u64) -> Snapshot {
        let mut g = lock(&self.inner);
        g.leave();
        if let Some(entry) = g.chats.get_mut(&chat) {
            entry.listed = false;
            if chat == g.shown {
                let sel = Selection { conversation: String::new(), ..g.sel.clone() };
                self.reselect(&mut g, sel);
            } else {
                self.drop_if_idle(&mut g, chat);
                g.save_chats();
                self.emit_status(&g);
            }
        }
        snapshot(&g)
    }

    /// Close every open chat in this conversation (it's being deleted, say). True if one was.
    pub fn close_conversation(self: &Arc<Self>, agent: &str, id: &str) -> bool {
        let mut g = lock(&self.inner);
        g.leave();
        let ids: Vec<u64> = g.chats.iter().filter(|(_, c)| c.sel.agent == agent && c.sel.conversation == id).map(|(k, _)| *k).collect();
        for chat in &ids {
            self.close(&mut g, *chat);
        }
        if !ids.is_empty() {
            g.save_chats();
            self.emit_status(&g);
        }
        !ids.is_empty()
    }

    /// Is one of the open chats in this conversation still working?
    pub fn conversation_busy(&self, agent: &str, id: &str) -> bool {
        lock(&self.inner).chats.values().any(|c| c.busy && c.sel.agent == agent && c.sel.conversation == id)
    }

    fn close(self: &Arc<Self>, g: &mut Inner, chat: u64) {
        if chat == g.shown {
            let sel = Selection { conversation: String::new(), ..g.sel.clone() };
            let id = g.next_chat;
            g.next_chat += 1;
            g.chats.insert(id, Chat::new(sel));
            g.visit(id);
            self.open_conversation(g);
        }
        self.stop_chat(g, chat);
        g.chats.remove(&chat);
    }

    /// Stop a chat's agent; what you sent it that was still waiting is dropped.
    fn stop_chat(&self, g: &mut Inner, chat: u64) {
        g.cur = chat;
        if g.proc.is_some() {
            note_own_write(g);
        }
        self.stop_proc(g);
        g.waiting.clear();
        g.leave();
    }

    /// A chat you've left with nothing going on and nothing said in it isn't kept open.
    fn drop_if_idle(&self, g: &mut Inner, chat: u64) {
        if chat != g.shown && g.chats.get(&chat).map(|c| !c.worth_keeping()).unwrap_or(false) {
            self.stop_chat(g, chat);
            g.chats.remove(&chat);
        }
    }

    /// Load the shown chat's history and start ACP playback when needed.
    fn open_conversation(self: &Arc<Self>, g: &mut Inner) {
        self.load_selection_history(g);
        g.save_chats();
        if !g.sel.conversation.is_empty() {
            let kind = crate::setup::conversation_kind(&g.cfg, &g.sel.agent);
            let mtime = sessions::conversation_mtime(kind, &g.sel.worktree, &g.sel.conversation).unwrap_or(0);
            let age_ms = now_ms().saturating_sub(mtime);
            if mtime != 0 && age_ms < 120_000 && !luna_wrote_last(mtime, g.own_writes.get(&g.sel.conversation).copied()) {
                self.push(g, "info", "This conversation was active in the last 2 minutes. If it's still open in another app or terminal, close it there first so both copies don't write to the same conversation.".into(), json!({ "warn": true }));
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

    /// An approval window reads just the pending cards, without selecting or loading a chat.
    pub fn approval_snapshot(&self, target: Option<u64>) -> Value {
        let g = lock(&self.inner);
        let id = target.or_else(|| g.approval_target()).filter(|id| Some(*id) != g.transcript_chat);
        let Some((id, chat)) = id.and_then(|id| g.chats.get(&id).filter(|c| c.listed).map(|c| (id, c))) else {
            return Value::Null;
        };
        let items: Vec<_> = chat.items.iter().filter(|i| i.meta["status"] == "pending" && match i.role.as_str() {
            "permission" => i.meta["requestId"].as_str().is_some_and(|k| chat.pending_perms.contains_key(k)),
            "question" => i.meta["questionId"].as_str().is_some_and(|k| chat.questions.contains_key(k)),
            _ => false,
        }).collect();
        json!({
            "chat": id, "items": items, "theme": g.cfg.theme,
            "agent": if chat.sel.agent == "claude" { "Claude".into() } else { g.cfg.spoken_name(&chat.sel.agent) },
        })
    }

    /// Called off the UI thread. Don't hold the chat registry while reading agent files.
    pub fn open_chat_titles(&self) -> Vec<OpenChatTitle> {
        let selections: Vec<_> = lock(&self.inner).chats.values()
            .filter(|c| c.listed && !c.sel.conversation.is_empty() && matches!(c.sel.agent.as_str(), "pi" | "claude"))
            .map(|c| c.sel.clone()).collect();
        selections.into_iter().filter_map(|selection| {
            let title = sessions::conversation_title(&selection.agent, &selection.worktree, &selection.conversation)?;
            Some(OpenChatTitle { selection, title })
        }).collect()
    }

    /// Losing native focus must not change which transcript is showing.
    pub fn clear_read_focus(&self) {
        lock(&self.inner).visible_chat = None;
    }

    pub fn mark_read(&self, chat: Option<u64>, transcript: Option<u64>) -> Option<u64> {
        let mut g = lock(&self.inner);
        let had_dots = g.working_elsewhere();
        let had_approval = g.approval_target().is_some();
        g.transcript_chat = transcript.filter(|id| *id == g.shown);
        g.visible_chat = chat.filter(|id| Some(*id) == g.transcript_chat);
        g.leave();
        let read = g.seen() && g.unread;
        if read {
            g.unread = false;
            g.save_chats();
        }
        if read || had_dots != g.working_elsewhere() || had_approval != g.approval_target().is_some() {
            self.emit_status(&g);
        }
        g.transcript_chat
    }

    /// Settings an agent starts with have changed: each chat's agent restarts with them on
    /// its next message (straight away if it's quiet, otherwise once it's done).
    pub fn restart_agents(&self) {
        let mut g = lock(&self.inner);
        let ids: Vec<u64> = g.chats.keys().copied().collect();
        for id in ids {
            g.cur = id;
            if g.proc.is_none() {
                continue;
            }
            if g.busy || g.waiting_for_you() {
                g.restart = true;
            } else {
                note_own_write(&mut g);
                self.stop_proc(&mut g);
                self.emit_status(&g);
            }
        }
        g.leave();
    }

    // ---------- process control ----------

    fn stop_proc(&self, g: &mut Inner) {
        g.generation = fresh_generation();
        g.restart = false;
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
        g.turn_reply = None;
        self.expire_permissions(g);
    }

    /// Luna is quitting: every chat's agent is asked to stop (and made to, if it won't).
    pub fn shutdown(&self) {
        let mut g = lock(&self.inner);
        // Capture the current unread flags, even if nothing else changed since the reply.
        g.save_chats();
        let mut procs = vec![];
        for c in g.chats.values_mut() {
            c.generation = fresh_generation();
            if let Some(mut p) = c.proc.take() {
                drop(p.stdin.take());
                procs.push(p);
            }
        }
        let until = Instant::now() + Duration::from_secs(2);
        for mut p in procs {
            while Instant::now() < until {
                if let Ok(Some(_)) = p.child.try_wait() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            if !matches!(p.child.try_wait(), Ok(Some(_))) {
                kill_tree(&mut p.child);
            }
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

        g.generation = fresh_generation();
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

    /// Wait (up to `secs`) until the agent of the chat on screen has said what `f` looks
    /// for (it's always that chat's, even if you switch meanwhile).
    fn wait_for<T>(&self, secs: u64, mut f: impl FnMut(&mut Inner) -> Option<T>) -> Option<T> {
        let until = Instant::now() + Duration::from_secs(secs);
        let mut g = lock(&self.inner);
        let chat = g.shown;
        loop {
            if !g.enter(Some(chat)) {
                return None; // closed meanwhile
            }
            let found = f(&mut g);
            g.leave();
            if found.is_some() {
                return found;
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

    #[cfg(test)]
    pub fn send(self: &Arc<Self>, text: String, files: Vec<Attachment>) -> Result<(), String> {
        self.send_in(None, text, files)
    }

    /// Send a message and its attachments to one open chat (`None`: the one on screen).
    /// While busy, Pi steers, Claude Code queues the message, and Luna queues it for other agents.
    pub fn send_in(self: &Arc<Self>, chat: Option<u64>, text: String, files: Vec<Attachment>) -> Result<(), String> {
        let text = text.trim().to_string();
        if text.is_empty() && files.is_empty() {
            return Ok(());
        }
        let mut g = lock(&self.inner);
        if !g.enter(chat) {
            return Err(CLOSED.into());
        }
        let result = self.send_here(&mut g, text, files);
        g.leave();
        result
    }

    fn send_here(self: &Arc<Self>, g: &mut Inner, text: String, files: Vec<Attachment>) -> Result<(), String> {
        if !g.sent && !g.listed {
            g.listed = true;
            // Agent command discovery can assign a session ID before the first send.
            if !g.sel.conversation.is_empty() {
                g.save_chats();
            }
        }
        g.sent = true;
        let proto = proto_of(&g.cfg, &g.sel.agent);
        let names: Vec<&str> = files.iter().map(|f| f.name.as_str()).collect();
        let meta = if names.is_empty() { Value::Null } else { json!({ "files": names }) };
        let native = g.busy && g.proc.is_some() && command_in(&text).is_none() && matches!(proto, Proto::Pi | Proto::Claude);
        if g.busy && !native {
            let mut meta = meta;
            meta["queued"] = json!(true);
            let item = self.push(g, "user", text.clone(), meta);
            g.waiting.push_back((text, files, item));
            return Ok(());
        }
        self.push(g, "user", text.clone(), meta);
        let result = self.deliver(g, proto, &text, &files);
        g.last_activity = Instant::now();
        self.emit_status(g);
        result
    }

    /// Hand a message to the agent (starting it if need be); an error is said in the chat.
    fn deliver(self: &Arc<Self>, g: &mut Inner, proto: Proto, text: &str, files: &[Attachment]) -> Result<(), String> {
        if !g.busy {
            g.turn_reply = None;
        }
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
        // its settings changed while it worked: it starts again with them
        if g.restart && !g.waiting_for_you() {
            note_own_write(g);
            self.stop_proc(g);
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

    #[cfg(test)]
    pub fn interrupt(&self) {
        self.interrupt_in(None);
    }

    /// Stop one open chat's reply (`None`: the one on screen).
    pub fn interrupt_in(&self, chat: Option<u64>) {
        let mut g = lock(&self.inner);
        if g.enter(chat) {
            self.interrupt_here(&mut g);
        }
        g.leave();
    }

    fn interrupt_here(&self, g: &mut Inner) {
        let Some(proto) = g.proc.as_ref().map(|p| p.proto) else { return };
        let rec = match proto {
            Proto::OneShot => {
                // one-shot agents: stopping means ending the process
                self.stop_proc(g);
                self.push(g, "info", "Stopped.".into(), Value::Null);
                return self.finish_turn(g);
            }
            Proto::Acp => return self.acp_cancel(g),
            Proto::Pi => json!({ "type": "abort" }),
            Proto::Claude => json!({ "type": "control_request", "request_id": format!("luna-int-{}", now_ms()), "request": { "subtype": "interrupt" } }),
        };
        if write_line(g, &rec).is_err() {
            self.stop_proc(g);
            self.emit_status(g);
        }
    }

    #[cfg(test)]
    pub fn answer_permission(&self, request_id: &str, decision: &str) -> Result<(), String> {
        self.answer_permission_in(None, request_id, decision)
    }

    /// Your answer to an approval in one open chat (`None`: the one on screen).
    pub fn answer_permission_in(&self, chat: Option<u64>, request_id: &str, decision: &str) -> Result<(), String> {
        let mut g = lock(&self.inner);
        if !g.enter(chat) {
            return Err(CLOSED.into());
        }
        let result = self.answer_permission_here(&mut g, request_id, decision);
        g.leave();
        result
    }

    fn answer_permission_here(&self, g: &mut Inner, request_id: &str, decision: &str) -> Result<(), String> {
        if !matches!(decision, "allow" | "always" | "deny") {
            return Err("Unknown permission decision.".into());
        }
        let how = g.pending_perms.get(request_id).ok_or("That request has already been answered or expired.")?;
        let response = if how["acp"] == true {
            Self::acp_permission_response(how, decision)?
        } else {
            let (input, suggestions) = (&how["input"], &how["suggestions"]);
            let response = if decision == "deny" {
                json!({ "behavior": "deny", "message": "The user said no to this action from Luna." })
            } else if decision == "always" && suggestions.is_array() {
                json!({ "behavior": "allow", "updatedInput": input, "updatedPermissions": suggestions })
            } else {
                json!({ "behavior": "allow", "updatedInput": input })
            };
            json!({ "type": "control_response", "response": { "subtype": "success", "request_id": request_id, "response": response } })
        };
        g.pending_perms.remove(request_id);
        let sent = write_line(g, &response);
        g.last_activity = Instant::now();
        let item_id = g.items.iter().rev().find(|i| i.role == "permission" && i.meta["requestId"] == request_id).map(|i| i.id);
        if let Some(id) = item_id {
            let status = if sent.is_err() { "expired" } else if decision == "deny" { "denied" } else { "allowed" };
            self.update(g, id, |i| i.meta["status"] = json!(status));
        }
        self.emit_status(g);
        sent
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
        g.generation = fresh_generation();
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
        if g.enter_run(gen) {
            self.text_here(&mut g, chunk);
        }
        g.leave();
    }

    fn text_here(&self, g: &mut Inner, chunk: &str) {
        let clean = crate::util::strip_ansi(chunk);
        if clean.is_empty() {
            return;
        }
        g.last_activity = Instant::now();
        // don't start a reply with blank lines
        if g.streaming.is_none() && clean.trim().is_empty() {
            return;
        }
        self.append_assistant(g, &clean);
    }

    // ---------- reading agent output ----------

    fn on_exit(self: &Arc<Self>, gen: u64) {
        let mut g = lock(&self.inner);
        // not found: we stopped it on purpose
        if g.enter_run(gen) {
            self.exit_here(&mut g);
        }
        g.leave();
    }

    fn exit_here(self: &Arc<Self>, g: &mut Inner) {
        let Some(mut p) = g.proc.take() else { return };
        let code = p.child.wait().ok().and_then(|s| s.code());
        let tail = p.stderr_tail.lock().map(|t| t.clone()).unwrap_or_default();
        if p.proto == Proto::OneShot {
            // a one-shot agent finished its message
            let replied = g.streaming.is_some();
            if let Some(id) = g.streaming {
                self.update(g, id, |i| i.text = i.text.trim_end().to_string());
            }
            if code != Some(0) || !replied {
                let detail = one_line(crate::util::strip_ansi(tail.trim()).trim(), 400);
                let msg = match (replied, detail.is_empty()) {
                    (true, true) => format!("The agent exited with code {}.", code.map(|c| c.to_string()).unwrap_or("?".into())),
                    (false, true) => "The agent finished without replying.".to_string(),
                    (_, false) => detail,
                };
                self.push(g, if code == Some(0) { "info" } else { "error" }, msg, Value::Null);
            }
            self.finish_turn(g);
            return self.send_waiting(g);
        }
        let was_busy = g.busy;
        g.busy = false;
        g.streaming = None;
        g.turn_reply = None;
        self.expire_permissions(g);
        if was_busy || code.map(|c| c != 0).unwrap_or(false) {
            let detail = one_line(tail.trim(), 400);
            let msg = if detail.is_empty() {
                format!("The agent stopped unexpectedly (exit code {}).", code.map(|c| c.to_string()).unwrap_or("?".into()))
            } else {
                format!("The agent stopped: {detail}")
            };
            self.push(g, "error", msg, Value::Null);
            if !g.seen() {
                g.unread = true;
            }
        }
        self.emit_status(g);
        self.send_waiting(g);
    }

    fn on_record(self: &Arc<Self>, gen: u64, proto: Proto, v: Value) {
        let mut g = lock(&self.inner);
        if g.enter_run(gen) {
            self.record_here(&mut g, proto, v);
        }
        g.leave();
    }

    fn record_here(self: &Arc<Self>, g: &mut Inner, proto: Proto, v: Value) {
        g.last_activity = Instant::now();
        match proto {
            Proto::Pi => self.on_pi(g, v),
            Proto::Claude => self.on_claude(g, v),
            Proto::Acp => self.on_acp(g, v),
            Proto::OneShot => {}
        }
        // whoever is waiting for what it said (see `wait_for`), and the message you sent meanwhile
        self.heard.notify_all();
        self.send_waiting(g);
    }

    fn remember_conversation(&self, g: &mut Inner, id: String) {
        if id.is_empty() || g.sel.conversation == id {
            return;
        }
        g.sel.conversation = id;
        g.save_chats();
        self.emit_status(g);
        // a new conversation just got its id, while its first message is still being answered
        self.title_new_conversation(g);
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
                if let Some(id) = v["request_id"].as_str().filter(|id| g.pending_perms.remove(*id).is_some()) {
                    let item = g.items.iter().rev().find(|i| i.role == "permission" && i.meta["requestId"] == id).map(|i| i.id);
                    if let Some(item) = item {
                        self.update(g, item, |i| i.meta["status"] = json!("expired"));
                    }
                    self.emit_status(g);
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
                    "set_editor_text" => self.tell_chat(json!({ "kind": "draft", "chat": g.cur, "text": v["text"] })),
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

/// Was the last change from Luna's own agent? Allow a few seconds for its final write.
fn luna_wrote_last(mtime: u64, own: Option<u64>) -> bool {
    own.map(|o| mtime <= o + 3_000).unwrap_or(false)
}

/// The same conversation (with the same agent, in the same folder).
fn same_conversation(a: &Selection, b: &Selection) -> bool {
    a.agent == b.agent && a.conversation == b.conversation
        && crate::util::path_key(&a.worktree) == crate::util::path_key(&b.worktree)
}

fn snapshot(g: &Inner) -> Snapshot {
    Snapshot {
        chat: g.cur,
        chats: g.chat_list(),
        selection: g.sel.clone(),
        items: g.items.clone(),
        busy: g.busy,
        any_working: g.any_working(),
        working_elsewhere: g.working_elsewhere(),
        waiting_elsewhere: g.approval_target().is_some(),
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
pub(crate) fn as_plain_process(cmd: &mut Command) {
    for (key, _) in std::env::vars_os() {
        let k = key.to_string_lossy().to_ascii_uppercase();
        if k.starts_with("ORCA_") || k == "CLAUDECODE" || k == "CLAUDE_CODE_ENTRYPOINT" {
            cmd.env_remove(&key);
        }
    }
}

/// Kill the agent and anything it started (on Windows `claude.cmd`/`pi.cmd` run through cmd.exe).
pub(crate) fn kill_tree(child: &mut Child) {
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
    fn her_own_writes_do_not_warn_about_another_app() {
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
    fn completion_carries_its_chat_and_only_the_current_turns_teaser() {
        let _config = isolate_config();
        let got: Arc<Mutex<Vec<Value>>> = Arc::default();
        let sink = got.clone();
        let a = Agent::new(Box::new(move |_, v| sink.lock().unwrap().push(v)), Config::default());
        let chat = {
            let mut g = lock(&a.inner);
            g.busy = true;
            a.push(&mut g, "user", "Can you check?".into(), Value::Null);
            a.append_assistant(&mut g, "**The check passed.** More details here.");
            a.finish_turn(&mut g);
            assert!(g.unread);
            g.unread = false;
            g.busy = true;
            a.push(&mut g, "user", "Next check".into(), Value::Null);
            a.append_assistant(&mut g, "  ");
            a.finish_turn(&mut g);
            assert!(!g.unread, "a silent turn must not mark an old reply unread again");
            g.cur
        };
        let events = got.lock().unwrap();
        let notices: Vec<_> = events.iter().filter(|v| v["kind"] == "finished").collect();
        assert_eq!(notices.len(), 1);
        assert_eq!(notices[0]["chat"], json!(chat));
        assert_eq!(notices[0]["preview"], "The check passed.");
        let completed: Vec<_> = events.iter().filter(|v| v["kind"] == "status").map(|v| v["completedReply"].as_bool()).collect();
        assert_eq!(completed, [Some(true), Some(false)]);
    }

    #[test]
    fn completion_notifies_only_when_its_chat_is_not_visible() {
        let _config = isolate_config();
        let events: Arc<Mutex<Vec<Value>>> = Arc::default();
        let sink = events.clone();
        let a = Agent::new(Box::new(move |_, event| sink.lock().unwrap().push(event)), Config::default());
        let (shown, background) = {
            let mut g = lock(&a.inner);
            let shown = g.shown;
            let background = g.next_chat;
            let selection = g.sel.clone();
            g.chats.insert(background, Chat::new(selection));
            g.chat_open = true;
            g.visible_chat = Some(shown);

            g.busy = true;
            a.append_assistant(&mut g, "Already visible.");
            a.finish_turn(&mut g);
            assert!(!g.unread);

            assert!(g.enter(Some(background)));
            g.busy = true;
            a.append_assistant(&mut g, "A background reply.");
            a.finish_turn(&mut g);
            assert!(g.unread);

            g.leave();
            // The shared bubble is still open, but it's showing Settings or a widget.
            g.visible_chat = None;
            g.busy = true;
            a.append_assistant(&mut g, "A reply behind Settings.");
            a.finish_turn(&mut g);
            assert!(g.unread);
            (shown, background)
        };
        let got: Vec<_> = events.lock().unwrap().iter()
            .filter(|event| event["kind"] == "finished")
            .map(|event| event["chat"].as_u64().unwrap())
            .collect();
        assert_eq!(got, [background, shown]);
    }

    #[test]
    fn claude_approval_cancellation_preserves_prior_unread() {
        let _config = isolate_config();
        let a = Agent::new(Box::new(|_, _| {}), Config::default());
        let mut g = lock(&a.inner);
        g.listed = true;
        g.busy = true;
        g.unread = true; // an independent reply already waiting
        a.on_claude(&mut g, json!({
            "type": "control_request", "request_id": "reused",
            "request": { "subtype": "can_use_tool", "tool_name": "Read", "input": { "file_path": "README.md" } }
        }));
        assert!(g.waiting_for_you());
        a.on_claude(&mut g, json!({"type": "control_cancel_request", "request_id": "reused"}));
        assert!(!g.waiting_for_you());
        assert_eq!(g.items.last().unwrap().meta["status"], "expired");
        assert!(g.unread);
    }

    #[test]
    fn waiting_for_an_answer_is_not_an_unread_reply() {
        let _config = isolate_config();
        let a = Agent::new(Box::new(|_, _| {}), Config::default());
        let mut g = lock(&a.inner);
        g.listed = true;
        a.on_acp(&mut g, json!({ "id": 7, "method": "session/request_permission", "params": {
            "toolCall": { "title": "Edit a file" },
            "options": [{ "optionId": "yes", "kind": "allow_once" }]
        } }));
        assert!(g.waiting_for_you() && !g.unread);
        a.expire_permissions(&mut g);
        a.on_pi(&mut g, json!({ "type": "extension_ui_request", "id": "q", "method": "confirm", "title": "Continue?" }));
        assert!(g.waiting_for_you() && !g.unread);
    }

    #[test]
    fn unsupported_acp_answer_keeps_the_request_pending() {
        let _config = isolate_config();
        let a = Agent::new(Box::new(|_, _| {}), Config::default());
        let mut g = lock(&a.inner);
        g.listed = true;
        a.on_acp(&mut g, json!({ "id": 7, "method": "session/request_permission", "params": {
            "toolCall": { "title": "Edit a file" },
            "options": [{ "optionId": "yes", "kind": "allow_once" }]
        } }));
        let item = g.items.last().unwrap();
        let request = item.meta["requestId"].as_str().unwrap().to_owned();
        assert_eq!(a.answer_permission_here(&mut g, &request, "deny").unwrap_err(), "It didn't offer that choice.");
        assert!(g.waiting_for_you());
        assert_eq!(g.items.last().unwrap().meta["status"], "pending");
        assert_eq!(Agent::acp_permission_response(&g.pending_perms[&request], "allow").unwrap()["result"]["outcome"]["optionId"], "yes");
    }

    #[test]
    fn approval_snapshot_reads_only_the_requesting_chat_without_selecting_it() {
        let _config = isolate_config();
        let a = Agent::new(Box::new(|_, _| {}), Config::default());
        let shown = a.snapshot().chat;
        let waiting = {
            let mut g = lock(&a.inner);
            let waiting = g.next_chat;
            g.next_chat += 1;
            g.chats.insert(waiting, Chat::new(Selection { agent: "pi".into(), ..Default::default() }));
            assert!(g.enter(Some(waiting)));
            g.listed = true;
            a.push(&mut g, "assistant", "Other transcript".into(), Value::Null);
            a.on_pi(&mut g, json!({ "type": "extension_ui_request", "id": "q", "method": "confirm", "title": "Continue?" }));
            g.leave();
            waiting
        };

        let approval = a.approval_snapshot(None);
        assert_eq!(approval["chat"], waiting);
        assert_eq!(approval["items"].as_array().unwrap().len(), 1);
        assert_eq!(approval["items"][0]["text"], "Continue?");
        assert_eq!(a.snapshot().chat, shown);
        {
            let mut g = lock(&a.inner);
            assert!(g.enter(Some(waiting)));
            a.expire_questions(&mut g);
            g.leave();
        }
        assert_eq!(a.approval_snapshot(Some(waiting))["items"], json!([]));
        assert!(a.approval_snapshot(None).is_null());
    }

    #[test]
    fn desktop_approval_skips_the_displayed_chat_but_keeps_other_requests() {
        let _config = isolate_config();
        let a = Agent::new(Box::new(|_, _| {}), Config::default());
        let shown = a.snapshot().chat;
        let ask = |g: &mut Inner| {
            g.listed = true;
            a.on_pi(g, json!({ "type": "extension_ui_request", "id": "same", "method": "confirm", "title": "Continue?" }));
        };
        ask(&mut lock(&a.inner));
        assert!(a.snapshot().waiting_elsewhere); // transcript tucked away
        assert_eq!(a.mark_read(None, Some(shown)), Some(shown)); // visible even without focus
        assert!(!a.snapshot().waiting_elsewhere);
        assert!(a.approval_snapshot(None).is_null()); // stale clicks cannot open it
        assert!(a.approval_snapshot(Some(shown)).is_null()); // an already-opening review must yield too

        let other = {
            let mut g = lock(&a.inner);
            let id = g.next_chat;
            g.next_chat += 1;
            g.chats.insert(id, Chat::new(Selection { agent: "pi".into(), ..Default::default() }));
            assert!(g.enter(Some(id)));
            ask(&mut g);
            g.leave();
            id
        };
        assert!(a.snapshot().waiting_elsewhere);
        assert_eq!(a.approval_snapshot(None)["chat"], other);
        a.mark_read(None, None); // closing chat or showing Settings makes the inline card unavailable
        assert_eq!(a.approval_snapshot(None)["chat"], shown);
    }

    // These tests save open chats; `isolate_config` keeps that out of the real settings.
    use crate::tests::isolate_config;

    #[test]
    fn unread_replies_survive_a_restart_until_read() {
        let _config = isolate_config();
        let selection = Selection { project: "p".into(), worktree: "w".into(), agent: "pi".into(), conversation: "c1".into() };
        let other = Selection { conversation: "c2".into(), ..selection.clone() };
        let cfg = Config {
            last: selection.clone(),
            open_chats: vec![
                SavedOpenChat { selection: selection.clone(), title: "one".into(), unread: true },
                SavedOpenChat { selection: other.clone(), title: "two".into(), unread: true },
            ],
            ..Config::default()
        };
        let a = Agent::new(Box::new(|_, _| {}), cfg);
        let mut g = lock(&a.inner);
        assert!(g.chat_list().iter().all(|c| c.unread), "both restored as unread");
        // closed bubble: marking read does nothing
        drop(g);
        a.mark_read(None, None);
        g = lock(&a.inner);
        assert!(g.chats[&g.shown].unread);
        // chat on screen: the shown one clears, the other stays unread and is saved so
        g.chat_open = true;
        let shown = g.shown;
        drop(g);
        a.mark_read(Some(shown), Some(shown));
        let g = lock(&a.inner);
        let saved = g.saved_open_chats();
        assert!(!saved.iter().find(|c| c.selection.conversation == "c1").unwrap().unread);
        assert!(saved.iter().find(|c| c.selection.conversation == "c2").unwrap().unread);
    }

    #[test]
    fn switching_agents_resumes_the_last_visited_chat_in_the_same_worktree() {
        let _config = isolate_config();
        let a = Agent::new(Box::new(|_, _| {}), Config::default());
        let pi = Selection { project: "p".into(), worktree: "w".into(), agent: "pi".into(), ..Default::default() };
        let claude = Selection { agent: "claude".into(), ..pi.clone() };
        let first = a.select(Selection { conversation: "older".into(), ..pi.clone() });
        let second = a.select(Selection { conversation: "newer".into(), ..pi.clone() });
        a.show_chat(first.chat).unwrap();
        a.select(Selection { project: "other".into(), worktree: "other".into(), conversation: "other".into(), ..pi.clone() });
        assert_eq!(a.select_agent(claude.clone()).selection, claude, "no prior Claude chat");
        let claude_chat = a.select(Selection { conversation: "claude-chat".into(), ..claude.clone() });
        assert_eq!(a.select_agent(pi.clone()).chat, first.chat, "visit order, not creation or worktree order");
        assert_eq!(a.select_agent(claude.clone()).chat, claude_chat.chat);

        let saved = config::load();
        let restored = Agent::new(Box::new(|_, _| {}), saved);
        let pi_again = restored.select_agent(pi.clone());
        assert_eq!(pi_again.selection.conversation, "older", "resume survives restoring Luna");
        let blank = restored.select(pi.clone());
        assert_ne!(blank.chat, pi_again.chat);
        assert!(blank.items.is_empty() && blank.selection.conversation.is_empty(), "explicit New stays new");

        restored.unlist_chat(pi_again.chat);
        restored.select_agent(claude);
        assert_eq!(restored.select_agent(pi).selection, second.selection, "do not resurrect a removed chat");
    }

    #[test]
    fn working_dots_target_the_last_visited_working_chat_outside_the_focused_transcript() {
        let _config = isolate_config();
        let a = Agent::new(Box::new(|_, _| {}), Config::default());
        let pi = Selection { agent: "pi".into(), worktree: "w".into(), ..Default::default() };
        let first = a.select(Selection { conversation: "first".into(), ..pi.clone() });
        let second = a.select(Selection { conversation: "second".into(), ..pi.clone() });
        a.show_chat(first.chat).unwrap();
        let idle = a.select(pi.clone());
        {
            let mut g = lock(&a.inner);
            g.chats.get_mut(&first.chat).unwrap().busy = true;
            g.chats.get_mut(&second.chat).unwrap().busy = true;
        }
        assert_eq!(a.snapshot().chat, idle.chat);
        assert_eq!(a.working_chat(), Some(first.chat), "prefer last visit, not last created or last open");
        a.mark_read(Some(idle.chat), Some(idle.chat));
        assert!(a.snapshot().working_elsewhere, "work is available beside an idle chat");
        a.show_chat(first.chat).unwrap();
        a.mark_read(Some(first.chat), Some(first.chat));
        assert!(a.snapshot().working_elsewhere, "keep the shortcut when both the focused chat and another chat are working");
        assert_eq!(a.working_chat(), Some(second.chat), "skip the focused transcript at click time too");
        lock(&a.inner).chats.get_mut(&second.chat).unwrap().busy = false;
        assert!(!a.snapshot().working_elsewhere, "hide the shortcut when only the focused chat is working");
        assert_eq!(a.working_chat(), None);
        a.clear_read_focus();
        assert_eq!(a.working_chat(), None, "native focus loss doesn't hide the transcript");
        a.mark_read(None, Some(first.chat));
        assert!(!a.snapshot().working_elsewhere, "no second set of dots under the visible chat");
        assert_eq!(a.working_chat(), None);
        a.mark_read(None, None);
        assert!(a.snapshot().working_elsewhere, "the shortcut returns when the transcript is tucked away or covered");
        assert_eq!(a.working_chat(), Some(first.chat));
        lock(&a.inner).chats.get_mut(&second.chat).unwrap().busy = true;
        // A blank chat isn't listed once you leave it; open a fresh idle chat.
        let idle = a.select(pi);

        lock(&a.inner).chats.get_mut(&first.chat).unwrap()
            .pending_perms.insert("permission".into(), Value::Null);
        assert_eq!(a.working_chat(), Some(second.chat), "waiting for input isn't working");
        a.unlist_chat(second.chat);
        assert_eq!(a.working_chat(), None, "don't open an unrelated or unlisted chat");
        assert!(!a.snapshot().working_elsewhere, "no clickable dots for unlisted work");
        assert_eq!(a.snapshot().chat, idle.chat);
    }

    #[test]
    fn a_stale_reply_does_not_reopen_an_unlisted_chat() {
        let a = Agent::new(Box::new(|_, _| {}), Config::default());
        let other = {
            let mut g = lock(&a.inner);
            let other = g.next_chat;
            let mut chat = Chat::new(g.sel.clone());
            chat.unread = true;
            g.chats.insert(other, chat);
            other
        };
        let shown = a.snapshot().chat;
        assert!(a.show_chat_for(other, true, || true).is_err());
        assert!(a.show_chat_for(other + 1, true, || true).is_err());
        assert_eq!(a.snapshot().chat, shown);
    }

    #[test]
    fn a_superseded_showing_does_not_select_a_valid_chat() {
        let _config = isolate_config();
        let a = Agent::new(Box::new(|_, _| {}), Config::default());
        let sel = Selection { agent: "pi".into(), worktree: "w".into(), ..Default::default() };
        let target = a.select(Selection { conversation: "first".into(), ..sel.clone() });
        let current = a.select(Selection { conversation: "second".into(), ..sel });
        assert!(a.show_chat_for(target.chat, true, || false).is_err());
        assert_eq!(a.snapshot().chat, current.chat);
        assert_eq!(a.show_chat_for(target.chat, true, || true).unwrap().chat, target.chat);
    }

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
