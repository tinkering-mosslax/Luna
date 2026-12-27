//! Agents you add that speak ACP, the Agent Client Protocol (Gemini CLI, OpenCode, Codex
//! through its adapter, and many more): JSON-RPC over the agent's stdin and stdout.
//!
//! Everything comes from the agent itself: the commands it advertises
//! (`available_commands_update`), its settings (`configOptions`: model, mode, thinking…, or
//! its `modes`), its conversations (`session/list`, `session/load` plays one back), and its
//! approvals (`session/request_permission`). Luna only adds what she needs to show them.

use super::*;

#[derive(Default)]
pub struct Acp {
    next_id: u64,
    calls: HashMap<u64, Call>,
    /// What the agent can do (from `initialize`), once it has said.
    caps: Option<Value>,
    session: String,
    /// The session is ready for messages.
    open: bool,
    /// Why no session could be opened.
    failed: Option<String>,
    commands: Vec<Value>,
    config: Vec<Value>,
    modes: Value,
    /// A message sent while the session was still opening.
    queued: Option<(String, Vec<Attachment>)>,
    /// A conversation is being played back (its history, not new replies).
    replaying: bool,
    /// "Opening this conversation…" while it's played back (its item).
    opening: Option<u64>,
    listed: Option<Vec<Value>>,
    deleted: Option<Result<(), String>>,
}

enum Call {
    Initialize,
    Open { loading: bool },
    Prompt,
    /// A setting changed (`quiet`: Luna putting back what you chose before).
    Set { key: String, value: String, quiet: bool },
    List,
    Delete,
}

/// One of the agent's settings, as a "/" command.
pub struct Setting {
    pub command: String,
    /// The config option's id, or "mode" for the agent's modes.
    key: String,
    name: String,
    description: String,
    /// (value, name, detail)
    choices: Vec<(String, String, String)>,
    current: String,
    is_mode: bool,
}

fn acp_model(acp: &Acp, models: &Value) -> Option<String> {
    if let Some(s) = settings(acp).into_iter().find(|s| s.command == "model" && !s.current.is_empty()) {
        return Some(s.choices.into_iter().find(|c| c.0 == s.current).map_or(s.current, |c| c.1));
    }
    let id = models["currentModelId"].as_str().filter(|id| !id.is_empty())?;
    Some(models["availableModels"].as_array().into_iter().flatten().find(|m| m["modelId"] == id)
        .and_then(|m| m["name"].as_str()).unwrap_or(id).to_owned())
}

/// The agent's settings, each named the way people say it (/model, /mode, /thinking).
fn settings(acp: &Acp) -> Vec<Setting> {
    let mut out: Vec<Setting> = vec![];
    for o in &acp.config {
        let id = o["id"].as_str().unwrap_or("").to_string();
        let command = match o["category"].as_str() {
            Some("model") => "model".to_string(),
            Some("mode") => "mode".to_string(),
            Some("thought_level") => "thinking".to_string(),
            _ => slug(&id),
        };
        let choices = if o["type"] == "boolean" {
            vec![("on".into(), "On".into(), String::new()), ("off".into(), "Off".into(), String::new())]
        } else {
            let mut c = vec![];
            for entry in o["options"].as_array().into_iter().flatten() {
                // options may come in groups (by provider, say)
                match entry["options"].as_array() {
                    Some(group) => c.extend(group.iter().map(|x| choice(x, entry["name"].as_str().unwrap_or("")))),
                    None => c.push(choice(entry, "")),
                }
            }
            c
        };
        let current = match &o["currentValue"] {
            Value::Bool(b) => if *b { "on" } else { "off" }.to_string(),
            v => v.as_str().unwrap_or("").to_string(),
        };
        if id.is_empty() || command.is_empty() || out.iter().any(|s| s.command == command) {
            continue;
        }
        let name = o["name"].as_str().unwrap_or(&id).to_string();
        let description = o["description"].as_str().map(String::from).unwrap_or_else(|| format!("Change the {}", name.to_lowercase()));
        out.push(Setting { command, key: id, name, description, choices, current, is_mode: false });
    }
    // an agent with modes but no "mode" setting: its modes are the setting
    if let Some(modes) = acp.modes["availableModes"].as_array().filter(|m| !m.is_empty()) {
        if !out.iter().any(|s| s.command == "mode") {
            out.push(Setting {
                command: "mode".into(),
                key: "mode".into(),
                name: "Mode".into(),
                description: "Change the mode".into(),
                choices: modes.iter().map(|m| choice(&json!({ "value": m["id"], "name": m["name"], "description": m["description"] }), "")).collect(),
                current: acp.modes["currentModeId"].as_str().unwrap_or("").to_string(),
                is_mode: true,
            });
        }
    }
    out
}

fn choice(o: &Value, group: &str) -> (String, String, String) {
    let value = o["value"].as_str().unwrap_or("").to_string();
    let name = o["name"].as_str().unwrap_or(&value).to_string();
    let detail = o["description"].as_str().unwrap_or(group).to_string();
    (value, name, detail)
}

fn slug(s: &str) -> String {
    s.to_lowercase().split(|c: char| !c.is_ascii_alphanumeric()).filter(|p| !p.is_empty()).collect::<Vec<_>>().join("-")
}

