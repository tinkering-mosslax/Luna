//! Customize's writer: your own agent, asked to write, with no tools at all.
//!
//! Pi and Claude Code each have a mode that runs one request with every tool turned off and
//! saves no conversation. Luna sends it the draft and your messages, and reads back text. The
//! agent can't open, change or run anything; Luna alone puts the files it wrote into this
//! widget's draft, after checking them (`widget_workspace::stage_edit`). An agent without such
//! a mode is refused: there is no fallback to an ordinary run.

use crate::{config::Config, R};
use std::collections::BTreeMap;
use crate::agent::ContextUsage;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// Draft text sent along with a request, at most.
const MAX_SENT: usize = 400 * 1024;
const MAX_REPLY: u64 = 4 * 1024 * 1024;
const TIMEOUT: Duration = Duration::from_secs(15 * 60);
pub(crate) const UNAVAILABLE: &str = "Customize works with Pi and Claude Code. Pick one of them for this chat. Your other agents still work in Main Chat.";
/// One line, no quotes: it goes on a command line, through a .cmd file.
const ROLE: &str = "You write Luna widgets. You have no tools: reply with text only, in the format the message describes.";

/// The draft as the writer sees and changes it: `bubble.json` and the page's files.
pub(crate) type Draft = BTreeMap<String, Vec<u8>>;

pub(crate) struct Connection { claude: bool, exe: PathBuf, model: String, effort: String }

impl Connection {
    pub(crate) fn configured(cfg: &Config, agent: &str) -> R<Self> {
        cfg.ensure_agent_connected(agent)?;
        let (claude, path) = match agent {
            "claude" => (true, &cfg.claude_path),
            "pi" => (false, &cfg.pi_path),
            _ => return Err(UNAVAILABLE.into()),
        };
        let exe = crate::util::find_executable(agent, path)
            .ok_or_else(|| format!("Couldn't find `{agent}`. Install it, or set its full path in Settings."))?;
        let options = cfg.options(agent);
        let option = |k: &str| options.get(k).cloned().unwrap_or_default();
        Ok(Self { claude, exe, model: option("model"), effort: option(if claude { "effort" } else { "thinking" }) })
    }

    fn args(&self) -> Vec<String> {
        let mut a: Vec<String> = if self.claude {
            ["-p", "--output-format", "stream-json", "--verbose", "--tools", "", "--strict-mcp-config", "--disable-slash-commands", "--setting-sources", "project",
                "--no-session-persistence", "--system-prompt", ROLE].map(String::from).into()
        } else {
            // extensions stay on (the model you chose can come from one); --no-tools covers theirs
            ["--mode", "rpc", "--no-tools", "--no-skills", "--no-prompt-templates", "--no-context-files",
                "--no-session", "--system-prompt", ROLE].map(String::from).into()
        };
        match self.model.split_once('/').filter(|_| !self.claude) {
            Some((provider, id)) => a.extend(["--provider", provider, "--model", id].map(String::from)),
            None if !self.model.is_empty() => a.extend(["--model".into(), self.model.clone()]),
            None => (),
        }
        if !self.effort.is_empty() {
            a.extend([if self.claude { "--effort" } else { "--thinking" }.into(), self.effort.clone()]);
        }
        a
    }

    /// Run one request; `stopped` is asked several times a second, and ends it.
    pub(crate) fn write(&self, request: &str, stopped: impl Fn() -> bool) -> R<Written> {
        let mut cmd = crate::write_scope::command(&self.exe, &[]);
        crate::sessions::apply_storage_env(&mut cmd, if self.claude { "claude" } else { "pi" });
        cmd.args(self.args()).env("NO_COLOR", "1");
        run(cmd, self.claude, request, stopped)
    }
}

/// What the agent said, and what it reported about itself.
#[derive(Default, Debug)]
pub(crate) struct Written { pub(crate) text: String, pub(crate) model: Option<String>, pub(crate) context: Option<ContextUsage> }

/// One request's progress, from what the agent prints: a JSON record per line.
#[derive(Default)]
struct Run { out: Written, used: Option<u64>, failed: Option<String>, done: bool }

