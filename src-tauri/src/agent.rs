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
#[cfg(windows)]
use crate::util::hide_console;
use crate::util::{find_executable, now_ms, one_line};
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
    /// When it last changed, by its chat's own count (see `Have`).
    #[serde(skip)]
    rev: u64,
}

/// A transcript the page still has from showing a chat before: only what changed since `rev`
/// needs sending again. A long conversation is megabytes, and switching chats should be instant.
#[derive(serde::Deserialize, Clone, Copy, Debug)]
pub struct Have {
    chat: u64,
    transcript: u64,
    rev: u64,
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
    /// Which transcript this is (a new number when it's loaded afresh) and how far it goes.
    pub transcript: u64,
    pub rev: u64,
    /// `items` holds only what changed after this; the page has the rest.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub since: Option<u64>,
    /// An answer to the page without `items`: whether they went as a "reset" event (which
    /// arrives in order with everything else said in that chat).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sent: Option<bool>,
    pub busy: bool,
    pub compacting: bool,
    pub building: bool,
    /// See `build_wait_here`.
    pub build_wait: Value,
    pub any_working: bool,
    pub working_elsewhere: bool,
    pub waiting_elsewhere: bool,
    /// The chat whose transcript is on screen: a reply in it needs no "Reply" beside Luna.
    pub transcript_chat: Option<u64>,
    pub running: bool,
    pub unread: bool,
    /// What Luna calls the chosen agent (as in the chat's "Ask Claude").
    pub agent_name: String,
    /// Model and context as reported by this chat's agent, not estimates from the transcript.
    pub model: String,
    pub context: Option<ContextUsage>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
pub struct ContextUsage {
    pub(crate) used: u64,
    pub(crate) limit: u64,
}

pub(crate) fn claude_message_tokens(usage: &Value) -> Option<u64> {
    ["cache_creation_input_tokens", "cache_read_input_tokens", "output_tokens"]
        .into_iter().try_fold(usage["input_tokens"].as_u64()?, |sum, key| {
            sum.checked_add(usage[key].as_u64().unwrap_or(0))
        })
}

#[test]
fn claude_context_counts_cached_input_once() {
    assert_eq!(claude_message_tokens(&json!({
        "input_tokens": 4, "cache_creation_input_tokens": 20,
        "cache_read_input_tokens": 80, "output_tokens": 6
    })), Some(110));
    assert_eq!(claude_message_tokens(&json!({ "output_tokens": 4 })), None);
}

pub(crate) fn pi_context(stats: &Value) -> Option<ContextUsage> {
    let usage = &stats["contextUsage"];
    let used = usage["tokens"].as_u64()?;
    let limit = usage["contextWindow"].as_u64()?;
    (limit > 0).then_some(ContextUsage { used, limit })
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
    pub compacting: bool,
    pub building: bool,
    pub unread: bool,
    pub waiting_for_you: bool,
    /// Unread is retained for an archived widget, but it has no desktop reply target.
    pub reply_available: bool,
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
    /// Change it only through `push`, `update` and `append_assistant`, or number it anew.
    items: Vec<Item>,
    transcript: u64,
    rev: u64,
    pub busy: bool,
    compacting: bool,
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
    /// Metadata from this chat's agent process, isolated from other open chats.
    reported_model: String,
    context_usage: Option<ContextUsage>,
    claude_last_usage: Option<u64>,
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
            transcript: fresh_generation(),
            rev: 0,
            busy: false,
            compacting: false,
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
            reported_model: String::new(),
            context_usage: None,
            claude_last_usage: None,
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

    #[cfg(any(all(windows, feature = "local-build"), test))]
    fn can_park_for_build(&self, cfg: &Config) -> bool {
        matches!(proto_of(cfg, &self.sel.agent), Proto::Pi | Proto::Claude)
            && !self.busy && !self.compacting && self.pi_acts.is_empty()
            && !self.waiting_for_you() && self.waiting.is_empty()
    }

    /// The transcript is changing: the number for what changed.
    fn changed(&mut self) -> u64 {
        self.rev += 1;
        self.rev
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
    build_running: Option<(u64, u64)>,
    build_wait: Option<BuildWait>,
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
    /// While answering the page: the transcripts it has, and whether one went to it.
    have: Vec<Have>,
    sent_transcript: bool,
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

/// Why new code isn't being built yet.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(not(all(windows, feature = "local-build")), allow(dead_code))]
enum BuildHold {
    /// Nothing says which chat it belongs to.
    NoChat,
    /// Its chat isn't among the open ones.
    Closed,
    /// Another chat is working.
    Working,
    /// Its chat has a question or an approval for you.
    NeedsYou(String),
    /// Its chat has to be opened first.
    Asleep(String),
    /// It was tried just now and couldn't start.
    Refused(String),
}

/// New code waiting to be built, and the folders (path keys) whose chats say so.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(not(all(windows, feature = "local-build")), allow(dead_code))]
struct BuildWait {
    update: String,
    places: Vec<String>,
    hold: BuildHold,
}

impl Inner {
    /// What this chat says above its message box about a build that's waiting: `build` names the
    /// update if it can be built right here. Null: nothing to say.
    fn build_wait_here(&self, chat: &Chat) -> Value {
        let Some(wait) = &self.build_wait else { return Value::Null };
        // (its own work is on screen already)
        if self.build_running.is_some() || chat.busy || !wait.places.contains(&crate::util::path_key(&chat.sel.worktree)) { return Value::Null; }
        let (name, saved) = (&wait.update, !chat.sel.conversation.is_empty());
        let text = match &wait.hold {
            BuildHold::NoChat if saved => format!("New code in {name} is ready. Build it in this chat?"),
            BuildHold::NoChat => format!("New code in {name} is ready to build. Open the chat it belongs in."),
            BuildHold::Closed if saved => format!("New code in {name} is ready, but its chat is closed. Build it here instead?"),
            BuildHold::Closed => format!("New code in {name} is ready, but its chat is closed. Open that chat again to build it."),
            BuildHold::Working => format!("New code in {name} builds once the other chats finish."),
            BuildHold::NeedsYou(title) => format!("New code in {name} builds once you answer in “{title}”."),
            BuildHold::Asleep(title) => format!("Open “{title}” to build the new code in {name}."),
            BuildHold::Refused(why) => format!("The build of {name} hasn't started; Luna keeps trying. {why}"),
        };
        let here = saved && matches!(wait.hold, BuildHold::NoChat | BuildHold::Closed) && !chat.waiting_for_you() && chat.waiting.is_empty();
        json!({ "text": text, "build": here.then_some(name) })
    }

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
        // A widget's Customize chat isn't where Chat reopens.
        if !crate::widget_workspace::owns(&shown.sel.worktree) {
            self.cfg.last = shown.sel.clone();
            // Only a listed conversation should be restored as selected on restart.
            if !shown.listed {
                self.cfg.last.conversation.clear();
            }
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
        self.build_running.is_some() || self.chats.values().any(|c| c.busy && !c.waiting_for_you())
    }

    /// The chat an update's automatic build goes to, or why it has to wait. A previously used
    /// conversation owns its update's cards, even when another chat is shown. An unassigned update
    /// can start only in a single open conversation for its exact worktree.
    #[cfg(any(all(windows, feature = "local-build"), test))]
    fn build_chat(&self, root: &std::path::Path) -> Result<u64, BuildHold> {
        if self.any_working() { return Err(BuildHold::Working); }
        let root = crate::util::path_key(root.to_str().ok_or(BuildHold::NoChat)?);
        let owner = self.cfg.build_chats.get(&root);
        let mut chats = self.chats.iter().filter(|&(&id, c)| {
            (id == self.shown || c.listed) && !c.sel.conversation.is_empty()
                && !crate::widget_workspace::restricted_path(&c.sel.worktree)
                && owner.map_or_else(|| crate::util::path_key(&c.sel.worktree) == root, |sel| same_conversation(sel, &c.sel))
        });
        let (&id, c) = chats.next().ok_or(if owner.is_some() { BuildHold::Closed } else { BuildHold::NoChat })?;
        if chats.next().is_some() { return Err(BuildHold::NoChat); }
        if c.waiting_for_you() { return Err(BuildHold::NeedsYou(c.title())); }
        if c.busy || c.compacting || !c.waiting.is_empty() { return Err(BuildHold::Working); }
        // Don't start a saved ACP session solely to make a place for a build card.
        if c.lazy && proto_of(&self.cfg, &c.sel.agent) == Proto::Acp { return Err(BuildHold::Asleep(c.title())); }
        Ok(id)
    }

    #[cfg(any(all(windows, feature = "local-build"), test))]
    fn remember_build_chat(&mut self, root: &std::path::Path) {
        let Some(root) = root.to_str().map(crate::util::path_key) else { return };
        let sel = self.sel.clone();
        if sel.conversation.is_empty() || self.cfg.build_chats.get(&root).is_some_and(|old| same_conversation(old, &sel)) { return; }
        self.cfg.build_chats.insert(root, sel);
        self.save_chats();
    }

    fn building(&self, id: u64, chat: &Chat) -> bool {
        self.build_running == Some((id, chat.transcript))
    }

    fn working_target(&self) -> Option<u64> {
        self.chats.iter()
            .filter(|&(&id, chat)| Some(id) != self.transcript_chat && chat.listed
                && (self.building(id, chat) || (chat.busy && !chat.waiting_for_you())))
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
                compacting: c.busy && c.compacting,
                building: self.building(*id, c),
                unread: c.unread,
                waiting_for_you: c.waiting_for_you(),
                reply_available: !c.unread || crate::widget_workspace::can_offer_reply(&self.cfg, &c.sel.worktree),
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
type Emitter = dyn Fn(&str, Value) + Send + Sync;
pub type EmitFn = Box<Emitter>;

#[cfg(all(windows, feature = "local-build"))]
struct AutoBuildOffer {
    transcript: u64,
    revision: u64,
    generation: u64,
    root: std::path::PathBuf,
    code: crate::luna_build::CodeFingerprint,
}

#[cfg(all(windows, feature = "local-build"))]
impl AutoBuildOffer {
    fn matches(&self, chat: &Chat) -> bool {
        self.transcript == chat.transcript && self.revision == chat.rev && self.generation == chat.generation
            && crate::luna_build::offer_scope(&self.root, &chat.sel.worktree)
    }
}

/// Where a local build is, for its card in the chat (`updateBuildNote` in chat.js).
#[cfg(any(all(windows, feature = "local-build"), test))]
pub(crate) struct BuildStep {
    step: &'static str,
    note: &'static str,
    /// How many of its four stages are done.
    done: u8,
    /// When it started running (ms): the card counts from there. None: not running yet.
    started: Option<u64>,
}

#[cfg(any(all(windows, feature = "local-build"), test))]
impl BuildStep {
    pub(crate) fn before(step: &'static str, note: &'static str) -> Self {
        Self { step, note, done: 0, started: None }
    }
    pub(crate) fn running((step, done): (&'static str, u8), started: u64) -> Self {
        Self { step, note: "Chat replies resume when it finishes.", done, started: Some(started) }
    }
    fn text(&self) -> String { format!("{}. {}", self.step, self.note) }
    fn meta(&self) -> Value {
        json!({ "buildWorking": true, "buildNotice": "build",
            "build": { "step": self.step, "note": self.note, "done": self.done, "started": self.started } })
    }
}

pub struct Agent {
    pub inner: Mutex<Inner>,
    emit: Arc<Emitter>,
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
        // Main Chat must not start in an old widget selection, even if a previous
        // version saved one as the ordinary startup selection.
        let selection = if crate::widget_workspace::owns(&cfg.last.worktree) { Selection::default() } else { cfg.last.clone() };
        let mut last = Chat::new(selection);
        last.listed = !last.sel.conversation.is_empty();
        last.lazy = last.listed && proto_of(&cfg, &last.sel.agent) == Proto::Acp;
        let mut chats = BTreeMap::from([(1, last)]);
        let mut next_chat = 2;
        for (visit, saved) in cfg.open_chats.iter().enumerate() {
            // (nor a chat whose widget or New Widget draft was deleted)
            if saved.selection.conversation.is_empty() || crate::widget_workspace::orphaned(&cfg, &saved.selection.worktree) {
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
                build_running: None,
                build_wait: None,
                own_writes: HashMap::new(),
                chats,
                next_chat,
                next_visit,
                shown: 1,
                cur: 1,
                have: vec![],
                sent_transcript: false,
            }),
            emit: emit.into(),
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
                // (out of sight, a few times a second is plenty)
                let seen = weak.upgrade().is_some_and(|a| lock(&a.inner).chat_open);
                std::thread::sleep(Duration::from_millis(if seen { 16 } else { 250 }));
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
            "compacting": g.busy && g.compacting,
            "building": g.building(g.cur, g),
            "buildWait": g.build_wait_here(g),
            "anyWorking": g.any_working(),
            "workingElsewhere": g.working_elsewhere(),
            "completedReply": completed_reply,
            "unread": g.unread,
            "waitingForYou": g.waiting_for_you(),
            "waitingElsewhere": g.approval_target().is_some(),
            "transcriptChat": g.transcript_chat,
            "selection": g.sel,
            "agentName": g.cfg.spoken_name(&g.sel.agent),
            "model": g.reported_model,
            "context": g.context_usage,
            "chats": g.chat_list(),
        }));
    }

    /// The chat on screen, all over again (only ever the one on screen), or what changed in it
    /// since the page last had it.
    fn emit_reset(&self, g: &mut Inner) {
        if g.cur == g.shown {
            let had = g.have.iter().find(|h| h.chat == g.cur && h.transcript == g.transcript && h.rev <= g.rev).map(|h| h.rev);
            let mut snap = snapshot_without_items(g);
            snap.since = had;
            snap.items = g.items.iter().filter(|i| had.is_none_or(|rev| i.rev > rev)).cloned().collect();
            g.sent_transcript = true;
            self.tell_chat(json!({ "kind": "reset", "chat": g.cur, "snapshot": snap }));
        }
    }

    fn push(&self, g: &mut Inner, role: &str, text: String, meta: Value) -> u64 {
        let id = g.next_id;
        g.next_id += 1;
        if role == "assistant" && !text.trim().is_empty() {
            g.turn_reply = Some(id);
        }
        let item = Item { id, role: role.into(), text, meta, rev: g.changed() };
        self.emit_item(g.cur, &item);
        g.items.push(item);
        id
    }

    fn update<F: FnOnce(&mut Item)>(&self, g: &mut Inner, id: u64, f: F) {
        let (chat, rev) = (g.cur, g.changed());
        if let Some(item) = g.items.iter_mut().rev().find(|i| i.id == id) {
            f(item);
            item.rev = rev;
            let copy = item.clone();
            self.emit_item(chat, &copy);
        }
    }

    fn append_assistant(&self, g: &mut Inner, delta: &str) {
        match g.streaming {
            Some(id) => {
                // Send only the new text; the UI appends it. Re-sending the whole
                // message on every token made long replies cost O(n²).
                let (chat, rev) = (g.cur, g.changed());
                if let Some(item) = g.items.iter_mut().rev().find(|i| i.id == id) {
                    item.text.push_str(delta);
                    item.rev = rev;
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
        g.compacting = false;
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
            let preview = if crate::widget_workspace::owns(&g.sel.worktree) { None } else {
                g.items.iter().rev().find(|item| Some(item.id) == reply)
                    .and_then(|item| crate::companion::reply_preview(&item.text))
            };
            // A widget's chat is named by its widget, so the notice says where it is.
            let speaker = crate::widget_workspace::chat_place(&g.cfg, &g.sel.worktree)
                .map(|place| place.speaker()).unwrap_or_else(|| g.cfg.spoken_name(&g.sel.agent));
            self.tell_chat(json!({
                "kind": "finished", "chat": g.cur,
                "replyAgent": speaker, "preview": preview,
            }));
        }
    }

    /// Say why new code isn't being built, in the chat on screen (None: nothing waits).
    #[cfg(any(all(windows, feature = "local-build"), test))]
    fn say_build_waits(&self, wait: Option<BuildWait>) {
        let mut g = lock(&self.inner);
        if g.build_wait == wait { return; }
        g.build_wait = wait;
        g.leave();
        self.emit_status(&g);
    }

    /// Offer a build once new code has settled, whoever wrote it: this chat's agent, another
    /// program or you. It looks outside the chat lock and doesn't wait for the panel to open.
    #[cfg(all(windows, feature = "local-build"))]
    pub(crate) fn watch_build_inputs(self: &Arc<Self>) {
        let owner = Arc::downgrade(self);
        std::thread::spawn(move || {
            use crate::luna_build as runner;
            use crate::luna_build_watch::{ChangeWatch, CodeCache};
            let mut interrupted = runner::take_interrupted();
            let mut watches = std::collections::BTreeMap::<std::path::PathBuf, (ChangeWatch, CodeCache)>::new();
            while let Some(agent) = owner.upgrade() {
                let mut waits = None; // (the first is said; the next takes its place)
                if !runner::automatic_enabled() {
                    watches.clear();
                    runner::cancel_storage_recovery();
                } else if !runner::active() {
                    let roots = runner::targets();
                    watches.retain(|root, _| roots.contains(root));
                    for root in roots {
                        let (watch, cache) = watches.entry(root.clone()).or_insert_with(|| {
                            runner::restore_storage_retry(&root);
                            let resume = interrupted.as_ref() == Some(&root);
                            if resume { interrupted = None; }
                            (if resume { ChangeWatch::resume() } else { ChangeWatch::default() }, CodeCache::default())
                        });
                        let Some(code) = watch.sample_with_recovery(runner::live_code(&root, cache), |_| runner::storage_recovered(&root)) else { continue; };
                        if runner::already_offered(&root, code) {
                            watch.handled(code);
                            continue;
                        }
                        let target = {
                            let mut g = lock(&agent.inner);
                            g.build_chat(&root).and_then(|id| {
                                if runner::offer_scope(&root, &g.chats[&id].sel.worktree) { Ok(id) } else { Err(BuildHold::NoChat) }
                            }).map(|id| {
                                g.enter(Some(id));
                                if g.lazy {
                                    // Don't switch chats or start an agent just to report a build.
                                    g.lazy = false;
                                    agent.load_selection_history(&mut g);
                                }
                                let offer = AutoBuildOffer { transcript: g.transcript, revision: g.rev,
                                    generation: g.generation, root: root.clone(), code };
                                g.leave();
                                (id, offer)
                            })
                        };
                        let hold = match target {
                            Ok((chat, offer)) => {
                                agent.say_build_waits(None);
                                match agent.build_luna(Some(chat), None, Some(offer)) {
                                    Ok(true) => { watch.handled(code); continue; }
                                    Ok(false) => continue, // (something changed just then: looked at again next time)
                                    Err(why) => BuildHold::Refused(why),
                                }
                            }
                            Err(hold) => hold,
                        };
                        waits.get_or_insert_with(|| BuildWait { update: runner::update_name(&root), places: runner::chat_places(&root), hold });
                    }
                }
                agent.say_build_waits(waits);
                drop(agent);
                std::thread::sleep(Duration::from_secs(5));
            }
        });
    }

    /// As soon as a new conversation's first message is on its way (or, failing that, once it is
    /// answered), hand Luna's title writer the job (see `titles`). Whichever agent it is, it asks
    /// that agent first. This only describes the job: it waits for nothing and can't change the chat.
    fn title_new_conversation(&self, g: &Inner) {
        // (a widget's chat is named by its own agent too, in a request of its own)
        let widget = crate::widget_workspace::owns(&g.sel.worktree);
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
        let Some(first) = said.next() else { return };
        // only the first turn (a widget chat from before they had names gets one at its next)
        if said.next().is_some() && !widget { return; }
        let selection = g.sel.clone();
        let emit = Arc::clone(&self.emit);
        titles::start(titles::Job {
            agent: g.sel.agent.clone(),
            id: g.sel.conversation.clone(),
            first_said: first.text.clone(),
            writers: titles::chain(own,
                g.cfg.builtin_connected("claude").then_some(&g.cfg.claude_path),
                g.cfg.builtin_connected("pi").then_some(&g.cfg.pi_path),
            ),
        }, move |written| {
            // Built-in histories may have been named while the job was running.
            // Use the same precedence as the saved list, not just the AI result.
            let title = sessions::conversation_title(&selection.agent, &selection.worktree, &selection.conversation)
                .unwrap_or_else(|| written.to_owned());
            emit("chat-title", json!({ "selection": selection, "title": title }));
        });
    }

    // ---------- selection ----------

    fn load_selection_history(&self, g: &mut Inner) {
        g.items.clear();
        g.transcript = fresh_generation();
        g.streaming = None;
        g.turn_reply = None;
        g.tool_items.clear();
        g.pending_perms.clear();
        let sel = g.sel.clone();
        if sel.worktree.is_empty() || sel.conversation.is_empty() {
            return;
        }
        let kind = crate::setup::conversation_kind(&g.cfg, &sel.agent);
        let history = sessions::load_history(kind, &sel.worktree, &sel.conversation, usize::MAX);
        let row = |g: &mut Inner, role: String, text: String, meta: Value| {
            let id = g.next_id;
            g.next_id += 1;
            let rev = g.changed();
            g.items.push(Item { id, role, text, meta, rev });
        };
        // (Luna's own card for her latest build isn't in the agent's file)
        #[cfg(any(all(windows, feature = "local-build"), test))]
        let build = crate::luna_build_result::LastBuild::load().and_then(|b| Some((b.place(&sel, &history)?, b)));
        #[cfg(any(all(windows, feature = "local-build"), test))]
        let built = |g: &mut Inner, at: usize| if let Some((_, b)) = build.as_ref().filter(|(place, _)| *place == at) {
            row(g, "info".into(), b.text().into(), b.meta());
        };
        #[cfg(not(any(all(windows, feature = "local-build"), test)))]
        let built = |_: &mut Inner, _: usize| {};
        let end = history.len();
        for (i, h) in history.into_iter().enumerate() {
            built(g, i);
            row(g, h.role, h.text, json!({ "history": true }));
        }
        built(g, end);
    }

    /// Read a conversation about to be shown before taking the chat's lock: a long one
    /// takes a moment, and nothing else (an opening, a status) should wait for it.
    fn warm_selection(&self, sel: &Selection) {
        if sel.worktree.is_empty() || sel.conversation.is_empty() {
            return;
        }
        let kind = {
            let g = lock(&self.inner);
            if g.chats.values().any(|c| same_conversation(&c.sel, sel)) {
                return; // already open: shown as it is, not read again
            }
            crate::setup::conversation_kind(&g.cfg, &sel.agent)
        };
        sessions::warm_history(kind, &sel.worktree, &sel.conversation);
    }

    #[cfg(test)]
    pub fn select(self: &Arc<Self>, sel: Selection) -> Snapshot {
        self.select_for_page(sel, false, vec![]);
        snapshot(&lock(&self.inner))
    }

    /// The page asked for a chat. The transcript goes to it as an event, less what it has.
    /// `resume`: on an agent switch, return to its last open chat in this worktree if there is one.
    pub fn select_for_page(self: &Arc<Self>, sel: Selection, resume: bool, have: Vec<Have>) -> Snapshot {
        self.warm_selection(&sel);
        let mut g = lock(&self.inner);
        g.leave();
        self.answer_page(&mut g, have, |me, g| match g.recent_chat(&sel).filter(|_| resume) {
            Some(id) => me.switch_to(g, id),
            None => me.reselect(g, sel),
        })
    }

    fn answer_page(self: &Arc<Self>, g: &mut Inner, have: Vec<Have>, work: impl FnOnce(&Arc<Self>, &mut Inner)) -> Snapshot {
        (g.have, g.sent_transcript) = (have, false);
        work(self, g);
        g.have.clear();
        Snapshot { sent: Some(g.sent_transcript), ..snapshot_without_items(g) }
    }

    #[cfg(test)]
    pub fn select_agent(self: &Arc<Self>, sel: Selection) -> Snapshot {
        self.select_for_page(sel, true, vec![]);
        snapshot(&lock(&self.inner))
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

    /// The widget (its place in her menu) an open chat is about, if it's about one.
    pub fn widget_of_chat(&self, chat: u64) -> Option<usize> {
        let g = lock(&self.inner);
        let workspace = crate::widget_workspace::workspace_of(&g.chats.get(&chat)?.sel.worktree)?;
        g.cfg.shortcuts.iter().position(|s| s.workspace.as_deref() == Some(workspace.as_str()))
    }

    /// Show an open chat by its id. Restored entries open only when selected.
    #[cfg(test)]
    pub fn show_chat(self: &Arc<Self>, chat: u64) -> Result<Snapshot, String> {
        self.show_chat_for(chat, false, vec![], || true)?;
        Ok(snapshot(&lock(&self.inner)))
    }

    pub fn show_chat_for(self: &Arc<Self>, chat: u64, notice: bool, have: Vec<Have>, still_current: impl FnOnce() -> bool) -> Result<Snapshot, String> {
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
        // Already the chat on screen (a desktop pill for the chat you just left, say): the
        // page has its transcript. Don't resend and re-render it (a `reset` rebuilds every
        // row, costing a full-history copy and IPC on each opening), or save the list.
        if chat == g.shown && chat == g.cur && !g.lazy {
            g.visit(chat);
            self.emit_status(&g);
            return Ok(Snapshot { sent: Some(false), ..snapshot_without_items(&g) });
        }
        Ok(self.answer_page(&mut g, have, |me, g| me.switch_to(g, chat)))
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
        self.answer_page(&mut g, vec![], |me, g| {
            let Some(entry) = g.chats.get_mut(&chat) else { return };
            entry.listed = false;
            if chat == g.shown {
                let sel = Selection { conversation: String::new(), ..g.sel.clone() };
                me.reselect(g, sel);
            } else {
                me.drop_if_idle(g, chat);
                g.save_chats();
                me.emit_status(g);
            }
        })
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

    /// A widget or New Widget draft was deleted: its chats close (the one on screen is
    /// only unlisted, since it is being left) and they're no longer saved or offered.
    pub fn close_orphaned_chats(self: &Arc<Self>) {
        let mut g = lock(&self.inner);
        let ids: Vec<u64> = g.chats.iter()
            .filter(|(_, c)| crate::widget_workspace::orphaned(&g.cfg, &c.sel.worktree)).map(|(id, _)| *id).collect();
        if ids.is_empty() { return; }
        for id in ids {
            if id == g.shown {
                if let Some(c) = g.chats.get_mut(&id) { c.listed = false; }
            } else {
                self.stop_chat(&mut g, id);
                g.chats.remove(&id);
            }
        }
        g.save_chats();
        self.emit_status(&g);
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
            if mtime != 0 && age_ms < 120_000 && !sessions::is_authored(&g.sel.conversation) && !luna_wrote_last(mtime, g.own_writes.get(&g.sel.conversation).copied()) {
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

    /// You've begun typing: have Pi ready by the time you send (it takes seconds to start, and
    /// reads the whole conversation), and hear its model and context meanwhile. Opening Chat
    /// never starts it: looking costs nothing. Never a widget or a background chat.
    pub fn detect_pi_metrics(self: &Arc<Self>, chat: u64) {
        let mut g = lock(&self.inner);
        if g.cur != chat || g.shown != chat || crate::widget_workspace::owns(&g.sel.worktree)
            || g.sel.agent != "pi" || g.sel.worktree.is_empty() || g.proc.is_some() {
            return;
        }
        g.last_activity = Instant::now(); // (or it would count as idle since your last message)
        let _ = self.spawn(&mut g);
    }

    pub fn snapshot(&self) -> Snapshot {
        snapshot(&lock(&self.inner))
    }

    /// How the chats are, without the transcript.
    #[cfg(windows)]
    pub fn status(&self) -> Snapshot {
        snapshot_without_items(&lock(&self.inner))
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
        let had = g.transcript_chat;
        g.transcript_chat = transcript.filter(|id| *id == g.shown);
        g.visible_chat = chat.filter(|id| Some(*id) == g.transcript_chat);
        g.leave();
        let read = g.seen() && g.unread;
        if read {
            g.unread = false;
            g.save_chats();
        }
        // (which chat is on screen decides what shows beside Luna)
        if read || had != g.transcript_chat || had_dots != g.working_elsewhere() || had_approval != g.approval_target().is_some() {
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
        g.compacting = false;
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
        #[cfg(all(windows, feature = "local-build"))]
        crate::write_scope::check_agent_launch()?;
        let sel = g.sel.clone();
        if crate::widget_workspace::restricted_path(&sel.worktree) {
            return Err("The ordinary runner is unavailable in Widget Customize.".into());
        }
        g.cfg.ensure_agent_connected(&sel.agent)?;
        if sel.worktree.is_empty() {
            return Err("Pick a project first.".into());
        }
        if !std::path::Path::new(&sel.worktree).is_dir() {
            return Err(format!("Folder not found: {}", sel.worktree));
        }
        let proto = proto_of(&g.cfg, &sel.agent);
        let options = g.cfg.options(&sel.agent);
        let opt = |k: &str| options.get(k).filter(|v| !v.is_empty());
        let limited = |exe: &std::path::Path| limited(&g.cfg, &sel, exe);
        let mut args: Vec<String> = vec![];
        let cmd = match proto {
            Proto::OneShot => return Err("This agent runs one message at a time.".into()),
            Proto::Acp => {
                let def = self.custom_def(g)?;
                args = crate::util::split_args(&def.args);
                let mut c = limited(&find_program(&def)?);
                c.env("NO_COLOR", "1");
                c
            }
            Proto::Pi | Proto::Claude => {
                let (name, path) = if proto == Proto::Pi { ("pi", &g.cfg.pi_path) } else { ("claude", &g.cfg.claude_path) };
                let exe = find_executable(name, path).ok_or_else(|| format!("Couldn't find `{name}`. Install it, or set its full path in Settings."))?;
                let mut cmd = limited(&exe);
                sessions::apply_storage_env(&mut cmd, name);
                cmd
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
        g.reported_model.clear();
        g.context_usage = None;
        g.claude_last_usage = None;
        g.claude_init = None;
        g.acp = Default::default();
        match proto {
            // which session file Pi is using, so it can be resumed later
            Proto::Pi => {
                write_line(g, &json!({ "id": "luna-opening-state", "type": "get_state" }))?;
                // Queue both reads before Pi starts answering; there is no dependency
                // between them and another round-trip delays the footer.
                write_line(g, &json!({ "id": "luna-context", "type": "get_session_stats" }))?;
            }            // what Claude Code can do: its commands and models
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

    /// Only a trusted Main Chat settings control can change this grant.
    #[cfg(all(windows, feature = "local-build"))]
    pub(crate) fn chat_build_automation(&self, chat: u64, worktree: &str, enabled: Option<bool>, owner: usize) -> Result<Option<bool>, String> {
        let worktree = crate::util::path_key(worktree);
        let transcript = {
            let g = lock(&self.inner);
            // The settings picker hides the transcript but does not change the selected chat.
            let current = g.chats.get(&chat).filter(|c| {
                g.shown == chat && crate::util::path_key(&c.sel.worktree) == worktree
                    && crate::luna_build::auto_scope(&c.sel.worktree)
                    && !crate::widget_workspace::restricted_path(&c.sel.worktree)
            });
            let Some(enabled) = enabled else { return Ok(current.map(|_| crate::luna_build::enabled_for(&worktree))); };
            let c = current.ok_or("Open the configured Luna project to change its automatic builds.")?;
            if !enabled { return crate::luna_build::disable_automation(&worktree).map(Some); }
            c.transcript
        };
        self.enable_build_automation(chat, transcript, &worktree, owner).map(Some)
    }

    #[cfg(all(windows, feature = "local-build"))]
    fn enable_build_automation(&self, chat: u64, transcript: u64, worktree: &str, owner: usize) -> Result<bool, String> {
        let _active = crate::luna_build::ActiveBuild::begin()?;
        crate::write_scope::with_quiet_build(|| {
            let mut g = lock(&self.inner);
            if g.shown != chat || !g.enter(Some(chat)) {
                return Err("The chat changed before automatic builds could be enabled.".into());
            }
            let result: Result<(), String> = if g.transcript != transcript || crate::util::path_key(&g.sel.worktree) != worktree
                || !crate::luna_build::auto_scope(&g.sel.worktree)
                || crate::widget_workspace::restricted_path(&g.sel.worktree)
            {
                Err("The project changed before automatic builds could be enabled.".into())
            } else if g.busy || g.compacting || g.waiting_for_you() || !g.waiting.is_empty() {
                Err("Wait for this chat to finish before enabling automatic builds.".into())
            } else {
                if g.proc.is_some() { note_own_write(&mut g); }
                self.stop_proc(&mut g);
                self.emit_status(&g);
                Ok(())
            };
            g.leave();
            result
        }, || {
            // The checkbox was the explicit choice. Recheck the original chat after the
            // launch gate drains, in case the selection changed while it was stopping.
            let g = lock(&self.inner);
            let c = g.chats.get(&chat).ok_or(CLOSED)?;
            if g.shown != chat || c.transcript != transcript || crate::util::path_key(&c.sel.worktree) != worktree {
                return Err("The project changed before automatic builds could be enabled.".into());
            }
            drop(g);
            crate::luna_build::save_automation_choice(worktree, owner)
        })
    }

    #[cfg(any(all(windows, feature = "local-build"), test))]
    fn build_status(&self, g: &mut Inner, step: &BuildStep, target: (u64, u64), row: Option<u64>) {
        let started = step.started.is_some() && g.build_running.is_none();
        if started { g.build_running = Some(target); }
        if (g.cur, g.transcript) == target {
            if let Some(row) = row { self.update(g, row, |item| { item.text = step.text(); item.meta = step.meta(); }); }
        }
        if started { self.emit_status(g); }
    }

    #[cfg(any(all(windows, feature = "local-build"), test))]
    fn finish_build_status(&self, g: &mut Inner, chat: u64, transcript: u64, row: Option<u64>, outcome: Result<crate::luna_build_result::Finished, String>) {
        let ran = g.build_running.take() == Some((chat, transcript));
        if !g.enter(Some(chat)) || g.transcript != transcript {
            g.leave();
            if ran { self.emit_status(g); }
            return;
        }
        let warning = outcome.is_err();
        let (text, made) = match outcome {
            Ok(done) => (done.text, done.preview),
            Err(e) => (format!("Luna build: {e}"), None),
        };
        let preview = if warning { "Build failed." } else { "Build and tests passed." };
        let mut meta = json!({ "warn": warning, "buildNotice": "build" });
        if ran {
            let said = g.items.iter().rev().filter(|i| i.role == "user").map(|i| i.text.as_str());
            let last = crate::luna_build_result::LastBuild::new(&g.sel, said, !warning, text.clone(), made);
            if let Err(e) = last.keep() { crate::util::log(&format!("The build's result wasn't kept: {e}")); }
            meta = last.meta();
            meta["buildResult"] = json!(preview);
        }
        if let Some(row) = row {
            self.update(g, row, |item| { item.text = text; item.meta = meta; });
        } else {
            self.push(g, "info", text, meta);
        }
        let notify = ran && g.listed && !g.seen();
        if notify {
            g.unread = true;
            g.save_chats();
        }
        self.emit_status(g);
        if notify {
            self.tell_chat(json!({ "kind": "finished", "chat": chat, "replyAgent": "Luna", "preview": preview }));
        }
        g.leave();
    }

    /// Before something private is shown: end every quiet agent (its chat carries on with your next
    /// message). One that's busy is left alone, and nothing private is shown.
    pub(crate) fn rest_for_private_view(&self) -> Result<(), String> {
        let mut g = lock(&self.inner);
        if g.build_running.is_some() || g.chats.values().any(|c| c.busy || c.compacting || c.waiting_for_you() || !c.waiting.is_empty()) {
            return Err("An agent is still working or waiting for you. Try again when it's done.".into());
        }
        let running: Vec<u64> = g.chats.iter().filter(|(_, c)| c.proc.is_some()).map(|(&id, _)| id).collect();
        // Only these two can pick a conversation up again.
        if let Some(c) = running.iter().map(|id| &g.chats[id]).find(|c| !matches!(proto_of(&g.cfg, &c.sel.agent), Proto::Pi | Proto::Claude)) {
            return Err(format!("{} can't be paused. Remove its chat from Open chats, then try again.", g.cfg.spoken_name(&c.sel.agent)));
        }
        for id in running {
            if g.enter(Some(id)) {
                note_own_write(&mut g);
                self.stop_proc(&mut g);
                self.emit_status(&g);
            }
        }
        g.leave();
        Ok(())
    }

    /// Run the fixed local build outside the agent, reporting back only to this transcript.
    #[cfg(all(windows, feature = "local-build"))]
    pub(crate) fn build_luna_from_chat(&self, chat: Option<u64>, request: &str, name: Option<&str>) -> Result<bool, String> {
        self.build_luna(chat, Some((request, name)), None)
    }

    #[cfg(all(windows, feature = "local-build"))]
    fn build_luna(&self, chat: Option<u64>, request: Option<(&str, Option<&str>)>, auto: Option<AutoBuildOffer>) -> Result<bool, String> {
        let (chat, transcript, root) = {
            let g = lock(&self.inner);
            let id = chat.unwrap_or(g.shown);
            let c = g.chats.get(&id).ok_or(CLOSED)?;
            if crate::widget_workspace::restricted_path(&c.sel.worktree) { return Ok(false); }
            if auto.is_none() && (g.shown != id || g.transcript_chat != Some(id)) {
                return Err("Open Main Chat before requesting a Luna build.".into());
            }
            let root = match &auto {
                Some(offer) => offer.root.clone(),
                None => crate::luna_build::manual_target(&c.sel.worktree, request.and_then(|(_, name)| name))
                    .ok_or("Select the update's worktree, or from the Luna workspace send Build and test this update: followed by its registered folder name.")?,
            };
            if auto.as_ref().is_some_and(|offer| {
                g.any_working() || (!c.listed && g.shown != id) || c.busy || c.compacting
                    || c.waiting_for_you() || !c.waiting.is_empty() || !offer.matches(c)
            }) { return Ok(false); }
            (id, c.transcript, root)
        };
        let _active = crate::luna_build::ActiveBuild::begin()?;
        if auto.as_ref().is_some_and(|offer| crate::luna_build::already_offered(&root, offer.code)) { return Ok(true); }
        let progress_row = std::cell::Cell::new(None);
        let stopped_chat = std::cell::Cell::new(None);
        let outcome = crate::write_scope::with_quiet_build(|| {
            let mut g = lock(&self.inner);
            if (auto.is_none() && (g.shown != chat || g.transcript_chat != Some(chat))) || !g.enter(Some(chat)) {
                return Err("The chat changed before the build review.".into());
            }
            let result: Result<(), String> = if g.transcript != transcript || crate::widget_workspace::restricted_path(&g.sel.worktree)
                || !crate::luna_build::offer_scope(&root, &g.sel.worktree) {
                Err("The conversation changed before the build review.".into())
            } else if auto.as_ref().is_some_and(|offer| {
                g.any_working() || (!g.listed && g.shown != chat) || !offer.matches(&g)
            }) {
                Err("The chat changed before the automatic build review. No build started.".into())
            } else if g.busy || g.compacting || g.waiting_for_you() || !g.waiting.is_empty() {
                Err("This chat is still working or waiting for you. No build started.".into())
            } else {
                if let Some((request, _)) = request { self.push(&mut g, "user", request.trim().into(), Value::Null); }
                if auto.is_none() {
                    g.listed = true;
                    let step = BuildStep::before("Preparing your build review", "Luna checks your saved project approval before running.");
                    progress_row.set(Some(self.push(&mut g, "info", step.text(), step.meta())));
                }
                if g.proc.is_some() { note_own_write(&mut g); }
                self.stop_proc(&mut g);
                stopped_chat.set(Some((g.rev, g.generation)));
                if auto.is_some() {
                    // No UI visit is needed to release an idle, resumable agent's slot.
                    // The gate is sealed; active turns, requests and ACP sessions stay intact.
                    let parked: Vec<_> = g.chats.iter().filter_map(|(&id, c)| {
                        (id != chat && c.proc.is_some() && c.can_park_for_build(&g.cfg)).then_some(id)
                    }).collect();
                    for id in parked {
                        if g.enter(Some(id)) {
                            note_own_write(&mut g);
                            self.stop_proc(&mut g);
                        }
                    }
                    g.enter(Some(chat));
                }
                self.emit_status(&g);
                Ok(())
            };
            g.leave();
            result
        }, || {
            if auto.is_some() {
                let mut g = lock(&self.inner);
                if !g.enter(Some(chat)) { return Err(CLOSED.into()); }
                // A busy gate is a deferral, not a failed build. Don't post a card or
                // consume the pending edit until the tracked agents have actually stopped.
                let ready = g.transcript == transcript && stopped_chat.get() == Some((g.rev, g.generation))
                    && g.build_chat(&root) == Ok(chat)
                    && crate::luna_build::offer_scope(&root, &g.sel.worktree);
                if ready {
                    g.listed = true;
                    let step = BuildStep::before("Copying the new code", "Chat replies resume when it finishes.");
                    progress_row.set(Some(self.push(&mut g, "info", step.text(), step.meta())));
                }
                g.leave();
                if !ready { return Err("The chat changed before the automatic build. No build started.".into()); }
            }
            crate::luna_build::run(&root, auto.as_ref().map(|offer| offer.code), |step| {
                let mut g = lock(&self.inner);
                let same = g.enter(Some(chat)) && g.transcript == transcript;
                if step.started.is_some() && g.build_running.is_none() {
                    if same { g.remember_build_chat(&root); }
                    if auto.is_some() {
                        let visible = g.transcript_chat.is_some();
                        crate::util::log(&format!("automatic build started; transcript visible: {visible}"));
                    }
                }
                self.build_status(&mut g, &step, (chat, transcript), progress_row.get());
                g.leave();
            })
        });
        if auto.is_some() && progress_row.get().is_none() {
            return outcome.map(|_| false);
        }
        let mut g = lock(&self.inner);
        self.finish_build_status(&mut g, chat, transcript, progress_row.get(), outcome);
        Ok(true)
    }

    /// Reserve the exact Main Chat build request without treating it as an agent instruction.
    /// With no configured runner, this path performs no build or approval.
    #[cfg(all(windows, feature = "local-build"))]
    pub(crate) fn report_luna_build_unavailable(&self, chat: Option<u64>, request: &str) -> Result<bool, String> {
        let mut g = lock(&self.inner);
        let id = chat.unwrap_or(g.shown);
        let c = g.chats.get(&id).ok_or(CLOSED)?;
        if crate::widget_workspace::restricted_path(&c.sel.worktree) { return Ok(false); }
        if g.shown != id || g.transcript_chat != Some(id) || !g.enter(Some(id)) {
            return Err("Open Main Chat before requesting a Luna build.".into());
        }
        self.push(&mut g, "user", request.trim().into(), Value::Null);
        self.push(&mut g, "info", "This Luna doesn't have a trusted build runner yet. No build or tests started.".into(), json!({ "warn": true }));
        self.emit_status(&g);
        g.leave();
        Ok(true)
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
        if crate::widget_workspace::restricted_path(&g.sel.worktree) {
            let id = crate::widget_workspace::workspace_of(&g.sel.worktree);
            let Some(id) = id else { g.leave(); return Err("Open the widget in Customize before editing.".into()) };
            if g.cur != g.shown || !files.is_empty() || text.is_empty() || text.starts_with('/') {
                g.leave();
                return Err("In Customize, send plain text from the open chat, with no attachments or commands.".into());
            }
            if g.busy {
                g.leave();
                return Err("This widget is already drafting an edit. Wait or press Stop.".into());
            }
            let connection = match crate::widget_edit::Connection::configured(&g.cfg, &g.sel.agent) {
                Ok(connection) => connection,
                Err(e) => { g.leave(); return Err(e) }
            };
            let cfg = g.cfg.clone();
            let generation = fresh_generation();
            g.generation = generation;
            g.sent = true;
            g.listed = true;
            g.busy = true;
            let talk = authoring_talk(&g.items);
            self.push(&mut g, "user", text.clone(), Value::Null);
            // kept from the first message on, so the chat is under this widget's Chats, and
            // still there after Luna restarts
            let sel = g.sel.clone();
            if let Some(kept) = sessions::keep_authored(&sel.agent, &sel.worktree, &sel.conversation, &talk, true, &text) {
                self.remember_conversation(&mut g, kept);
            }
            let place = (id, g.sel.conversation.clone());
            self.emit_status(&g);
            g.leave();
            drop(g);
            let me = self.clone();
            std::thread::spawn(move || me.author_widget(cfg, place, generation, connection, &text, talk));
            return Ok(());
        }
        #[cfg(all(windows, feature = "local-build"))]
        if crate::luna_build::active() {
            g.leave();
            return Err(crate::luna_build::CHAT_PAUSED.into());
        }
        #[cfg(all(windows, feature = "local-build"))]
        if let Err(e) = crate::write_scope::check_private_view() {
            g.leave();
            return Err(e);
        }
        let result = self.send_here(&mut g, text, files);
        g.leave();
        result
    }

    /// One Customize turn: the agent writes text (it has no tools), and Luna puts what it wrote
    /// into the draft. If Luna can't use the result, the agent gets one more look at why.
    fn author_widget(&self, cfg: Config, place: (String, String), generation: u64, connection: crate::widget_edit::Connection, brief: &str, mut talk: Vec<(bool, String)>) {
        const KIT: &str = include_str!("../../ui/kinds/README.md");
        let mut asked = brief.to_string();
        let mut changed = false;
        let mut result = Err("The agent's changes couldn't be used.".to_string());
        for last in [false, true] {
            let (say, wrong) = match self.author_once(&cfg, &place, generation, &connection, KIT, &talk, &asked, &mut changed) {
                Ok((say, wrong)) if wrong.is_empty() || last => { result = Ok(say); break; }
                Ok((say, wrong)) => (say, wrong.join("\n- ")),
                Err((Some(say), e)) if !last => (say, e),
                Err((_, e)) => { result = Err(e); break; }
            };
            talk.push((true, std::mem::take(&mut asked)));
            talk.push((false, say));
            asked = format!("(From Luna, not the person.) Your last reply couldn't be used as it is:\n- {wrong}\nFix exactly that. Then tell the person what you changed for their request, without mentioning this.");
        }
        let mut g = lock(&self.inner);
        if !g.enter_run(generation) { return; } // stopped or closed
        match result {
            Ok(say) => {
                let say = if say.is_empty() { "Done.".to_string() } else { say };
                let sel = g.sel.clone();
                if sessions::is_authored(&sel.conversation) {
                    sessions::keep_authored(&sel.agent, &sel.worktree, &sel.conversation, &[], false, &say);
                }
                self.push(&mut g, "assistant", say, Value::Null);
                if changed { self.push(&mut g, "info", "Draft updated. Preview it, then choose whether to keep it.".into(), Value::Null); }
            }
            Err(e) => { self.push(&mut g, "error", e, Value::Null); }
        }
        self.finish_turn(&mut g);
        g.leave();
    }

    /// One request and reply in a widget's chat (workspace ID, conversation): its words, and what Luna can't use in the draft now. An error
    /// with the reply's words is one the agent may fix.
    #[allow(clippy::too_many_arguments)]
    fn author_once(&self, cfg: &Config, (id, chat): &(String, String), generation: u64, connection: &crate::widget_edit::Connection, kit: &str,
        talk: &[(bool, String)], asked: &str, changed: &mut bool) -> Result<(String, Vec<String>), (Option<String>, String)> {
        use crate::widget_workspace::{begin, capture_edit, draft_problems, lock_drafts, stage_edit};
        let fatal = |e: String| (None, e);
        let draft = {
            let _guard = lock_drafts().map_err(fatal)?;
            begin(cfg, id, chat).map_err(fatal)?;
            capture_edit(cfg, id, chat).map_err(fatal)?
        };
        let request = crate::widget_edit::request(&draft.guide, kit, &draft.files, &draft.problems, talk, asked).map_err(fatal)?;
        let said = connection.write(&request, || {
            let mut g = lock(&self.inner);
            let on = g.enter_run(generation);
            g.leave();
            !on
        }).map_err(fatal)?;
        {
            let mut g = lock(&self.inner);
            if g.enter_run(generation) {
                if let Some(model) = said.model { g.reported_model = model; }
                g.context_usage = said.context;
            }
            g.leave();
        }
        let reply = crate::widget_edit::Reply::parse(&said.text).map_err(|e| (Some("(a reply that couldn't be read)".into()), e))?;
        if !reply.changes_anything() { return Ok((reply.say, vec![])); }
        let _guard = lock_drafts().map_err(fatal)?;
        let now = {
            let mut g = lock(&self.inner);
            // stopped or closed meanwhile: its reply changes nothing
            if !g.enter_run(generation) { return Err(fatal("Stopped.".into())); }
            // (staged under the lock, so Stop can't fall between the check and the change)
            let staged = stage_edit(&g.cfg, &draft, &reply);
            let now = g.cfg.clone();
            g.leave();
            staged.map_err(|e| (Some(reply.say.clone()), e))?;
            now
        };
        *changed = true;
        Ok((reply.say, draft_problems(&now, id, chat)))
    }

    fn send_here(self: &Arc<Self>, g: &mut Inner, text: String, files: Vec<Attachment>) -> Result<(), String> {
        g.cfg.ensure_agent_connected(&g.sel.agent)?;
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
        let native = g.busy && g.proc.is_some() && command_in(&text).is_none()
            && matches!(proto, Proto::Pi | Proto::Claude) && !pi_compact_pending(g);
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
        let result = if crate::widget_workspace::restricted_path(&g.sel.worktree) {
            Err("The ordinary runner is unavailable in Widget Customize.".into())
        } else if proto == Proto::OneShot {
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
        let proto = {
            let g = lock(&self.inner);
            if crate::widget_workspace::restricted_path(&g.sel.worktree) { return Ok(vec![]); }
            proto_of(&g.cfg, &g.sel.agent)
        };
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
        if name == "compact" {
            g.busy = true;
            g.compacting = true;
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
                g.reported_model = d["name"].as_str().unwrap_or(arg).to_string();
                g.context_usage = None;
                let _ = write_line(g, &json!({ "id": "luna-context", "type": "get_session_stats" }));
                self.emit_status(g);
                format!("Pi uses {} from now on.", d["name"].as_str().unwrap_or(arg))
            }
            "thinking" => {
                remember_choice(g, "thinking", arg);
                format!("Pi thinks at {arg} from now on.")
            }
            "compact" => {
                // The pre-compaction reading is now wrong. Show no number for the brief
                // gap before Pi returns its fresh session stats rather than displaying it
                // as though compaction did nothing.
                g.context_usage = None;
                self.finish_turn(g);
                let _ = write_line(g, &json!({ "id": "luna-context", "type": "get_session_stats" }));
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
        if g.busy && g.proc.is_none() && crate::widget_workspace::owns(&g.sel.worktree) {
            self.stop_proc(g);
            self.push(g, "info", "Stopped. The result won't change the draft.".into(), Value::Null);
            self.emit_status(g);
            return;
        }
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
        let mut cmd = limited(&g.cfg, &sel, &exe);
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
        g.compacting = false;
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
        }
        // Only a stop you were waiting on is news. One that ends while quiet isn't a reply:
        // its reason is in the chat for when you open it.
        let news = was_busy && !g.seen();
        if news {
            g.unread = true;
            g.save_chats();
        }
        self.emit_status(g);
        if news {
            let speaker = g.cfg.spoken_name(&g.sel.agent);
            self.tell_chat(json!({ "kind": "finished", "chat": g.cur, "replyAgent": speaker, "preview": "Stopped before finishing." }));
        }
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
                if !from_subagent {
                    match v["subtype"].as_str() {
                        Some("status") if v["status"] == "compacting" => self.set_compacting(g, true),
                        Some("status") if v.get("status").is_some_and(Value::is_null) => self.set_compacting(g, false),
                        Some("compact_boundary") => self.set_compacting(g, false),
                        _ => {}
                    }
                }
                if v.get("subtype").and_then(|s| s.as_str()) == Some("init") {
                    if let Some(id) = v.get("session_id").and_then(|s| s.as_str()) {
                        self.remember_conversation(g, id.to_string());
                    }
                    if let Some(model) = v["model"].as_str() {
                        g.reported_model = model.to_string();
                        self.emit_status(g);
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
                if let Some(model) = v["message"]["model"].as_str().filter(|_| !whole) {
                    let used = claude_message_tokens(&v["message"]["usage"]);
                    g.claude_last_usage = used;
                    if model != g.reported_model {
                        g.reported_model = model.to_string();
                        g.context_usage = None;
                        self.emit_status(g);
                    } else if let Some(usage) = &mut g.context_usage {
                        if let Some(used) = used { usage.used = used; }
                    }
                }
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
                // The final SDK report contains per-model capacity, not current usage.
                // Combine it only with the latest real message of that model.
                if let (Some(used), Some(limit)) = (g.claude_last_usage.take(),
                    v["modelUsage"][&g.reported_model]["contextWindow"].as_u64().filter(|n| *n > 0)) {
                    g.context_usage = Some(ContextUsage { used, limit });
                }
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

    fn set_compacting(&self, g: &mut Inner, active: bool) {
        let active = active && g.busy;
        if g.compacting != active {
            g.compacting = active;
            self.emit_status(g);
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
                    let model = &v["data"]["model"];
                    let display = model["name"].as_str().map(str::to_owned).unwrap_or_else(|| pi_model_id(model));
                    if display != g.reported_model {
                        g.reported_model = display;
                        self.emit_status(g);
                    }
                    if id == "luna-state" {
                        let _ = write_line(g, &json!({ "id": "luna-context", "type": "get_session_stats" }));
                    }
                }
                if id == "luna-context" {
                    g.context_usage = ok.then(|| pi_context(&v["data"])).flatten();
                    self.emit_status(g);
                } else if id.starts_with("luna-q-") {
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
            "compaction_start" | "auto_compaction_start" => self.set_compacting(g, true),
            "compaction_end" | "auto_compaction_end" => {
                // /compact stays active until the response to that command, even on failure.
                if !pi_compact_pending(g) {
                    g.context_usage = None;
                    self.set_compacting(g, false);
                }
            }
            "auto_retry_end" => {
                if v["success"].as_bool() == Some(false) {
                    let msg = v["finalError"].as_str().unwrap_or("Pi gave up retrying.").to_string();
                    self.push(g, "error", msg, Value::Null);
                }
            }
            "agent_settled" if !pi_compact_pending(g) => {
                self.expire_questions(g);
                self.finish_turn(g);
                let _ = write_line(g, &json!({ "id": "luna-context", "type": "get_session_stats" }));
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
    ("compact", "[what to preserve — optional]", "Summarize earlier messages to make room; optionally say what the summary must preserve"),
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
        (_, Some(id)) => id.to_string(),
        _ => String::new(),
    }
}

/// 150000 -> "150k".
fn tokens(n: u64) -> String {
    if n >= 1000 { format!("{}k", (n + 500) / 1000) } else { n.to_string() }
}

#[test]
fn context_usage_requires_agent_reported_used_and_limit() {
    assert_eq!(pi_context(&json!({"tokens": {"total": 4000}})), None);
    assert_eq!(pi_context(&json!({"contextUsage": {"tokens": 12, "contextWindow": 0}})), None);
    assert_eq!(pi_context(&json!({"contextUsage": {"tokens": 12000, "contextWindow": 200000}})),
        Some(ContextUsage { used: 12000, limit: 200000 }));
}

/// Pi's /session, in a few lines.
fn session_stats(d: &Value) -> String {
    let n = |k: &str| d[k].as_u64().unwrap_or(0);
    let mut lines = vec![format!("{} messages from you, {} replies, {} tool calls.", n("userMessages"), n("assistantMessages"), n("toolCalls"))];
    if let Some(t) = d["tokens"]["total"].as_u64() {
        let cost = d["cost"].as_f64().map(|c| format!(" · ${c:.2}")).unwrap_or_default();
        lines.push(format!("{} tokens{cost}.", tokens(t)));
    }
    if let Some(ContextUsage { used, limit }) = pi_context(d) {
        lines.push(format!("Context: {} of {} used.", tokens(used), tokens(limit)));
    }
    lines.join("\n")
}

/// The program of an agent you added (one installed since Luna started is found too).
fn find_program(def: &CustomAgent) -> Result<std::path::PathBuf, String> {
    crate::setup::refresh_path();
    crate::util::find_command(&def.command).ok_or_else(|| format!("{} isn't installed yet. Add or set it up under Chat with › Agent.", def.name))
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

/// The last of a Customize chat, for its next request: your messages and the replies.
fn authoring_talk(items: &[Item]) -> Vec<(bool, String)> {
    let said: Vec<_> = items.iter().filter(|i| matches!(i.role.as_str(), "user" | "assistant"))
        .map(|i| (i.role == "user", i.text.chars().take(4000).collect())).collect();
    said[said.len().saturating_sub(16)..].to_vec()
}

fn pi_compact_pending(g: &Inner) -> bool {
    g.compacting && g.pi_acts.values().any(|act| act.split_whitespace().next() == Some("compact"))
}

fn snapshot(g: &Inner) -> Snapshot {
    Snapshot { items: g.items.clone(), ..snapshot_without_items(g) }
}

/// Everything about the chat on screen except its transcript.
fn snapshot_without_items(g: &Inner) -> Snapshot {
    Snapshot {
        chat: g.cur,
        chats: g.chat_list(),
        selection: g.sel.clone(),
        items: Vec::new(),
        transcript: g.transcript,
        rev: g.rev,
        since: None,
        sent: None,
        busy: g.busy,
        compacting: g.busy && g.compacting,
        building: g.building(g.cur, g),
        build_wait: g.build_wait_here(g),
        any_working: g.any_working(),
        working_elsewhere: g.working_elsewhere(),
        waiting_elsewhere: g.approval_target().is_some(),
        transcript_chat: g.transcript_chat,
        running: g.proc.is_some(),
        unread: g.unread,
        agent_name: g.cfg.spoken_name(&g.sel.agent),
        model: g.reported_model.clone(),
        context: g.context_usage,
    }
}

/// An agent's program for a chat, unable to change widget code or Luna's settings: here, in
/// the project it's working in, or in any other you added.
fn limited(cfg: &Config, sel: &Selection, exe: &std::path::Path) -> Command {
    let mut projects = vec![sel.worktree.as_str(), sel.project.as_str()];
    projects.extend(cfg.extra_projects.iter().map(String::as_str));
    crate::write_scope::command(exe, &projects)
}

/// Start an agent's program in the project, talking over pipes, with no console window.
fn start_piped(mut cmd: Command, args: &[String], cwd: &str) -> std::io::Result<Child> {
    as_plain_process(&mut cmd);
    cmd.args(args).current_dir(cwd).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    crate::util::in_background(&mut cmd);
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
    fn private_things_never_interrupt_an_agent_at_work() {
        let _config = isolate_config();
        let a = Agent::new(Box::new(|_, _| {}), Config::default());
        let (generation, other) = {
            let mut g = lock(&a.inner);
            let other = g.next_chat;
            let mut background = Chat::new(g.sel.clone());
            background.busy = true;
            g.chats.insert(other, background);
            g.busy = true;
            (g.generation, other)
        };
        assert!(a.rest_for_private_view().unwrap_err().contains("still working"));
        lock(&a.inner).busy = false;
        assert!(a.rest_for_private_view().is_err(), "nor beside work in another chat");
        {
            let mut g = lock(&a.inner);
            assert!(g.chats[&other].busy);
            assert_eq!(g.generation, generation);
            g.chats.get_mut(&other).unwrap().busy = false;
        }
        assert!(a.rest_for_private_view().is_ok());
    }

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
    fn pi_compaction_is_a_phase_of_the_current_chat_not_a_finished_reply() {
        let _config = isolate_config();
        let a = Agent::new(Box::new(|_, _| {}), Config::default());
        let mut g = lock(&a.inner);
        g.listed = true;
        g.busy = true;
        a.on_pi(&mut g, json!({ "type": "compaction_start", "reason": "overflow" }));
        let s = snapshot(&g);
        assert!(s.busy && s.compacting && s.chats[0].compacting);
        a.on_pi(&mut g, json!({ "type": "compaction_end", "willRetry": true }));
        assert!(g.busy && !g.compacting && !g.unread);

        // Manual command pending: the preceding abort can settle, but the command hasn't.
        g.pi_acts.insert("manual".into(), "compact keep the plan".into());
        g.compacting = true;
        a.on_pi(&mut g, json!({ "type": "agent_settled", "aborted": true }));
        a.on_pi(&mut g, json!({ "type": "compaction_end", "reason": "manual", "aborted": true }));
        assert!(g.busy && g.compacting);
        a.on_pi(&mut g, json!({ "type": "response", "id": "manual", "command": "compact",
            "success": false, "error": "Compaction cancelled" }));
        assert!(!g.busy && !g.compacting && !g.unread);
        assert_eq!(g.items.last().unwrap().role, "error");

        g.busy = true;
        a.on_pi(&mut g, json!({ "type": "auto_compaction_start" }));
        assert!(g.compacting);
        a.stop_proc(&mut g);
        assert!(!g.busy && !g.compacting);
    }

    #[test]
    fn claude_only_reports_compaction_for_a_running_main_chat() {
        let _config = isolate_config();
        let a = Agent::new(Box::new(|_, _| {}), Config::default());
        let mut g = lock(&a.inner);
        let start = json!({ "type": "system", "subtype": "status", "status": "compacting" });
        a.on_claude(&mut g, start.clone());
        assert!(!g.compacting);
        g.busy = true;
        let mut child = start.clone();
        child["parent_tool_use_id"] = json!("child");
        a.on_claude(&mut g, child);
        assert!(!g.compacting);

        a.on_claude(&mut g, start.clone());
        assert!(g.compacting);
        a.on_claude(&mut g, json!({ "type": "system", "subtype": "compact_boundary" }));
        assert!(g.busy && !g.compacting);
        a.on_claude(&mut g, start.clone());
        a.on_claude(&mut g, json!({ "type": "system", "subtype": "status", "status": null }));
        assert!(g.busy && !g.compacting);
        a.on_claude(&mut g, start);
        a.finish_turn(&mut g);
        assert!(!g.busy && !g.compacting);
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
    fn widget_chat_cannot_use_the_ordinary_runner_or_an_unsupported_connection() {
        let _config = isolate_config();
        let id = "w-000000000000000000000024";
        let path = crate::widget_workspace::root().join(id).to_string_lossy().into_owned();
        let agent = Agent::new(Box::new(|_, _| {}), Config {
            custom_agents: vec![CustomAgent { id: "other".into(), name: "Other".into(), command: "other".into(), args: String::new() }],
            shortcuts: vec![crate::config::Shortcut { workspace: Some(id.into()), ..Default::default() }],
            ..Config::default()
        });
        let selected = agent.select(Selection { project: path.clone(), worktree: path, agent: "custom:other".into(), ..Default::default() });
        assert!(agent.commands().unwrap().is_empty());
        assert!(agent.send_in(Some(selected.chat), "Edit this label".into(), vec![]).unwrap_err().contains("Pi and Claude Code"));
        let mut g = lock(&agent.inner);
        assert!(agent.spawn(&mut g).unwrap_err().contains("ordinary runner is unavailable"));
        assert!(g.proc.is_none());
        assert!(!g.busy);
        assert!(g.items.is_empty());
    }

    #[test]
    fn chats_of_a_deleted_widget_or_draft_are_not_restored_and_close_when_it_goes() {
        let _config = isolate_config();
        let root = std::env::temp_dir().join(format!("luna-orphans-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::env::set_var("LUNA_WIDGET_WORKSPACES", &root);
        let (owned, gone) = ("w-000000000000000000000021", "w-000000000000000000000022");
        for id in [owned, gone] { std::fs::create_dir_all(root.join(id)).unwrap(); }
        let at = |id: &str, c: &str| Selection { project: root.join(id).to_string_lossy().into(), worktree: root.join(id).to_string_lossy().into(),
            agent: "pi".into(), conversation: c.into() };
        let home = Selection { project: "p".into(), worktree: "w".into(), agent: "pi".into(), conversation: "home".into() };
        let widget = crate::config::Shortcut { name: "To-do".into(), target: "To-do.md".into(), kind: "todo".into(), workspace: Some(owned.into()), ..Default::default() };
        let cfg = Config {
            last: home.clone(),
            shortcuts: vec![widget],
            open_chats: [(home.clone(), "home"), (at(owned, "c1"), "customize"), (at(gone, "c2"), "deleted draft")]
                .into_iter().map(|(selection, title)| SavedOpenChat { selection, title: title.into(), unread: true }).collect(),
            ..Config::default()
        };
        let a = Agent::new(Box::new(|_, _| {}), cfg);
        let titles = |a: &SharedAgent| {
            let mut t = lock(&a.inner).saved_open_chats().into_iter().map(|c| c.title).collect::<Vec<_>>();
            t.sort();
            t
        };
        assert_eq!(titles(&a), ["customize", "home"], "a deleted draft's chat isn't restored");
        // The widget is deleted: its chat closes too.
        lock(&a.inner).cfg.shortcuts.clear();
        a.close_orphaned_chats();
        assert_eq!(titles(&a), ["home"]);
        std::env::remove_var("LUNA_WIDGET_WORKSPACES");
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn desktop_reply_excludes_archives_but_keeps_unread_for_restore_without_badging_main_chat() {
        let _config = isolate_config();
        let id = "w-000000000000000000000023";
        let path = crate::widget_workspace::root().join(id).to_string_lossy().into_owned();
        let sel = Selection { project: path.clone(), worktree: path, agent: "pi".into(), conversation: "widget-reply".into() };
        let widget = crate::config::Shortcut { workspace: Some(id.into()), ..Default::default() };
        let agent = Agent::new(Box::new(|_, _| {}), Config {
            last: sel.clone(), // a stale startup selection must not send Main Chat into a widget
            archived_shortcuts: vec![widget.clone()],
            open_chats: vec![SavedOpenChat { selection: sel, title: "Widget reply".into(), unread: true }],
            ..Config::default()
        });
        let desktop = || {
            let snap = agent.snapshot();
            assert!(snap.chats[0].unread, "archiving isn't a read receipt");
            crate::luna_view(&json!({ "kind": "reset", "snapshot": snap }))["snapshot"].clone()
        };
        assert!(!crate::widget_workspace::owns(&agent.snapshot().selection.worktree));
        assert_eq!(desktop()["unread"], false, "no desktop pill for an unopenable reply");
        {
            let mut g = lock(&agent.inner);
            g.cfg.archived_shortcuts.clear();
            g.cfg.shortcuts.push(widget);
        }
        let shown = desktop();
        assert_eq!(shown["unread"], true, "restore brings the desktop reply back");
        assert_eq!(shown["mainAttention"], false, "a widget reply never badges Main Chat");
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
    fn a_waiting_build_says_why_in_the_chats_that_could_take_it() {
        let _config = isolate_config();
        let heard: Arc<Mutex<Vec<Value>>> = Arc::default();
        let sink = heard.clone();
        let a = Agent::new(Box::new(move |_, v| if v["kind"] == "status" { sink.lock().unwrap().push(v["buildWait"].clone()) }), Config::default());
        let home = Selection { agent: "pi".into(), worktree: "F:/Luna".into(), ..Default::default() };
        let chat = a.select(Selection { conversation: "development".into(), ..home.clone() });
        let wait = |hold| Some(BuildWait { update: "Google Tasks".into(), places: vec![crate::util::path_key("F:/Luna")], hold });
        let last = || heard.lock().unwrap().last().unwrap().clone();

        a.say_build_waits(wait(BuildHold::NoChat));
        assert_eq!(last(), json!({ "text": "New code in Google Tasks is ready. Build it in this chat?", "build": "Google Tasks" }));
        let told = heard.lock().unwrap().len();
        a.say_build_waits(wait(BuildHold::NoChat));
        assert_eq!(heard.lock().unwrap().len(), told, "said once, not every few seconds");
        a.say_build_waits(wait(BuildHold::Closed));
        assert_eq!(last()["build"], "Google Tasks", "a closed chat can be replaced with one press");
        for hold in [BuildHold::Working, BuildHold::NeedsYou("Plan".into()), BuildHold::Asleep("Plan".into()), BuildHold::Refused("Busy.".into())] {
            a.say_build_waits(wait(hold));
            assert!(last()["text"].as_str().unwrap().contains("Google Tasks") && last()["build"].is_null(), "{}", last());
        }

        a.say_build_waits(wait(BuildHold::NoChat));
        lock(&a.inner).busy = true;
        assert!(a.snapshot().build_wait.is_null(), "nothing beside its own work");
        lock(&a.inner).busy = false;
        let blank = a.select(home.clone());
        assert!(blank.build_wait["text"].is_string() && blank.build_wait["build"].is_null(), "a blank chat can't be remembered");
        assert!(a.select(Selection { worktree: "F:/Other".into(), conversation: "other".into(), ..home }).build_wait.is_null(), "not in other projects");
        a.show_chat(chat.chat).unwrap();
        lock(&a.inner).build_running = Some((chat.chat, 0));
        assert!(a.snapshot().build_wait.is_null(), "its card says the rest");
        lock(&a.inner).build_running = None;
        a.say_build_waits(None);
        assert!(last().is_null());
    }

    #[test]
    fn automatic_builds_follow_the_update_conversation_not_the_selected_project_chat() {
        let _config = isolate_config();
        let a = Agent::new(Box::new(|_, _| {}), Config::default());
        let root = std::path::Path::new("F:/Luna/Development Files/Google Tasks/worktree");
        let home = Selection { agent: "pi".into(), worktree: "F:/Luna".into(), ..Default::default() };
        let development = a.select(Selection { conversation: "development".into(), ..home.clone() });
        let unrelated = a.select(Selection { conversation: "minecraft".into(), ..home.clone() });
        assert_eq!(lock(&a.inner).build_chat(root), Err(BuildHold::NoChat), "never guess from two chats in the workspace");
        let exact = Selection { worktree: root.to_string_lossy().into(), ..home.clone() };
        let one = a.select(Selection { conversation: "one".into(), ..exact.clone() });
        assert_eq!(lock(&a.inner).build_chat(root), Ok(one.chat), "a single exact match can start");
        let two = a.select(Selection { conversation: "two".into(), ..exact });
        assert_eq!(lock(&a.inner).build_chat(root), Err(BuildHold::NoChat), "two exact matches need a manual choice");

        a.show_chat(development.chat).unwrap();
        {
            let mut g = lock(&a.inner);
            g.remember_build_chat(root);
            assert_eq!(g.build_chat(root), Ok(development.chat));
        }
        a.show_chat(unrelated.chat).unwrap();
        {
            let mut g = lock(&a.inner);
            assert_eq!(g.build_chat(root), Ok(development.chat), "switching chats does not redirect an update");
            g.chats.get_mut(&unrelated.chat).unwrap().busy = true;
            assert_eq!(g.build_chat(root), Err(BuildHold::Working), "wait for active chats, as before");
            g.chats.get_mut(&unrelated.chat).unwrap().busy = false;
        }

        let restored = Agent::new(Box::new(|_, _| {}), config::load());
        let g = lock(&restored.inner);
        let target = g.build_chat(root).unwrap();
        assert_eq!(g.chats[&target].sel.conversation, "development", "storage recovery and restart use the saved conversation");
        drop(g);
        a.unlist_chat(development.chat);
        assert_eq!(lock(&a.inner).build_chat(root), Err(BuildHold::Closed), "a closed destination does not redirect even to an exact worktree");
        a.show_chat(two.chat).unwrap();
        let mut g = lock(&a.inner);
        g.remember_build_chat(root);
        assert_eq!(g.build_chat(root), Ok(two.chat), "another manual build can explicitly move the destination");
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
        assert!(a.show_chat_for(other, true, vec![], || true).is_err());
        assert!(a.show_chat_for(other + 1, true, vec![], || true).is_err());
        assert_eq!(a.snapshot().chat, shown);
    }

    #[test]
    fn a_superseded_showing_does_not_select_a_valid_chat() {
        let _config = isolate_config();
        let a = Agent::new(Box::new(|_, _| {}), Config::default());
        let sel = Selection { agent: "pi".into(), worktree: "w".into(), ..Default::default() };
        let target = a.select(Selection { conversation: "first".into(), ..sel.clone() });
        let current = a.select(Selection { conversation: "second".into(), ..sel });
        assert!(a.show_chat_for(target.chat, true, vec![], || false).is_err());
        assert_eq!(a.snapshot().chat, current.chat);
        assert_eq!(a.show_chat_for(target.chat, true, vec![], || true).unwrap().chat, target.chat);
    }

    #[test]
    fn a_notice_for_the_chat_on_screen_does_not_resend_its_transcript() {
        let _config = isolate_config();
        let got: Arc<Mutex<Vec<Value>>> = Arc::default();
        let sink = got.clone();
        let a = Agent::new(Box::new(move |_, v| sink.lock().unwrap().push(v)), Config::default());
        let sel = Selection { agent: "pi".into(), worktree: "w".into(), ..Default::default() };
        let other = a.select(Selection { conversation: "first".into(), ..sel.clone() });
        let here = a.select(Selection { conversation: "second".into(), ..sel });
        {
            let mut g = lock(&a.inner);
            a.append_assistant(&mut g, "Already on screen");
        }
        got.lock().unwrap().clear();
        let snap = a.show_chat_for(here.chat, true, vec![], || true).unwrap();
        assert_eq!(snap.chat, here.chat);
        assert!(snap.items.is_empty(), "the page already has this transcript");
        let resets = |got: &Arc<Mutex<Vec<Value>>>| got.lock().unwrap().iter().filter(|v| v["kind"] == "reset").count();
        assert_eq!(resets(&got), 0, "no reset re-renders the chat on screen");
        // Switching to a different chat still sends that chat whole.
        let switched = a.show_chat_for(other.chat, true, vec![], || true).unwrap();
        assert_eq!(switched.chat, other.chat);
        assert_eq!(resets(&got), 1);
    }

    #[test]
    fn switching_back_to_a_chat_sends_only_what_changed_in_it() {
        let _config = isolate_config();
        let got: Arc<Mutex<Vec<Value>>> = Arc::default();
        let sink = got.clone();
        let a = Agent::new(Box::new(move |_, v| if v["kind"] == "reset" { sink.lock().unwrap().push(v) }), Config::default());
        let sel = |c: &str| Selection { agent: "pi".into(), worktree: "w".into(), conversation: c.into(), ..Default::default() };
        let last = || got.lock().unwrap().last().unwrap()["snapshot"].clone();
        let texts = |s: &Value| s["items"].as_array().unwrap().iter().map(|i| i["text"].as_str().unwrap().to_string()).collect::<Vec<_>>();
        let first = a.select(sel("first"));
        let old = {
            let mut g = lock(&a.inner);
            a.push(&mut g, "user", "One".into(), Value::Null);
            a.push(&mut g, "tool", "Two".into(), Value::Null)
        };
        let seen = a.snapshot();
        assert_eq!((seen.items.len(), seen.sent, seen.since), (2, None, None));
        let have = Have { chat: first.chat, transcript: seen.transcript, rev: seen.rev };
        let away = a.select_for_page(sel("second"), false, vec![have]);
        assert!(away.items.is_empty() && away.sent == Some(true), "the transcript goes once, as the event");
        assert_eq!(last()["since"], Value::Null, "the page has nothing of this one");
        // it carries on meanwhile: a line changes, a reply begins
        {
            let mut g = lock(&a.inner);
            assert!(g.enter(Some(first.chat)));
            a.update(&mut g, old, |i| i.text = "Two, done".into());
            a.append_assistant(&mut g, "Hel");
            a.append_assistant(&mut g, "lo");
            g.leave();
        }
        a.show_chat_for(first.chat, false, vec![have], || true).unwrap();
        assert_eq!((texts(&last()), last()["since"].as_u64()), (vec!["Two, done".to_string(), "Hello".into()], Some(have.rev)));
        // nothing new: nothing sent
        let now = a.snapshot();
        a.select_for_page(sel("second"), false, vec![]);
        a.show_chat_for(first.chat, false, vec![Have { rev: now.rev, ..have }], || true).unwrap();
        assert!(texts(&last()).is_empty() && last()["since"].is_u64());
        // a page that never had it, or had it before it was loaded afresh, gets it all
        for have in [vec![], vec![Have { transcript: 0, ..have }], vec![Have { rev: now.rev + 50, ..have }]] {
            a.select_for_page(sel("second"), false, vec![]);
            a.show_chat_for(first.chat, false, have, || true).unwrap();
            assert_eq!((texts(&last()).len(), &last()["since"]), (3, &Value::Null));
        }
        // and what a chat no longer on screen says never goes with `have` from an old answer
        assert!(lock(&a.inner).have.is_empty());
    }

    #[test]
    fn a_replys_words_go_together_and_in_order() {
        let got: Arc<Mutex<Vec<Value>>> = Arc::default();
        let sink = got.clone();
        let a = Agent::new(Box::new(move |_, v| sink.lock().unwrap().push(v)), Config::default());
        {
            let mut g = lock(&a.inner);
            g.chat_open = true; // (in view: sent a frame later, not a quarter of a second)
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