/// The setting a "/" command changes, if it is one.
pub fn setting(acp: &Acp, command: &str) -> Option<Setting> {
    settings(acp).into_iter().find(|s| s.command == command)
}

impl Agent {
    fn acp_call(&self, g: &mut Inner, method: &str, params: Value, call: Call) -> Result<(), String> {
        g.acp.next_id += 1;
        let id = g.acp.next_id;
        g.acp.calls.insert(id, call);
        write_line(g, &json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }))
    }

    fn acp_reply(&self, g: &mut Inner, id: &Value, result: Value) {
        let _ = write_line(g, &json!({ "jsonrpc": "2.0", "id": id, "result": result }));
    }

    /// Say hello: the agent answers with what it can do.
    pub(super) fn acp_start(&self, g: &mut Inner) -> Result<(), String> {
        let params = json!({
            "protocolVersion": 1,
            // the agent reads and writes files and runs commands itself
            "clientCapabilities": { "fs": { "readTextFile": false, "writeTextFile": false }, "terminal": false, "elicitation": { "form": {}, "url": {} } },
            "clientInfo": { "name": "luna", "version": env!("CARGO_PKG_VERSION") },
        });
        self.acp_call(g, "initialize", params, Call::Initialize)
    }

    /// Open the conversation you chose (played back), or a new one.
    fn acp_open(&self, g: &mut Inner) -> Result<(), String> {
        let caps = g.acp.caps.clone().unwrap_or_default();
        let (cwd, id) = (g.sel.worktree.clone(), g.sel.conversation.clone());
        let base = json!({ "cwd": cwd, "mcpServers": [] });
        if !id.is_empty() && caps["loadSession"] == true {
            g.acp.replaying = true;
            return self.acp_call(g, "session/load", json!({ "sessionId": id, "cwd": cwd, "mcpServers": [] }), Call::Open { loading: true });
        }
        if !id.is_empty() && !caps["sessionCapabilities"]["resume"].is_null() {
            return self.acp_call(g, "session/resume", json!({ "sessionId": id, "cwd": cwd, "mcpServers": [] }), Call::Open { loading: true });
        }
        self.acp_call(g, "session/new", base, Call::Open { loading: false })
    }

    /// Your message as the agent takes it: its words, pictures (if it takes them), and files
    /// as links to where they are.
    pub(super) fn acp_prompt(&self, g: &mut Inner, text: &str, files: &[Attachment]) -> Result<(), String> {
        if let Some(why) = g.acp.failed.clone() {
            return Err(why);
        }
        g.streaming = None;
        if !g.acp.open {
            g.acp.queued = Some((text.to_string(), files.to_vec()));
            return Ok(());
        }
        let pictures = g.acp.caps.as_ref().map(|c| c["promptCapabilities"]["image"] == true).unwrap_or(false);
        let mut prompt = vec![];
        if !text.is_empty() {
            prompt.push(json!({ "type": "text", "text": text }));
        }
        for f in files {
            match f.image().filter(|_| pictures) {
                Some(img) => {
                    let (mime, data) = img?;
                    prompt.push(json!({ "type": "image", "mimeType": mime, "data": data }));
                }
                None if !f.path.is_empty() => {
                    let uri = format!("file:///{}", f.path.trim_start_matches('/').replace('\\', "/"));
                    prompt.push(json!({ "type": "resource_link", "name": f.name, "uri": uri }));
                }
                None => return Err(format!("{} can't take pictures pasted in. Save it as a file and attach that.", g.cfg.spoken_name(&g.sel.agent))),
            }
        }
        let params = json!({ "sessionId": g.acp.session, "prompt": prompt });
        self.acp_call(g, "session/prompt", params, Call::Prompt)
    }

    /// Change one of the agent's settings with its "/" command.
    pub(super) fn acp_set(&self, g: &mut Inner, command: &str, arg: &str) -> Result<(), String> {
        let s = setting(&g.acp, command).ok_or("That isn't one of its settings.")?;
        if arg.is_empty() {
            let now = s.choices.iter().find(|c| c.0 == s.current).map(|c| c.1.clone()).unwrap_or_else(|| s.current.clone());
            self.push(g, "info", format!("{}: {now}. Type /{} and pick one to change it.", s.name, s.command), Value::Null);
            return Ok(());
        }
        let value = s.choices.iter().find(|c| c.0 == arg || c.1.eq_ignore_ascii_case(arg)).map(|c| c.0.clone()).ok_or_else(|| format!("{} has no {} called \u{201c}{arg}\u{201d}.", g.cfg.spoken_name(&g.sel.agent), s.name.to_lowercase()))?;
        if !g.acp.open {
            return Err("It's still starting up. Try again in a moment.".into());
        }
        self.acp_apply(g, &s, &value, false)
    }

    fn acp_apply(&self, g: &mut Inner, s: &Setting, value: &str, quiet: bool) -> Result<(), String> {
        let call = Call::Set { key: s.key.clone(), value: value.to_string(), quiet };
        let session = g.acp.session.clone();
        if s.is_mode {
            self.acp_call(g, "session/set_mode", json!({ "sessionId": session, "modeId": value }), call)
        } else if s.choices.first().map(|c| c.0 == "on").unwrap_or(false) && s.choices.len() == 2 {
            self.acp_call(g, "session/set_config_option", json!({ "sessionId": session, "configId": s.key, "type": "boolean", "value": value == "on" }), call)
        } else {
            self.acp_call(g, "session/set_config_option", json!({ "sessionId": session, "configId": s.key, "value": value }), call)
        }
    }

    /// The agent's commands and settings for the "/" list (it's started, if need be).
    pub(super) fn acp_commands(self: &Arc<Self>) -> Result<Vec<Value>, String> {
        self.acp_ready()?;
        // its commands come in a moment after the session opens
        self.wait_for(2, |g| (!g.acp.commands.is_empty()).then_some(()));
        let g = lock(&self.inner);
        let mut list: Vec<Value> = settings(&g.acp)
            .into_iter()
            .map(|s| {
                let choices: Vec<Value> = s.choices.iter().map(|(v, n, d)| json!({ "value": v, "name": n, "detail": d })).collect();
                json!({ "name": s.command, "description": s.description, "hint": "", "choices": choices, "current": s.current })
            })
            .collect();
        for c in &g.acp.commands {
            if list.iter().any(|l| l["name"] == c["name"]) {
                continue;
            }
            list.push(json!({ "name": c["name"], "description": c["description"].as_str().unwrap_or(""), "hint": c["input"]["hint"].as_str().unwrap_or("") }));
        }
        Ok(list)
    }

    /// Start the agent if it isn't running, and wait for its session.
    fn acp_ready(self: &Arc<Self>) -> Result<(), String> {
        {
            let mut g = lock(&self.inner);
            if g.proc.is_none() {
                self.spawn(&mut g)?;
            }
        }
        self.wait_for(30, |g| if g.acp.open { Some(Ok(())) } else { g.acp.failed.clone().map(Err) })
            .unwrap_or_else(|| Err("It didn't start in time.".into()))
    }

    /// The agent's own conversations in this folder, newest first (if it can list them).
    pub fn conversations(self: &Arc<Self>) -> Result<Vec<sessions::Conversation>, String> {
        self.acp_ready()?;
        {
            let mut g = lock(&self.inner);
            if g.acp.caps.as_ref().map(|c| c["sessionCapabilities"]["list"].is_null()).unwrap_or(true) {
                return Ok(vec![]);
            }
            let cwd = g.sel.worktree.clone();
            g.acp.listed = None;
            self.acp_call(&mut g, "session/list", json!({ "cwd": cwd }), Call::List)?;
        }
        let list = self.wait_for(20, |g| g.acp.listed.take()).ok_or("It didn't list its conversations in time.")?;
        let agent = lock(&self.inner).sel.agent.clone();
        let mut out: Vec<sessions::Conversation> = list
            .iter()
            .map(|s| sessions::Conversation {
                id: s["sessionId"].as_str().unwrap_or("").to_string(),
                title: sessions::acp_title(&agent, s["sessionId"].as_str().unwrap_or(""), s["title"].as_str()),
                updated_ms: s["updatedAt"].as_str().and_then(|t| chrono::DateTime::parse_from_rfc3339(t).ok()).map(|t| t.timestamp_millis().max(0) as u64).unwrap_or(0),
                recent: false,
            })
            .filter(|c| !c.id.is_empty())
            .collect();
        out.sort_by_key(|c| std::cmp::Reverse(c.updated_ms));
        Ok(out)
    }

    /// It can delete a conversation when asked (it says so when it starts).
    pub fn acp_can_delete(&self, agent: &str) -> bool {
        let g = lock(&self.inner);
        g.sel.agent == agent && g.acp.caps.as_ref().map(|c| !c["sessionCapabilities"]["delete"].is_null()).unwrap_or(false)
    }

    /// Delete one of its conversations: by asking it, if it can be asked; otherwise its own
    /// way (its own command, or its file), as Luna does for Pi's and Claude Code's.
    pub fn acp_delete(self: &Arc<Self>, id: &str) -> Result<(), String> {
        let (def, cwd, agent, can) = {
            let g = lock(&self.inner);
            let can = g.acp.caps.as_ref().map(|c| !c["sessionCapabilities"]["delete"].is_null());
            (self.custom_def(&g)?, g.sel.worktree.clone(), g.sel.agent.clone(), can)
        };
        let own_way = !crate::setup::steps_for(&def).delete.is_empty();
        // asking needs it running, so only when it can (or might) be asked
        if can == Some(true) || (can.is_none() && !own_way) {
            self.acp_ready()?;
            if self.acp_can_delete(&agent) {
                {
                    let mut g = lock(&self.inner);
                    g.acp.deleted = None;
                    self.acp_call(&mut g, "session/delete", json!({ "sessionId": id }), Call::Delete)?;
                }
                return self.wait_for(20, |g| g.acp.deleted.take()).unwrap_or_else(|| Err(format!("{} didn't answer.", def.name)));
            }
        }
        crate::setup::delete_conversation(&def, &cwd, id)
    }

    /// "Opening this conversation…", until it has been played back.
    pub(super) fn acp_opening(&self, g: &mut Inner) {
        let id = self.push(g, "info", "Opening this conversation…".into(), Value::Null);
        g.acp.opening = Some(id);
    }

    pub(super) fn acp_cancel(&self, g: &mut Inner) {
        let session = g.acp.session.clone();
        let _ = write_line(g, &json!({ "jsonrpc": "2.0", "method": "session/cancel", "params": { "sessionId": session } }));
        // approvals still waiting are answered "cancelled", as the protocol asks
        let waiting: Vec<Value> = g.pending_perms.drain().map(|(_, how)| how).filter(|h| h["acp"] == true).collect();
        for how in waiting {
            self.acp_reply(g, &how["id"], json!({ "outcome": { "outcome": "cancelled" } }));
        }
        self.expire_permissions(g);
    }

    /// Build the response before consuming the pending request. Some agents offer
    /// only a subset of the standard choices.
    pub(super) fn acp_permission_response(how: &Value, decision: &str) -> Result<Value, String> {
        let wanted: &[&str] = match decision {
            "deny" => &["reject_once", "reject_always"],
            "always" => &["allow_always", "allow_once"],
            _ => &["allow_once", "allow_always"],
        };
        let options = how["options"].as_array().map(Vec::as_slice).unwrap_or_default();
        let pick = wanted.iter().find_map(|k| options.iter().find(|o| {
            o["kind"] == *k && o["optionId"].as_str().is_some_and(|id| !id.is_empty())
        })).ok_or("It didn't offer that choice.")?;
        Ok(json!({ "jsonrpc": "2.0", "id": how["id"],
            "result": { "outcome": { "outcome": "selected", "optionId": pick["optionId"] } } }))
    }

    pub(super) fn on_acp(&self, g: &mut Inner, v: Value) {
        let method = v["method"].as_str().unwrap_or("").to_string();
        match (v.get("id"), method.as_str()) {
            (Some(id), "session/request_permission") => self.acp_permission(g, id.clone(), &v["params"]),
            (Some(id), "elicitation/create") => self.acp_question(g, id.clone(), &v["params"]),
            (Some(id), m) if !m.is_empty() => {
                // something Luna doesn't offer (files, terminals): say so, so it carries on
                let _ = write_line(g, &json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32601, "message": "Not available in Luna" } }));
            }
            (None, "session/update") => {
                let params = &v["params"];
                let update = &params["update"];
                let metric = matches!(update["sessionUpdate"].as_str(), Some("usage_update" | "config_option_update" | "current_model_update"));
                if !metric || params["sessionId"].as_str().is_some_and(|id| g.acp.session.is_empty() || g.acp.session == id) {
                    self.acp_update(g, update);
                }
            }
            (Some(id), _) => {
                if let Some(call) = id.as_u64().and_then(|n| g.acp.calls.remove(&n)) {
                    self.acp_done(g, call, &v);
                }
            }
            _ => {}
        }
    }

    /// How a request Luna made went.
    fn acp_done(&self, g: &mut Inner, call: Call, v: &Value) {
        let result = &v["result"];
        let error = v.get("error").map(|e| e["message"].as_str().unwrap_or("It said no.").to_string());
        let name = g.cfg.spoken_name(&g.sel.agent);
        match call {
            Call::Initialize => match error {
                Some(e) => self.acp_failed(g, e),
                None => {
                    g.acp.caps = Some(result["agentCapabilities"].clone());
                    if let Err(e) = self.acp_open(g) {
                        self.acp_failed(g, e);
                    }
                }
            },
            Call::Open { loading } => {
                g.acp.replaying = false;
                if let Some(note) = g.acp.opening.take() {
                    g.items.retain(|i| i.id != note);
                    g.transcript = fresh_generation(); // (the page can't be told of one line gone)
                }
                if let Some(e) = error {
                    if loading {
                        // that conversation is gone: start a new one
                        g.sel.conversation.clear();
                        self.push(g, "info", "That conversation couldn't be opened, so this is a new one.".into(), Value::Null);
                        if let Err(e) = self.acp_open(g) {
                            self.acp_failed(g, e);
                        }
                    } else {
                        let auth = v["error"]["code"] == -32000 || e.to_lowercase().contains("auth");
                        self.acp_failed(g, if auth { format!("Sign in to {name} once to use it.") } else { e });
                    }
                    return;
                }
                let id = result["sessionId"].as_str().map(String::from).unwrap_or_else(|| g.sel.conversation.clone());
                g.acp.session = id.clone();
                g.acp.config = result["configOptions"].as_array().cloned().unwrap_or_default();
                g.acp.modes = result["modes"].clone();
                g.acp.open = true;
                if let Some(model) = acp_model(&g.acp, &result["models"]) { g.reported_model = model; }
                self.emit_reset(g); // its history, played back
                self.remember_conversation(g, id);
                // what you chose before, put back
                let options = g.cfg.options(&g.sel.agent);
                for s in settings(&g.acp) {
                    if let Some(value) = options.get(&s.key).filter(|v| **v != s.current && s.choices.iter().any(|c| &c.0 == *v)) {
                        let _ = self.acp_apply(g, &s, &value.clone(), true);
                    }
                }
                if let Some((text, files)) = g.acp.queued.take() {
                    if let Err(e) = self.acp_prompt(g, &text, &files) {
                        self.push(g, "error", e, Value::Null);
                        self.finish_turn(g);
                    }
                }
            }
            Call::Prompt => {
                if let Some(e) = error {
                    self.push(g, "error", e, Value::Null);
                } else {
                    let said = match result["stopReason"].as_str() {
                        Some("cancelled") => Some("Stopped.".to_string()),
                        Some("refusal") => Some(format!("{name} declined to answer that.")),
                        Some("max_tokens") | Some("max_turn_requests") => Some(format!("{name} stopped: it reached its limit for one reply.")),
                        _ => None,
                    };
                    if let Some(s) = said {
                        self.push(g, "info", s, Value::Null);
                    }
                }
                self.expire_permissions(g);
                self.finish_turn(g);
            }
            Call::Set { key, value, quiet } => {
                if let Some(e) = error {
                    if !quiet {
                        self.push(g, "error", e, Value::Null);
                    }
                    return;
                }
                if let Some(c) = result["configOptions"].as_array() {
                    g.acp.config = c.clone();
                    self.acp_metrics_model(g, &Value::Null);
                }
                if key == "mode" && g.acp.modes.is_object() {
                    g.acp.modes["currentModeId"] = json!(value);
                }
                if !quiet {
                    remember_choice(g, &key, &value);
                    let s = settings(&g.acp).into_iter().find(|s| s.key == key);
                    let label = s.as_ref().and_then(|s| s.choices.iter().find(|c| c.0 == value).map(|c| c.1.clone())).unwrap_or(value);
                    let what = s.map(|s| s.name).unwrap_or(key);
                    self.push(g, "info", format!("{what}: {label}, from now on."), Value::Null);
                }
            }
            Call::List => g.acp.listed = Some(result["sessions"].as_array().cloned().unwrap_or_default()),
            Call::Delete => g.acp.deleted = Some(error.map_or(Ok(()), Err)),
        }
    }

    fn acp_failed(&self, g: &mut Inner, why: String) {
        g.acp.failed = Some(why.clone());
        if g.acp.queued.take().is_some() || g.busy {
            self.push(g, "error", why, Value::Null);
            self.finish_turn(g);
        }
    }

    fn acp_permission(&self, g: &mut Inner, id: Value, p: &Value) {
        let key = match &id {
            Value::String(s) => s.clone(),
            other => other.to_string(),
        };
        let title = p["toolCall"]["title"].as_str().unwrap_or("a tool").to_string();
        let options = p["options"].clone();
        let can_always = options.as_array().map(|o| o.iter().any(|x| x["kind"] == "allow_always")).unwrap_or(false);
        g.pending_perms.insert(key.clone(), json!({ "acp": true, "id": id, "options": options }));
        // its title says what it wants to do ("Edit main.rs"): that's the whole question
        self.push(g, "permission", title, json!({ "requestId": key, "status": "pending", "canAlways": can_always }));
        g.streaming = None;
        self.emit_status(g);
    }

    /// What the agent is doing: its words, its tools, and changes to what it offers.
    fn acp_metrics_model(&self, g: &mut Inner, models: &Value) {
        if let Some(model) = acp_model(&g.acp, models).filter(|m| *m != g.reported_model) {
            g.reported_model = model;
            g.context_usage = None;
            self.emit_status(g);
        }
    }

    fn acp_update(&self, g: &mut Inner, u: &Value) {
        let text = || u["content"]["text"].as_str().filter(|_| u["content"]["type"] == "text").unwrap_or("").to_string();
        match u["sessionUpdate"].as_str().unwrap_or("") {
            "agent_message_chunk" if g.acp.replaying => played_back(g, "assistant", &text()),
            "user_message_chunk" if g.acp.replaying => played_back(g, "user", &text()),
            "agent_message_chunk" => {
                let t = text();
                if !t.is_empty() {
                    self.append_assistant(g, &t);
                }
            }
            "tool_call" => {
                let title = u["title"].as_str().unwrap_or("tool").to_string();
                let failed = u["status"] == "failed";
                let meta = if failed { json!({ "failed": true }) } else { Value::Null };
                if g.acp.replaying {
                    played_back(g, "tool", &title);
                } else {
                    let item = self.push(g, "tool", one_line(&title, 200), meta);
                    if let Some(id) = u["toolCallId"].as_str() {
                        g.tool_items.insert(id.to_string(), item);
                    }
                }
                g.streaming = None;
            }
            "tool_call_update" => {
                let Some(item) = u["toolCallId"].as_str().and_then(|id| g.tool_items.get(id).copied()) else { return };
                let title = u["title"].as_str().map(|t| one_line(t, 200));
                let failed = u["status"] == "failed";
                if title.is_some() || failed {
                    self.update(g, item, |i| {
                        if let Some(t) = title {
                            i.text = t;
                        }
                        if failed {
                            i.meta = json!({ "failed": true });
                        }
                    });
                }
            }
            "available_commands_update" => g.acp.commands = u["availableCommands"].as_array().cloned().unwrap_or_default(),
            "current_mode_update" if g.acp.modes.is_object() => g.acp.modes["currentModeId"] = u["currentModeId"].clone(),
            "config_option_update" => {
                g.acp.config = u["configOptions"].as_array().cloned().unwrap_or_default();
                self.acp_metrics_model(g, &Value::Null);
            }
            "current_model_update" => {
                if let Some(model) = u["currentModelId"].as_str().filter(|m| !m.is_empty() && *m != g.reported_model) {
                    g.reported_model = model.to_owned();
                    g.context_usage = None;
                    self.emit_status(g);
                }
            }
            "usage_update" => {
                if let (Some(used), Some(limit)) = (u["used"].as_u64(), u["size"].as_u64().filter(|n| *n > 0)) {
                    g.context_usage = Some(ContextUsage { used, limit });
                    self.emit_status(g);
                }
            }
            _ => {}
        }
    }
}