impl Run {
    /// One record; what to answer, if anything (Pi only: Claude Code's input is closed).
    fn hear(&mut self, claude: bool, v: &Value) -> Vec<Value> {
        let words = |content: &Value| match content {
            Value::String(s) => s.clone(),
            c => c.as_array().into_iter().flatten().filter(|b| b["type"] == "text").filter_map(|b| b["text"].as_str()).collect::<Vec<_>>().join("\n"),
        };
        let kind = v["type"].as_str().unwrap_or("");
        if claude {
            match kind {
                "assistant" if v["parent_tool_use_id"].is_null() && v["message"]["model"] != "<synthetic>" => {
                    self.used = crate::agent::claude_message_tokens(&v["message"]["usage"]);
                    self.out.model = v["message"]["model"].as_str().map(String::from);
                }
                "result" => {
                    let said = v["result"].as_str().unwrap_or("").to_string();
                    if v["is_error"] == true {
                        self.failed = Some(if said.is_empty() { "Claude Code stopped with an error.".into() } else { said });
                    } else {
                        self.out.text = said;
                    }
                    let limit = self.out.model.as_ref().and_then(|m| v["modelUsage"][m]["contextWindow"].as_u64()).filter(|n| *n > 0);
                    self.out.context = self.used.zip(limit).map(|(used, limit)| ContextUsage { used, limit });
                    self.done = true;
                }
                _ => {}
            }
            return vec![];
        }
        match kind {
            "message_end" if v["message"]["role"] == "assistant" => {
                let m = &v["message"];
                // (it may try again by itself after an error: only the last one counts)
                self.failed = (m["stopReason"] == "error").then(|| m["errorMessage"].as_str().unwrap_or("Pi reported an error.").to_string());
                if self.failed.is_none() { self.out.text = words(&m["content"]); }
            }
            "agent_settled" => return vec![json!({ "id": "state", "type": "get_state" }), json!({ "id": "stats", "type": "get_session_stats" })],
            "response" => match v["command"].as_str().unwrap_or("") {
                "prompt" if v["success"] != true => {
                    self.failed = Some(v["error"].as_str().unwrap_or("Pi rejected the message.").into());
                    self.done = true;
                }
                "get_state" => self.out.model = v["data"]["model"]["name"].as_str().or(v["data"]["model"]["id"].as_str()).map(String::from),
                "get_session_stats" => {
                    self.out.context = crate::agent::pi_context(&v["data"]);
                    self.done = true;
                }
                _ => {}
            },
            // an extension asking something: nobody is there to answer
            "extension_ui_request" if matches!(v["method"].as_str(), Some("confirm" | "select" | "input" | "editor")) =>
                return vec![json!({ "type": "extension_ui_response", "id": v["id"], "cancelled": true })],
            _ => {}
        }
        vec![]
    }
}