/// A conversation being played back: its words go straight into the history (shown all at
/// once when it's done), each run of one speaker as one bubble.
fn played_back(g: &mut Inner, role: &str, text: &str) {
    if text.is_empty() {
        return;
    }
    let rev = g.changed();
    if role != "tool" {
        if let Some(last) = g.items.last_mut().filter(|i| i.role == role && i.meta["history"] == true) {
            last.text.push_str(text);
            last.rev = rev;
            return;
        }
    }
    let id = g.next_id;
    g.next_id += 1;
    let text = if role == "tool" { one_line(text, 200) } else { text.to_string() };
    g.items.push(Item { id, role: role.into(), text, meta: json!({ "history": true }), rev });
}

/// Ask an agent you added for all its conversations (in every folder), without disturbing a
/// chat with it: a short run of its own. As it lists them: id, folder, title, when.
pub fn list_everywhere(def: &CustomAgent) -> Result<Vec<Value>, String> {
    let exe = find_program(def)?;
    let mut cmd = crate::write_scope::command(&exe, &[]);
    cmd.env("NO_COLOR", "1");
    let home = crate::util::home_dir().to_string_lossy().to_string();
    let mut child = start_piped(cmd, &crate::util::split_args(&def.args), &home).map_err(|e| e.to_string())?;
    let mut stdin = child.stdin.take().ok_or("no stdin")?;
    let stdout = child.stdout.take().ok_or("no stdout")?;
    if let Some(e) = child.stderr.take() {
        keep_tail(e); // read, so it never fills up and stalls
    }
    let (tx, rx) = std::sync::mpsc::channel::<Value>();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            if let Ok(v) = serde_json::from_str::<Value>(&line) {
                if tx.send(v).is_err() {
                    break;
                }
            }
        }
    });
    let until = Instant::now() + Duration::from_secs(20);
    let mut ask = |id: u64, method: &str, params: Value| -> Option<Value> {
        let line = json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }).to_string() + "\n";
        stdin.write_all(line.as_bytes()).ok()?;
        loop {
            let v = rx.recv_timeout(until.saturating_duration_since(Instant::now())).ok()?;
            if v["id"] == id && v.get("method").is_none() {
                return Some(v["result"].clone());
            }
        }
    };
    let mut all = vec![];
    let init = ask(1, "initialize", json!({ "protocolVersion": 1, "clientCapabilities": {}, "clientInfo": { "name": "luna", "version": env!("CARGO_PKG_VERSION") } }));
    if init.as_ref().map(|i| !i["agentCapabilities"]["sessionCapabilities"]["list"].is_null()).unwrap_or(false) {
        let mut cursor = Value::Null;
        for page in 0..5u64 {
            let params = if cursor.is_null() { json!({}) } else { json!({ "cursor": cursor }) };
            let Some(r) = ask(2 + page, "session/list", params) else { break };
            all.extend(r["sessions"].as_array().cloned().unwrap_or_default());
            cursor = r["nextCursor"].clone();
            if cursor.is_null() {
                break;
            }
        }
    }
    kill_tree(&mut child);
    init.map(|_| all).ok_or_else(|| format!("{} didn't answer.", def.name))
}

/// Ask an agent you added one question in a throwaway conversation of its own, so a chat with
/// it is never disturbed, and give back what it answered. Afterwards that conversation is
/// deleted: by asking the agent, or the way Luna deletes that agent's conversations
/// (`setup::delete_conversation`, as for Codex). With neither, it is refused before anything is
/// created, because the conversation would stay in the agent's history. Whatever the agent's
/// current default model is answers.
pub fn side_session_text(def: &CustomAgent, question: &str, secs: u64) -> Result<String, String> {
    let exe = find_program(def)?;
    let mut cmd = crate::write_scope::command(&exe, &[]);
    cmd.env("NO_COLOR", "1");
    let temp = std::env::temp_dir().to_string_lossy().to_string();
    let own_way = !crate::setup::steps_for(def).delete.is_empty();
    let mut child = start_piped(cmd, &crate::util::split_args(&def.args), &temp).map_err(|e| e.to_string())?;
    let result = side_session(&mut child, question, Instant::now() + Duration::from_secs(secs), &temp, own_way);
    kill_tree(&mut child); // lets go of the conversation's file, if it keeps one
    let (said, leftover) = result.map_err(|e| format!("{}: {e}", def.name))?;
    if let Some(session) = leftover {
        // a file may take a moment to be free on Windows
        let mut gone = Err(String::new());
        for _ in 0..5 {
            gone = crate::setup::delete_conversation(def, &temp, &session);
            if gone.is_ok() {
                break;
            }
            std::thread::sleep(Duration::from_millis(300));
        }
        if let Err(e) = gone {
            crate::util::log(&format!("{}: the title conversation was left behind: {e}", def.name));
        }
    }
    Ok(said)
}