fn run(mut cmd: Command, claude: bool, request: &str, stopped: impl Fn() -> bool) -> R<Written> {
    crate::agent::as_plain_process(&mut cmd);
    crate::util::in_background(&mut cmd);
    // somewhere neutral: no project's own instructions or settings are read
    cmd.current_dir(std::env::temp_dir()).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| format!("Couldn't start the agent: {e}"))?;
    let (Some(mut stdin), Some(stdout), Some(mut stderr)) = (child.stdin.take(), child.stdout.take(), child.stderr.take()) else {
        return Err("Couldn't talk to the agent.".into());
    };
    // its input, written apart so a long request can't block on a full pipe
    let (send, inputs) = std::sync::mpsc::channel::<String>();
    let _ = send.send(if claude { request.to_string() } else { json!({ "id": "write", "type": "prompt", "message": request }).to_string() + "\n" });
    let mut send = (!claude).then_some(send); // Claude Code answers once its input ends
    std::thread::spawn(move || for text in inputs {
        if stdin.write_all(text.as_bytes()).and_then(|_| stdin.flush()).is_err() { return; }
    });
    let (heard, records) = std::sync::mpsc::channel::<Result<Value, String>>();
    std::thread::spawn(move || {
        let mut lines = BufReader::new(stdout);
        let mut line = vec![];
        loop {
            line.clear();
            // (a record can't be larger than a reply may be; the rest of one that is, is noise)
            match lines.by_ref().take(MAX_REPLY).read_until(b'\n', &mut line) { Ok(0) | Err(_) => return, Ok(_) => () }
            let record = serde_json::from_slice(line.trim_ascii()).map_err(|_| String::from_utf8_lossy(&line).trim().to_string());
            if heard.send(record).is_err() { return; }
        }
    });
    let err = std::thread::spawn(move || { let mut b = vec![]; let _ = stderr.read_to_end(&mut b); b });
    let started = Instant::now();
    let mut looked = Instant::now();
    let mut run = Run::default();
    let mut noise = String::new();
    while !run.done {
        let record = records.recv_timeout(Duration::from_millis(150));
        if looked.elapsed() >= Duration::from_millis(150) {
            looked = Instant::now();
            if stopped() { crate::agent::kill_tree(&mut child); return Err("Stopped.".into()); }
            if started.elapsed() > TIMEOUT { crate::agent::kill_tree(&mut child); return Err("The agent took too long. The draft didn't change.".into()); }
        }
        match record {
            Ok(Ok(v)) => for answer in run.hear(claude, &v) {
                if let Some(send) = &send { let _ = send.send(answer.to_string() + "\n"); }
            },
            Ok(Err(words)) => if !words.is_empty() { noise = words },
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => (),
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
    drop(send.take()); // Pi leaves when its input ends
    let until = Instant::now() + Duration::from_secs(2);
    while !matches!(child.try_wait(), Ok(Some(_))) {
        if Instant::now() > until { crate::agent::kill_tree(&mut child); break; }
        std::thread::sleep(Duration::from_millis(30));
    }
    if let Some(why) = run.failed { return Err(format!("{} The draft didn't change.", why.trim())); }
    if run.out.text.trim().is_empty() {
        let err = if run.done { vec![] } else { err.join().unwrap_or_default() };
        let said = String::from_utf8_lossy(&err).trim().to_string();
        let last: Vec<char> = if said.is_empty() { noise } else { said }.chars().rev().take(400).collect();
        return Err(format!("The agent stopped without writing anything. {}", last.into_iter().rev().collect::<String>()).trim().into());
    }
    if run.out.text.len() as u64 > MAX_REPLY { return Err("The agent's reply was too long. The draft didn't change.".into()); }
    Ok(run.out)
}

// ---------- the request ----------

const FORMAT: &str = "\
You have no tools and can't open files: everything you may use is in this message. Where the \
guide says to read, edit or check something, do it by replying in this format instead.

Talk to the person in a few plain sentences (or ask your one question). To change the draft, \
add any of these blocks, each marker alone on its line:

<<<EDIT view.html>>>
<<<FIND>>>
text that occurs exactly once in the file
<<<WITH>>>
what replaces it
<<<END>>>

<<<FILE styles.css>>>
the whole new file
<<<END>>>

<<<DELETE old.js>>>

One EDIT can hold several FIND/WITH pairs. Prefer EDIT for a file that exists. File names are \
relative to `widget/`. Only the text files below can be changed. Luna applies the blocks to the \
draft and doesn't show them to the person, so don't mention the format.";

/// The whole request. `talk`: this chat so far, oldest first, as (person?, text).
pub(crate) fn request(guide: &str, reference: &str, draft: &Draft, problems: &[String], talk: &[(bool, String)], brief: &str) -> R<String> {
    let mut files = String::new();
    for (name, bytes) in draft {
        match std::str::from_utf8(bytes) {
            Ok(text) => files += &format!("<<<FILE {name}>>>\n{}\n<<<END>>>\n\n", text.trim_end_matches('\n')),
            Err(_) => files += &format!("({name}: {} bytes, not text. It stays as it is.)\n\n", bytes.len()),
        }
    }
    if files.len() > MAX_SENT { return Err("This widget's files are too large to customize here (400 KB of text at most).".into()); }
    let mut out = format!("# How to reply\n\n{FORMAT}\n\n# The guide\n\n{guide}\n\n# LUNA-WIDGETS.md\n\n{reference}\n\n# The draft now\n\n{files}");
    if !problems.is_empty() {
        out += &format!("# Luna can't use the draft yet\n\n- {}\n\n", problems.join("\n- "));
    }
    if !talk.is_empty() {
        out += "# This chat so far\n\n";
        for (person, text) in talk {
            out += &format!("{}: {text}\n\n", if *person { "Person" } else { "You" });
        }
    }
    Ok(out + "# The person's message now\n\n" + brief + "\n")
}

// ---------- the reply ----------

#[derive(Debug, PartialEq)]
enum Change { File(String), Edit(Vec<(String, String)>), Delete }

/// What the agent wrote: its words, and the changes it asks for, in order.
#[derive(Debug, PartialEq)]
pub(crate) struct Reply { pub(crate) say: String, changes: Vec<(String, Change)> }

impl Reply {
    pub(crate) fn parse(text: &str) -> R<Reply> {
        const CUT: &str = "a block has no <<<END>>>";
        let mut lines = text.lines();
        let (mut say, mut changes) = (vec![], vec![]);
        while let Some(line) = lines.next() {
            let named = |kind: &str| line.trim().strip_prefix("<<<").and_then(|l| l.strip_suffix(">>>"))
                .and_then(|l| l.strip_prefix(kind)).and_then(|l| l.strip_prefix(' ')).map(|n| {
                    let n = n.trim().replace('\\', "/");
                    n.strip_prefix("widget/").unwrap_or(&n).to_string()
                });
            // everything up to one of these markers
            let mut until = |ends: &[&str]| -> R<(String, String)> {
                let mut body = vec![];
                for l in lines.by_ref() {
                    if ends.contains(&l.trim()) { return Ok((body.join("\n"), l.trim().into())); }
                    body.push(l);
                }
                Err(CUT.into())
            };
            if let Some(name) = named("FILE") {
                changes.push((name, Change::File(until(&["<<<END>>>"])?.0 + "\n")));
            } else if let Some(name) = named("DELETE") {
                changes.push((name, Change::Delete));
            } else if let Some(name) = named("EDIT") {
                let mut pairs = vec![];
                let (_, mut at) = until(&["<<<FIND>>>", "<<<END>>>"])?;
                while at == "<<<FIND>>>" {
                    let find = until(&["<<<WITH>>>"])?.0;
                    let (with, next) = until(&["<<<FIND>>>", "<<<END>>>"])?;
                    pairs.push((find, with));
                    at = next;
                }
                if pairs.is_empty() { return Err(format!("the EDIT of {name} has no <<<FIND>>>")); }
                changes.push((name, Change::Edit(pairs)));
            } else {
                say.push(line);
            }
        }
        Ok(Reply { say: say.join("\n").trim().to_string(), changes })
    }

    pub(crate) fn changes_anything(&self) -> bool { !self.changes.is_empty() }

    /// The draft with these changes, all of them or none.
    pub(crate) fn apply(&self, draft: &Draft) -> R<Draft> {
        let mut next = draft.clone();
        for (name, change) in &self.changes {
            if !crate::kinds::safe_relative(name) { return Err(format!("{name} isn't a file name a widget can have")); }
            // names that differ only in case are one file on Windows
            if let Some(other) = next.keys().find(|k| *k != name && k.eq_ignore_ascii_case(name)) {
                return Err(format!("{name} is already there as {other}"));
            }
            let old = match next.get(name).map(|b| std::str::from_utf8(b)) {
                Some(Err(_)) => return Err(format!("{name} isn't text, so it can't be changed here")),
                Some(Ok(t)) => Some(t.to_string()),
                None => None,
            };
            match change {
                Change::File(text) => { next.insert(name.clone(), text.clone().into_bytes()); }
                Change::Delete if name == "bubble.json" => return Err("bubble.json can't be deleted".into()),
                Change::Delete => { if next.remove(name).is_none() { return Err(format!("there is no {name} to delete")); } }
                Change::Edit(pairs) => {
                    let mut text = old.ok_or_else(|| format!("there is no {name} to edit"))?;
                    let windows = text.contains("\r\n");
                    let same = |s: &str| if windows { s.replace("\r\n", "\n").replace('\n', "\r\n") } else { s.to_string() };
                    for (find, with) in pairs {
                        let (find, with) = (same(find), same(with));
                        let times = if find.trim().is_empty() { 0 } else { text.matches(&find).count() };
                        if times != 1 {
                            let start: String = find.chars().take(80).collect();
                            return Err(format!("a FIND for {name} occurs {times} times, not once: {start}"));
                        }
                        text = text.replacen(&find, &with, 1);
                    }
                    next.insert(name.clone(), text.into_bytes());
                }
            }
        }
        Ok(next)
    }
}

#[cfg(test)]
pub(crate) fn fixture_edit(find: &str, replace: &str) -> Reply {
    Reply::parse(&format!("Done.\n<<<EDIT view.html>>>\n<<<FIND>>>\n{find}\n<<<WITH>>>\n{replace}\n<<<END>>>\n")).unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draft() -> Draft {
        [("bubble.json", "{}"), ("view.html", "<p>One</p>\r\n<p>Two</p>\r\n")].into_iter().map(|(n, t)| (n.to_string(), t.as_bytes().to_vec()))
            .chain([("icon.png".to_string(), vec![0x89, 0xff])]).collect()
    }

    #[test]
    fn a_reply_changes_only_named_draft_files_and_its_words_stay_apart() {
        let r = Reply::parse("Made it blue.\n<<<EDIT widget/view.html>>>\n<<<FIND>>>\n<p>One</p>\n<p>Two</p>\n<<<WITH>>>\n<p>Both</p>\n<<<END>>>\n<<<FILE styles/a.css>>>\np { color: blue }\n<<<END>>>\nAnything else?").unwrap();
        assert_eq!(r.say, "Made it blue.\nAnything else?");
        let next = r.apply(&draft()).unwrap();
        assert_eq!(next["view.html"], b"<p>Both</p>\r\n");
        assert_eq!(next["styles/a.css"], b"p { color: blue }\n");
        assert_eq!(next["icon.png"], draft()["icon.png"]);
        let asks = Reply::parse("Which team?").unwrap();
        assert!(!asks.changes_anything());
    }

    #[test]
    fn a_reply_cannot_reach_outside_the_draft_or_apply_by_halves() {
        for name in ["../kinds/todo/view.html", "/etc/x", "C:/x", "C:\\x", ".luna/base.json", "a/../../x", ""] {
            let r = Reply::parse(&format!("<<<FILE {name} >>>\nx\n<<<END>>>"));
            assert!(r.map(|r| r.apply(&draft())).is_ok_and(|a| a.is_err()), "{name}");
        }
        for bad in ["<<<EDIT view.html>>>\n<<<FIND>>>\n<p>\n<<<WITH>>>\nx\n<<<END>>>", "<<<EDIT gone.js>>>\n<<<FIND>>>\na\n<<<WITH>>>\nb\n<<<END>>>",
            "<<<FILE icon.png>>>\nx\n<<<END>>>", "<<<DELETE bubble.json>>>", "<<<FILE View.html>>>\nx\n<<<END>>>"] {
            assert!(Reply::parse(bad).unwrap().apply(&draft()).is_err(), "{bad}");
        }
        assert!(Reply::parse("<<<FILE view.html>>>\nhalf a fi").is_err(), "a cut-off reply");
    }

    #[test]
    fn the_agent_is_always_started_without_tools_or_a_saved_conversation() {
        let made = |claude, model: &str| Connection { claude, exe: "x".into(), model: model.into(), effort: "high".into() }.args();
        let pi = made(false, "openai/gpt-fixture");
        for flag in ["--no-tools", "--no-session", "--no-context-files"] { assert!(pi.iter().any(|a| a == flag), "{flag}"); }
        assert!(pi.windows(4).any(|w| w == ["--provider", "openai", "--model", "gpt-fixture"]));
        assert!(pi.windows(2).any(|w| w == ["--thinking", "high"]));
        let claude = made(true, "opus");
        assert!(claude.windows(2).any(|w| w == ["--tools", ""]));
        for flag in ["--strict-mcp-config", "--no-session-persistence"] { assert!(claude.iter().any(|a| a == flag), "{flag}"); }
        assert!(!claude.iter().chain(&pi).any(|a| a.contains("skip-permissions")));
        assert!(!ROLE.contains(['"', '%', '\n', '&', '|', '<', '>', '^']), "safe through a .cmd file");
    }

    #[test]
    fn the_request_holds_the_draft_and_chat_and_refuses_too_much() {
        let sent = request("GUIDE", "KIT", &draft(), &["no manifest".into()], &[(true, "Hello".into()), (false, "Hi".into())], "Make it blue").unwrap();
        for part in ["GUIDE", "KIT", "<<<FILE view.html>>>", "icon.png: 2 bytes", "- no manifest", "Person: Hello", "You: Hi", "Make it blue"] { assert!(sent.contains(part), "{part}"); }
        assert!(request("", "", &[("a.js".to_string(), vec![b'a'; MAX_SENT + 1])].into(), &[], &[], "x").is_err());
    }

    #[cfg(unix)]
    #[test]
    fn stop_ends_the_agent_and_a_failure_says_why() {
        let sh = |s: &str| { let mut c = Command::new("/bin/sh"); c.args(["-c", s]); c };
        assert!(run(sh("echo limit reached >&2; exit 3"), false, "", || false).unwrap_err().contains("limit reached"));
        let refused = r#"read x; echo '{"type":"response","command":"prompt","success":false,"error":"No API key"}'; sleep 30"#;
        let t = Instant::now();
        assert!(run(sh(refused), false, "", || false).unwrap_err().contains("No API key"));
        assert_eq!(run(sh("exec sleep 30"), true, "", || true).unwrap_err(), "Stopped.");
        assert!(t.elapsed() < Duration::from_secs(8));
    }

    #[test]
    fn what_each_agent_reports_gives_its_words_model_and_context() {
        let mut pi = Run::default();
        pi.hear(false, &json!({ "type": "message_end", "message": { "role": "assistant", "stopReason": "error", "errorMessage": "busy" } }));
        assert!(pi.failed.is_some());
        pi.hear(false, &json!({ "type": "message_end", "message": { "role": "assistant", "content": [{ "type": "thinking", "thinking": "hm" }, { "type": "text", "text": "Done" }] } }));
        assert_eq!(pi.hear(false, &json!({ "type": "agent_settled" })).len(), 2);
        assert_eq!(pi.hear(false, &json!({ "type": "extension_ui_request", "id": "q", "method": "confirm" }))[0]["cancelled"], true);
        pi.hear(false, &json!({ "type": "response", "command": "get_state", "data": { "model": { "id": "m", "name": "Model M" } } }));
        pi.hear(false, &json!({ "type": "response", "command": "get_session_stats", "success": true, "data": { "contextUsage": { "tokens": 50, "contextWindow": 200 } } }));
        assert!(pi.done && pi.failed.is_none(), "it tried again and managed");
        assert_eq!((pi.out.text.as_str(), pi.out.model.as_deref(), pi.out.context), ("Done", Some("Model M"), Some(ContextUsage { used: 50, limit: 200 })));
        let mut claude = Run::default();
        claude.hear(true, &json!({ "type": "assistant", "message": { "model": "claude-x", "usage": { "input_tokens": 4, "cache_read_input_tokens": 6, "output_tokens": 2 } } }));
        claude.hear(true, &json!({ "type": "result", "is_error": false, "result": "Hi", "modelUsage": { "claude-x": { "contextWindow": 100 } } }));
        assert_eq!((claude.out.text.as_str(), claude.out.context), ("Hi", Some(ContextUsage { used: 12, limit: 100 })));
        let mut limit = Run::default();
        limit.hear(true, &json!({ "type": "result", "is_error": true, "result": "Usage limit reached" }));
        assert_eq!(limit.failed.as_deref(), Some("Usage limit reached"));
    }
}