/// What the agent said, and the conversation still to delete Luna's own way (None: already deleted).
fn side_session(child: &mut Child, question: &str, until: Instant, cwd: &str, own_way: bool) -> Result<(String, Option<String>), String> {
    let mut stdin = child.stdin.take().ok_or("no stdin")?;
    let stdout = child.stdout.take().ok_or("no stdout")?;
    if let Some(e) = child.stderr.take() {
        keep_tail(e);
    }
    let (tx, rx) = std::sync::mpsc::channel::<Value>();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            if let Ok(v) = serde_json::from_str::<Value>(&line) {
                if tx.send(v).is_err() {
                    break;
                }
            }
        }
    });
    let mut send = |v: Value| stdin.write_all((v.to_string() + "\n").as_bytes()).map_err(|e| e.to_string());
    // one request and its answer; what the agent says meanwhile is handed to `on_say`
    let mut call = |id: u64, method: &str, params: Value, on_say: &mut dyn FnMut(&Value)| -> Result<Value, String> {
        send(json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }))?;
        loop {
            let v = rx.recv_timeout(until.saturating_duration_since(Instant::now())).map_err(|_| "it didn't answer in time".to_string())?;
            let is_request = v.get("method").is_some();
            match (is_request, v["id"].is_null()) {
                (false, false) if v["id"] == id => {
                    return match v.get("error") {
                        Some(e) => Err(e["message"].as_str().unwrap_or("it refused").to_string()),
                        None => Ok(v["result"].clone()),
                    };
                }
                (true, true) => on_say(&v["params"]["update"]),
                // it asks something of us (a permission, a file): the answer is no
                (true, false) => {
                    let reply = if v["method"] == "session/request_permission" {
                        json!({ "jsonrpc": "2.0", "id": v["id"], "result": { "outcome": { "outcome": "cancelled" } } })
                    } else {
                        json!({ "jsonrpc": "2.0", "id": v["id"], "error": { "code": -32601, "message": "not available" } })
                    };
                    send(reply)?;
                }
                _ => {}
            }
        }
    };
    let ignore = &mut |_: &Value| {};
    let init = call(1, "initialize", json!({ "protocolVersion": 1, "clientCapabilities": {}, "clientInfo": { "name": "luna", "version": env!("CARGO_PKG_VERSION") } }), ignore)?;
    let asks_to_delete = !init["agentCapabilities"]["sessionCapabilities"]["delete"].is_null();
    if !asks_to_delete && !own_way {
        return Err("it can't delete a conversation, so it would be left in its history".into());
    }
    let session = call(2, "session/new", json!({ "cwd": cwd, "mcpServers": [] }), ignore)?["sessionId"].as_str().unwrap_or("").to_string();
    if session.is_empty() {
        return Err("it didn't open a conversation".into());
    }
    let mut said = String::new();
    let asked = call(3, "session/prompt", json!({ "sessionId": session, "prompt": [{ "type": "text", "text": question }] }), &mut |u: &Value| {
        if u["sessionUpdate"] == "agent_message_chunk" && u["content"]["type"] == "text" {
            said.push_str(u["content"]["text"].as_str().unwrap_or(""));
        }
    });
    // leave nothing behind, even when the question failed
    let leftover = if asks_to_delete {
        let _ = call(4, "session/delete", json!({ "sessionId": session }), ignore);
        None
    } else {
        Some(session)
    };
    asked.map(|_| (said, leftover))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn its_settings_are_named_the_way_people_say_them() {
        let acp = Acp {
            config: vec![
                json!({ "id": "model", "name": "Model", "category": "model", "type": "select", "currentValue": "b",
                        "options": [{ "group": "x", "name": "Provider X", "options": [{ "value": "a", "name": "Alpha" }, { "value": "b", "name": "Beta" }] }] }),
                json!({ "id": "reasoning_effort", "name": "Reasoning", "category": "thought_level", "type": "select", "currentValue": "low", "options": [{ "value": "low", "name": "Low" }, { "value": "high", "name": "High" }] }),
                json!({ "id": "web_search", "name": "Web search", "type": "boolean", "currentValue": true }),
            ],
            modes: json!({ "currentModeId": "ask", "availableModes": [{ "id": "ask", "name": "Ask" }, { "id": "code", "name": "Code" }] }),
            ..Default::default()
        };
        let s = settings(&acp);
        let names: Vec<&str> = s.iter().map(|s| s.command.as_str()).collect();
        assert_eq!(names, ["model", "thinking", "web-search", "mode"]);
        assert_eq!(s[0].choices[1], ("b".to_string(), "Beta".to_string(), "Provider X".to_string()));
        assert_eq!(s[0].current, "b");
        assert_eq!(s[2].current, "on");
        assert!(s[3].is_mode);
        assert!(setting(&acp, "thinking").is_some() && setting(&acp, "compact").is_none());
    }

    #[test]
    fn session_metrics_follow_the_agent_and_ignore_other_session_updates() {
        let a = Agent::new(Box::new(|_, _| {}), Config::default());
        let mut g = lock(&a.inner);
        g.acp.session = "active".into();
        let update = |session: &str, update: Value| json!({
            "method": "session/update", "params": { "sessionId": session, "update": update }
        });
        let offer = json!({"sessionUpdate": "config_option_update", "configOptions": [
            {"id": "model", "category": "model", "currentValue": "b",
             "options": [{"value": "b", "name": "Beta"}]}
        ]});
        a.on_acp(&mut g, update("active", offer));
        assert_eq!(g.reported_model, "Beta");
        a.on_acp(&mut g, update("other", json!({"sessionUpdate": "usage_update", "used": 1, "size": 2})));
        assert_eq!(g.context_usage, None);
        a.on_acp(&mut g, update("active", json!({"sessionUpdate": "usage_update", "used": 7200, "size": 200000})));
        assert_eq!(g.context_usage, Some(ContextUsage { used: 7200, limit: 200000 }));
        a.on_acp(&mut g, update("active", json!({"sessionUpdate": "current_model_update", "currentModelId": "gamma"})));
        assert_eq!(g.reported_model, "gamma");
        assert_eq!(g.context_usage, None);
        assert_eq!(acp_model(&Acp::default(), &json!({"currentModelId": "gamma", "availableModels": [
            {"modelId": "gamma", "name": "Gamma"}
        ]})).as_deref(), Some("Gamma"));
    }

    /// A stand-in ACP agent (a Python script), to check the side conversation end to end.
    fn fake_agent(name: &str, can_delete: bool) -> Option<(CustomAgent, std::path::PathBuf)> {
        if Command::new("python3").arg("--version").output().is_err() {
            return None; // nothing to run the stand-in with here
        }
        let dir = std::env::temp_dir().join(format!("luna-fake-acp-{}-{name}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let log = dir.join("calls.log");
        let script = dir.join("agent.py");
        std::fs::write(&script, format!(r#"
import sys, json
log = open({log:?}, "a")
def send(o): sys.stdout.write(json.dumps(o) + chr(10)); sys.stdout.flush()
for line in sys.stdin:
    m = json.loads(line); method = m.get("method")
    if method is None: continue
    log.write(method + chr(10)); log.flush()
    if method == "initialize":
        caps = {{"sessionCapabilities": {{"delete": {{}}}}}} if {can_delete} else {{}}
        send({{"jsonrpc": "2.0", "id": m["id"], "result": {{"protocolVersion": 1, "agentCapabilities": caps}}}})
    elif method == "session/new":
        send({{"jsonrpc": "2.0", "id": m["id"], "result": {{"sessionId": "s1"}}}})
    elif method == "session/prompt":
        send({{"jsonrpc": "2.0", "id": 99, "method": "session/request_permission", "params": {{}}}})
        send({{"jsonrpc": "2.0", "method": "session/update", "params": {{"update": {{"sessionUpdate": "agent_message_chunk", "content": {{"type": "text", "text": "Fix the "}}}}}}}})
        send({{"jsonrpc": "2.0", "method": "session/update", "params": {{"update": {{"sessionUpdate": "agent_message_chunk", "content": {{"type": "text", "text": "login bug"}}}}}}}})
        send({{"jsonrpc": "2.0", "id": m["id"], "result": {{"stopReason": "end_turn"}}}})
    elif method == "session/delete":
        send({{"jsonrpc": "2.0", "id": m["id"], "result": {{}}}})
"#, log = log.to_string_lossy(), can_delete = if can_delete { "True" }  else { "False" })).ok()?;
        let def = CustomAgent { id: name.into(), name: name.into(), command: "python3".into(), args: script.to_string_lossy().to_string() };
        Some((def, log))
    }

    #[test]
    fn an_added_agent_answers_in_a_conversation_that_is_deleted_afterwards() {
        let Some((def, log)) = fake_agent("deletes", true) else { return };
        let said = side_session_text(&def, "Write a title", 20).unwrap();
        assert_eq!(said, "Fix the login bug");
        let calls = std::fs::read_to_string(log).unwrap();
        assert!(calls.contains("session/new") && calls.trim_end().ends_with("session/delete"), "{calls}");
    }

    #[test]
    fn an_added_agent_that_cannot_delete_is_not_asked() {
        let Some((def, log)) = fake_agent("keeps", false) else { return };
        let err = side_session_text(&def, "Write a title", 20).unwrap_err();
        assert!(err.contains("can't delete"), "{err}");
        assert!(!std::fs::read_to_string(log).unwrap().contains("session/new"), "no conversation may be left in its history");
    }

    #[test]
    fn an_added_agent_that_cannot_delete_is_cleaned_up_luna_s_own_way_when_that_exists() {
        let Some((def, log)) = fake_agent("own-way", false) else { return };
        let mut child = start_piped(Command::new("python3"), std::slice::from_ref(&def.args), &std::env::temp_dir().to_string_lossy()).unwrap();
        let temp = std::env::temp_dir().to_string_lossy().to_string();
        let (said, leftover) = side_session(&mut child, "Write a title", Instant::now() + Duration::from_secs(20), &temp, true).unwrap();
        kill_tree(&mut child);
        assert_eq!(said, "Fix the login bug");
        assert_eq!(leftover.as_deref(), Some("s1"), "Luna deletes it the way she deletes that agent's conversations");
        assert!(!std::fs::read_to_string(log).unwrap().contains("session/delete"));
    }
}
