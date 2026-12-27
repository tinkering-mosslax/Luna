//! Tests against the real tools. Run with:
//!   cargo test                                (fast tests)
//!   cargo test -- --ignored --test-threads=1  (needs `claude` / `pi` installed and logged in)

use crate::agent::{lock, Agent, SharedAgent, Snapshot};
use crate::config::{Config, Selection};
use crate::{projects, sessions};
use std::path::PathBuf;
use std::process::Command;
use std::time::{Duration, Instant};

fn temp_dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("luna-test-{}-{}", name, std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// Write the script in a separate process. A sibling test can fork while the
/// harness has a file open for writing; even a close-on-exec descriptor can
/// keep the script busy until that child execs.
#[cfg(unix)]
pub(crate) fn write_executable_fixture(path: &std::path::Path, body: impl AsRef<[u8]>) {
    use std::io::Write;
    use std::os::unix::fs::PermissionsExt;
    use std::process::Stdio;

    let mut writer = Command::new("/bin/sh")
        .args(["-c", "umask 077; exec cat > \"$1\"", "fixture-writer"])
        .arg(path)
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    let written = writer.stdin.take().unwrap().write_all(body.as_ref());
    let status = writer.wait().unwrap();
    written.unwrap();
    assert!(status.success(), "could not write fixture at {}: {status}", path.display());
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

/// Tests that point environment variables somewhere take turns: the variables are shared by
/// the whole test run, so two at once would read each other's folders.
pub fn env_lock() -> std::sync::MutexGuard<'static, ()> {
    static L: std::sync::Mutex<()> = std::sync::Mutex::new(());
    L.lock().unwrap_or_else(|e| e.into_inner())
}

/// Keep Luna's own config out of the real user folder (held until the test ends).
pub fn isolate_config() -> std::sync::MutexGuard<'static, ()> {
    let g = env_lock();
    std::env::set_var("XDG_CONFIG_HOME", temp_dir("config"));
    g
}

fn new_agent(cfg: Config) -> SharedAgent {
    Agent::new(Box::new(|_, _| {}), cfg)
}

fn wait_until<F: Fn(&Snapshot) -> bool>(a: &SharedAgent, secs: u64, f: F) -> Snapshot {
    let start = Instant::now();
    loop {
        let s = a.snapshot();
        if f(&s) {
            return s;
        }
        if start.elapsed() > Duration::from_secs(secs) {
            panic!("timed out; items: {:#?}", s.items);
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

#[test]
fn the_startup_conversation_is_listed_even_in_older_settings() {
    let last = Selection {
        project: "example".into(),
        agent: "pi".into(),
        conversation: "saved-session.jsonl".into(),
        ..Default::default()
    };
    let a = new_agent(Config { last: last.clone(), ..Default::default() });
    let snap = a.snapshot();
    assert_eq!(snap.chats.len(), 1);
    assert_eq!(snap.chats[0].id, snap.chat);
    assert_eq!(snap.chats[0].selection, last);
    a.shutdown();
}

#[test]
fn lists_git_worktrees() {
    let repo = temp_dir("git");
    let run = |args: &[&str]| {
        let o = Command::new("git").args(args).current_dir(&repo).output().unwrap();
        assert!(o.status.success(), "{:?}", String::from_utf8_lossy(&o.stderr));
    };
    run(&["init", "-q", "-b", "main"]);
    run(&["-c", "user.email=t@t", "-c", "user.name=t", "commit", "-q", "--allow-empty", "-m", "x"]);
    let wt = repo.parent().unwrap().join(format!("luna-wt-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&wt);
    run(&["worktree", "add", "-q", "-b", "feature", wt.to_str().unwrap()]);
    let list = projects::list_worktrees(repo.to_str().unwrap());
    assert_eq!(list.len(), 2, "{list:?}");
    assert!(list[0].is_main);
    assert_eq!(list[0].name, "main");
    assert_eq!(list[1].name, "feature");
    let _ = std::fs::remove_dir_all(&wt);
}

#[test]
fn folder_without_git_is_its_own_worktree() {
    let d = temp_dir("plain");
    let list = projects::list_worktrees(d.to_str().unwrap());
    assert_eq!(list.len(), 1);
    assert!(list[0].is_main);
}

#[test]
#[ignore]
fn claude_code_end_to_end() {
    let _env = isolate_config();
    let work = temp_dir("claude-work");
    let cwd = work.to_string_lossy().to_string();
    let a = new_agent(Config::default());
    a.select(Selection { project: cwd.clone(), worktree: cwd.clone(), agent: "claude".into(), ..Default::default() });

    // 1. A command needs approval; approve it from "the UI".
    a.send("Use the Bash tool to run exactly this command: echo luna-ok > out.txt   Then reply with only the word DONE.".into(), vec![])
        .unwrap();
    let s = wait_until(&a, 120, |s| s.items.iter().any(|i| i.role == "permission") || !s.busy);
    let perm = s.items.iter().find(|i| i.role == "permission").expect("expected an approval request");
    let rid = perm.meta["requestId"].as_str().unwrap().to_string();
    assert!(perm.text.contains("echo luna-ok"), "{}", perm.text);
    a.answer_permission(&rid, "allow").unwrap();
    let s = wait_until(&a, 120, |s| !s.busy);
    assert!(work.join("out.txt").exists(), "command didn't run: {:#?}", s.items);
    let reply: String = s.items.iter().filter(|i| i.role == "assistant").map(|i| i.text.clone()).collect();
    assert!(reply.contains("DONE"), "{:#?}", s.items);
    let session_id = s.selection.conversation.clone();
    assert!(!session_id.is_empty(), "session id wasn't captured");

    // 2. The conversation shows up in the list for this folder.
    let convs = sessions::list_conversations("claude", &cwd);
    assert!(convs.iter().any(|c| c.id == session_id && !c.title.is_empty()), "{convs:?}");

    // 3. Re-selecting it (what happens after an idle shutdown or app restart) shows history and resumes.
    let snap = a.select(s.selection.clone());
    assert!(!snap.running);
    assert!(snap.items.iter().any(|i| i.role == "user" && i.text.contains("luna-ok")), "{:#?}", snap.items);
    a.send("What single word did you reply with in your previous message? Answer with just that word.".into(), vec![]).unwrap();
    let s = wait_until(&a, 120, |s| !s.busy);
    let last = s.items.iter().rev().find(|i| i.role == "assistant").unwrap();
    assert!(last.text.contains("DONE"), "resume lost context: {:#?}", s.items);
    assert_eq!(s.selection.conversation, session_id, "resume should keep the same session");

    // 4. Denying works too.
    a.send("Use the Bash tool to run: echo second > second.txt".into(), vec![]).unwrap();
    let s = wait_until(&a, 120, |s| s.items.iter().any(|i| i.role == "permission" && i.meta["status"] == "pending") || !s.busy);
    if let Some(p) = s.items.iter().find(|i| i.role == "permission" && i.meta["status"] == "pending") {
        a.answer_permission(p.meta["requestId"].as_str().unwrap(), "deny").unwrap();
    }
    wait_until(&a, 120, |s| !s.busy);
    assert!(!work.join("second.txt").exists());

    // 5. Stop button interrupts a long reply.
    a.send("Count slowly from 1 to 300, one number per line.".into(), vec![]).unwrap();
    wait_until(&a, 60, |s| s.items.last().map(|i| i.role == "assistant" && i.text.len() > 20).unwrap_or(false));
    a.interrupt();
    let s = wait_until(&a, 60, |s| !s.busy);
    let counted = s.items.iter().rev().find(|i| i.role == "assistant").unwrap();
    assert!(!counted.text.contains("300"), "interrupt didn't stop it");

    a.shutdown();
    assert!(lock(&a.inner).sel.conversation == session_id);
}

#[test]
#[ignore]
fn pi_rpc_basics() {
    let _env = isolate_config();
    let work = temp_dir("pi-work");
    let cwd = work.to_string_lossy().to_string();
    let a = new_agent(Config::default());
    a.select(Selection { project: cwd.clone(), worktree: cwd.clone(), agent: "pi".into(), ..Default::default() });
    a.send("Say hello".into(), vec![]).unwrap();
    // Without an API key Pi reports an error — the point is that we get a clean
    // answer back and don't hang.
    let s = wait_until(&a, 90, |s| !s.busy);
    println!("{:#?}", s.items);
    assert!(s.items.iter().any(|i| i.role == "assistant" || i.role == "error"), "{:#?}", s.items);
    a.shutdown();
}

/// A stand-in for `pi --mode rpc` that replays the documented event shapes.
#[cfg(unix)]
#[test]
fn pi_streaming_with_fake_pi() {
    let _env = isolate_config();
    let work = temp_dir("fakepi-work");
    let cwd = work.to_string_lossy().to_string();
    let script = work.join("fake-pi");
    write_executable_fixture(
        &script,
        r#"#!/usr/bin/env python3
import json, sys
def out(o):
    sys.stdout.write(json.dumps(o) + "\n"); sys.stdout.flush()
for line in sys.stdin:
    c = json.loads(line)
    if c["type"] == "get_state":
        out({"id": c.get("id"), "type": "response", "command": "get_state", "success": True, "data": {"sessionFile": "/tmp/fake-session.jsonl", "sessionId": "s1"}})
    elif c["type"] == "prompt":
        out({"id": c.get("id"), "type": "response", "command": "prompt", "success": True, "data": {"disposition": "started"}})
        out({"type": "agent_start"})
        out({"type": "message_update", "usage": {}, "assistantMessageEvent": {"type": "text_start", "contentIndex": 0}})
        for d in ["Hel", "lo ", "there"]:
            out({"type": "message_update", "usage": {}, "assistantMessageEvent": {"type": "text_delta", "contentIndex": 0, "delta": d}})
        out({"type": "message_update", "usage": {}, "assistantMessageEvent": {"type": "text_end", "contentIndex": 0, "content": "Hello there"}})
        out({"type": "tool_execution_start", "toolCallId": "t1", "toolName": "bash", "args": {"command": "ls -la"}})
        out({"type": "tool_execution_end", "toolCallId": "t1", "toolName": "bash", "result": {}, "isError": True})
        out({"type": "extension_ui_request", "id": "u1", "method": "confirm", "title": "Proceed?"})
        out({"type": "agent_end", "messages": [], "willRetry": False})
        out({"type": "agent_settled", "aborted": False})
    elif c["type"] == "extension_ui_response":
        sys.stderr.write("got ui response cancelled=%s\n" % c.get("cancelled"))
"#,
    );
    let cfg = Config { pi_path: script.to_string_lossy().to_string(), ..Default::default() };
    let a = new_agent(cfg);
    a.select(Selection { project: cwd.clone(), worktree: cwd.clone(), agent: "pi".into(), ..Default::default() });
    a.send("hi".into(), vec![]).unwrap();
    let s = wait_until(&a, 20, |s| !s.busy);
    let texts: Vec<(&str, &str)> = s.items.iter().map(|i| (i.role.as_str(), i.text.as_str())).collect();
    assert!(texts.contains(&("assistant", "Hello there")), "{texts:?}");
    assert!(texts.contains(&("tool", "bash · ls -la")), "{texts:?}");
    let tool = s.items.iter().find(|i| i.role == "tool").unwrap();
    assert_eq!(tool.meta["failed"], true);
    assert_eq!(s.selection.conversation, "/tmp/fake-session.jsonl");
    // Second message on the same process works.
    a.send("again".into(), vec![]).unwrap();
    let s = wait_until(&a, 20, |s| !s.busy);
    assert_eq!(s.items.iter().filter(|i| i.role == "assistant").count(), 2);
    a.shutdown();
}

/// An agent that ends while nobody waits for it isn't a reply; one that dies mid-answer is news.
#[cfg(unix)]
#[test]
fn only_an_agent_that_stops_mid_answer_leaves_something_unread() {
    let _env = isolate_config();
    let work = temp_dir("fakepi-exit");
    let cwd = work.to_string_lossy().into_owned();
    let script = work.join("fake-pi");
    write_executable_fixture(&script, r#"#!/usr/bin/env python3
import json, sys, time
for line in sys.stdin:
    c = json.loads(line)
    if c['type'] == 'prompt':
        print(json.dumps({'type': 'response', 'command': 'prompt', 'id': c['id'], 'success': True}), flush=True)
        if 'quiet' in c['message']:
            print(json.dumps({'type': 'agent_start'}), flush=True)
            print(json.dumps({'type': 'agent_end', 'messages': [], 'willRetry': False}), flush=True)
            print(json.dumps({'type': 'agent_settled', 'aborted': False}), flush=True)
            time.sleep(0.5)
        sys.exit(3)
"#);
    let a = new_agent(Config { pi_path: script.to_string_lossy().into_owned(), ..Default::default() });
    a.select(Selection { project: cwd.clone(), worktree: cwd, agent: "pi".into(), ..Default::default() });
    a.send("quiet".into(), vec![]).unwrap();
    let s = wait_until(&a, 10, |s| s.items.iter().any(|i| i.role == "error"));
    assert!(!s.unread, "it ended after its turn: {:?}", s.items);
    a.send("die".into(), vec![]).unwrap();
    let s = wait_until(&a, 10, |s| s.items.iter().filter(|i| i.role == "error").count() == 2);
    assert!(s.unread, "you were waiting for this one");
    a.shutdown();
}

/// Looking at a chat starts nothing; beginning to type starts Pi, which is asked for both
/// readings at once, without a prompt.
#[cfg(unix)]
#[test]
fn pi_gets_ready_as_you_type_and_reports_both_readings() {
    let _env = isolate_config();
    let work = temp_dir("fakepi-footer");
    let cwd = work.to_string_lossy().into_owned();
    let script = work.join("fake-pi");
    write_executable_fixture(&script, r#"#!/usr/bin/env python3
import json, sys
state = json.loads(sys.stdin.readline())
stats = json.loads(sys.stdin.readline())
assert [state['type'], stats['type']] == ['get_state', 'get_session_stats']
for call, data in [(state, {'model': {'name': 'Example Model'}}),
                   (stats, {'contextUsage': {'tokens': 12000, 'contextWindow': 200000}})]:
    print(json.dumps({'type': 'response', 'command': call['type'], 'id': call['id'], 'success': True, 'data': data}), flush=True)
for line in sys.stdin:
    raise AssertionError(line)
"#);
    let a = new_agent(Config { pi_path: script.to_string_lossy().into_owned(), ..Default::default() });
    let s = a.select(Selection { project: cwd.clone(), worktree: cwd, agent: "pi".into(), ..Default::default() });
    a.mark_read(Some(s.chat), Some(s.chat));
    assert!(!a.snapshot().running);
    a.detect_pi_metrics(s.chat);
    let s = wait_until(&a, 5, |s| s.model == "Example Model" && s.context.is_some());
    assert!(s.items.is_empty());
    a.shutdown();
}

/// Pi's "/" list is Pi's: its built-in commands (as its RPC calls, with its models and
/// thinking levels to choose from) and its own skills, templates and extension commands.
#[cfg(unix)]
#[test]
fn pi_commands_and_settings_come_from_pi() {
    let _env = isolate_config();
    let work = temp_dir("fakepi-skills");
    let cwd = work.to_string_lossy().to_string();
    let script = work.join("fake-pi");
    write_executable_fixture(
        &script,
        r#"#!/usr/bin/env python3
import json, sys
def out(o):
    sys.stdout.write(json.dumps(o) + "\n"); sys.stdout.flush()
def ok(c, data=None):
    out({"id": c.get("id"), "type": "response", "command": c["type"], "success": True, "data": data})
model = {"provider": "anthropic", "id": "opus", "name": "Opus"}
for line in sys.stdin:
    c = json.loads(line)
    t = c["type"]
    if t == "get_state": ok(c, {"sessionFile": "/tmp/s.jsonl", "model": model, "thinkingLevel": "medium"})
    elif t == "get_available_models": ok(c, {"models": [model, {"provider": "openai", "id": "gpt", "name": "GPT"}]})
    elif t == "get_available_thinking_levels": ok(c, {"levels": ["off", "medium", "high"]})
    elif t == "get_commands": ok(c, {"commands": [
            {"name": "skill:review", "description": "Review the changes", "source": "skill"},
            {"name": "standup", "description": "Write my standup", "source": "prompt"}]})
    elif t == "set_model":
        model = {"provider": c["provider"], "id": c["modelId"], "name": c["modelId"].upper()}
        ok(c, model)
    elif t == "get_session_stats": ok(c, {"userMessages": 2, "assistantMessages": 2, "toolCalls": 3, "tokens": {"total": 12400}, "cost": 0.05, "contextUsage": {"tokens": 9000, "contextWindow": 200000}})
    elif t == "get_last_assistant_text": ok(c, {"text": "the last reply"})
    elif t == "prompt":
        ok(c, {"disposition": "started"})
        out({"type": "message_update", "usage": {}, "assistantMessageEvent": {"type": "text_start", "contentIndex": 0}})
        # echo what Pi was given, so the test can see the skill command arrived intact
        out({"type": "message_update", "usage": {}, "assistantMessageEvent": {"type": "text_delta", "contentIndex": 0, "delta": "got: " + c["message"]}})
        out({"type": "agent_settled", "aborted": False})
"#,
    );
    let cfg = Config { pi_path: script.to_string_lossy().to_string(), ..Default::default() };
    let a = new_agent(cfg);
    a.select(Selection { project: cwd.clone(), worktree: cwd.clone(), agent: "pi".into(), ..Default::default() });
    let cmds = a.commands().unwrap();
    let names: Vec<&str> = cmds.iter().filter_map(|c| c["name"].as_str()).collect();
    assert_eq!(&names[..2], ["model", "thinking"], "{names:?}");
    assert!(names.ends_with(&["skill:review", "standup"]), "{names:?}");
    let model = &cmds[0];
    assert_eq!(model["current"], "anthropic/opus");
    assert_eq!(model["choices"][1]["value"], "openai/gpt");
    assert_eq!(cmds[1]["choices"].as_array().unwrap().len(), 3);
    // a built-in is Pi's RPC call, and the choice is kept for next time
    a.send("/model openai/gpt".into(), vec![]).unwrap();
    let s = wait_until(&a, 20, |s| s.items.iter().any(|i| i.text == "Pi uses GPT from now on."));
    assert_eq!(s.items.iter().rfind(|i| i.role == "user").unwrap().text, "/model openai/gpt");
    assert_eq!(lock(&a.inner).cfg.options("pi")["model"], "openai/gpt");
    a.send("/session".into(), vec![]).unwrap();
    wait_until(&a, 20, |s| s.items.iter().any(|i| i.text.starts_with("2 messages from you") && i.text.contains("12k tokens · $0.05") && i.text.contains("9k of 200k")));
    a.send("/copy".into(), vec![]).unwrap();
    let s = wait_until(&a, 20, |s| s.items.iter().any(|i| i.text == "Copied the last reply."));
    assert_eq!(s.items.last().unwrap().meta["copy"], "the last reply");
    // a skill goes to Pi exactly as typed, for Pi to expand (as in Orca)
    a.send("/skill:review the auth module".into(), vec![]).unwrap();
    let s = wait_until(&a, 20, |s| !s.busy && s.items.iter().any(|i| i.role == "assistant"));
    assert!(s.items.iter().any(|i| i.role == "assistant" && i.text == "got: /skill:review the auth module"), "{:?}", s.items);
    a.shutdown();
}

/// Claude Code's "/" list is what it says about itself; every command goes to it as typed,
/// and its own answers show; /model is kept for next time.
#[cfg(unix)]
#[test]
fn claude_commands_come_from_claude_code() {
    let _env = isolate_config();
    let work = temp_dir("fakeclaude");
    let cwd = work.to_string_lossy().to_string();
    let script = work.join("fake-claude");
    write_executable_fixture(
        &script,
        r#"#!/usr/bin/env python3
import json, sys
def out(o):
    sys.stdout.write(json.dumps(o) + "\n"); sys.stdout.flush()
open(sys.argv[0] + ".args", "w").write(" ".join(sys.argv[1:]))
for line in sys.stdin:
    c = json.loads(line)
    if c["type"] == "control_request" and c["request"]["subtype"] == "initialize":
        out({"type": "control_response", "response": {"subtype": "success", "request_id": c["request_id"], "response": {
            "commands": [{"name": "compact", "description": "Free up context", "argumentHint": "<instructions>"},
                         {"name": "effort", "description": "Set effort", "argumentHint": "[low|medium|high]"},
                         {"name": "model", "description": "Set the model", "argumentHint": "[model]"}],
            "models": [{"value": "default", "displayName": "Default", "description": "Recommended"}, {"value": "haiku", "displayName": "Haiku", "description": "Fastest"}]}}})
    elif c["type"] == "user":
        text = c["message"]["content"]
        out({"type": "system", "subtype": "init", "session_id": "c1"})
        out({"type": "assistant", "message": {"model": "<synthetic>", "content": [{"type": "text", "text": "ran " + text}]}})
        out({"type": "result", "is_error": False, "result": "ran " + text})
"#,
    );
    let cfg = Config { claude_path: script.to_string_lossy().to_string(), ..Default::default() };
    let a = new_agent(cfg);
    a.select(Selection { project: cwd.clone(), worktree: cwd.clone(), agent: "claude".into(), ..Default::default() });
    let cmds = a.commands().unwrap();
    let names: Vec<&str> = cmds.iter().filter_map(|c| c["name"].as_str()).collect();
    assert_eq!(names, ["compact", "effort", "model"]);
    assert_eq!(cmds[0]["hint"], "<instructions>");
    assert!(cmds[0].get("choices").is_none(), "free text is free");
    assert_eq!(cmds[1]["choices"].as_array().unwrap().len(), 3, "[low|medium|high] are its choices");
    assert_eq!(cmds[2]["choices"][1]["name"], "Haiku");
    assert_eq!(cmds[2]["current"], "default");
    a.send("/model haiku".into(), vec![]).unwrap();
    let s = wait_until(&a, 20, |s| !s.busy && s.items.iter().any(|i| i.role == "assistant"));
    assert!(s.items.iter().any(|i| i.role == "assistant" && i.text == "ran /model haiku"), "{:?}", s.items);
    assert_eq!(lock(&a.inner).cfg.options("claude")["model"], "haiku");
    // a typo isn't kept
    a.send("/effort hgh".into(), vec![]).unwrap();
    wait_until(&a, 20, |s| !s.busy);
    assert!(!lock(&a.inner).cfg.options("claude").contains_key("effort"));
    // next time it starts on the model you chose
    a.shutdown();
    let a = new_agent(Config { claude_path: script.to_string_lossy().to_string(), agent_options: lock(&a.inner).cfg.agent_options.clone(), ..Default::default() });
    a.select(Selection { project: cwd.clone(), worktree: cwd.clone(), agent: "claude".into(), ..Default::default() });
    a.commands().unwrap();
    let args = std::fs::read_to_string(work.join("fake-claude.args")).unwrap();
    assert!(args.contains("--model haiku"), "{args}");
    a.shutdown();
}

/// An agent you add that speaks ACP brings everything of its own: its commands, its
/// settings (as choices), its conversations (played back), its approvals.
#[cfg(unix)]
#[test]
fn an_acp_agent_brings_its_own_commands_settings_and_conversations() {
    use crate::config::CustomAgent;
    let _env = isolate_config();
    let work = temp_dir("fakeacp");
    let cwd = work.to_string_lossy().to_string();
    let script = custom_agent_script(
        &work,
        r#"
import json
def out(o):
    sys.stdout.write(json.dumps(o) + "\n"); sys.stdout.flush()
def update(u):
    out({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "s1", "update": u}})
model = "fast"
config = lambda: [{"id": "model", "name": "Model", "category": "model", "type": "select", "currentValue": model,
                   "options": [{"value": "fast", "name": "Fast"}, {"value": "smart", "name": "Smart"}]}]
waiting = None
for line in sys.stdin:
    m = json.loads(line)
    method, i, p = m.get("method"), m.get("id"), m.get("params", {})
    if method == "initialize":
        out({"jsonrpc": "2.0", "id": i, "result": {"protocolVersion": 1, "agentCapabilities": {"loadSession": True, "sessionCapabilities": {"list": {}, "delete": {}}}}})
    elif method in ("session/new", "session/load"):
        if method == "session/load":
            update({"sessionUpdate": "user_message_chunk", "content": {"type": "text", "text": "earlier question"}})
            update({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "earlier "}})
            update({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "answer"}})
        out({"jsonrpc": "2.0", "id": i, "result": {"sessionId": "s1", "configOptions": config()}})
        update({"sessionUpdate": "available_commands_update", "availableCommands": [{"name": "plan", "description": "Make a plan", "input": {"hint": "what to plan"}}]})
    elif method == "session/set_config_option":
        model = p["value"]
        out({"jsonrpc": "2.0", "id": i, "result": {"configOptions": config()}})
    elif method == "session/delete":
        open(sys.argv[0] + ".deleted", "w").write(p["sessionId"])
        out({"jsonrpc": "2.0", "id": i, "result": {}})
    elif method == "session/list":
        out({"jsonrpc": "2.0", "id": i, "result": {"sessions": [{"sessionId": "s1", "cwd": p["cwd"], "title": "Fix the login", "updatedAt": "2026-11-30T10:00:00Z"}]}})
    elif method == "session/prompt":
        text = p["prompt"][0]["text"]
        update({"sessionUpdate": "tool_call", "toolCallId": "t1", "title": "Edit main.rs", "kind": "edit", "status": "pending"})
        waiting = i
        out({"jsonrpc": "2.0", "id": 900, "method": "session/request_permission", "params": {"sessionId": "s1", "toolCall": {"toolCallId": "t1", "title": "Edit main.rs"},
             "options": [{"optionId": "always", "name": "Always", "kind": "allow_always"}, {"optionId": "yes", "name": "Allow", "kind": "allow_once"}, {"optionId": "no", "name": "Reject", "kind": "reject_once"}]}})
        prompt_text = text
    elif i == 900:
        chosen = m["result"]["outcome"].get("optionId")
        if prompt_text != "silent" or chosen != "yes":
            update({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "[" + model + "] " + prompt_text + " / " + str(chosen)}})
        out({"jsonrpc": "2.0", "id": waiting, "result": {"stopReason": "end_turn"}})
"#,
    );
    let cfg = Config { custom_agents: vec![CustomAgent { id: "acp".into(), name: "Acme".into(), command: script, args: String::new() }], ..Default::default() };
    let a = new_agent(cfg);
    a.select(Selection { project: cwd.clone(), worktree: cwd.clone(), agent: "custom:acp".into(), ..Default::default() });
    let cmds = a.commands().unwrap();
    let names: Vec<&str> = cmds.iter().filter_map(|c| c["name"].as_str()).collect();
    assert_eq!(names, ["model", "plan"]);
    assert_eq!(cmds[0]["current"], "fast");
    assert_eq!(cmds[1]["hint"], "what to plan");
    // a setting: the agent's own call, and kept for next time
    a.send("/model smart".into(), vec![]).unwrap();
    wait_until(&a, 20, |s| s.items.iter().any(|i| i.text == "Model: Smart, from now on."));
    assert_eq!(lock(&a.inner).cfg.options("custom:acp")["model"], "smart");
    // A silent approval in the background is not an unread reply.
    a.send("silent".into(), vec![]).unwrap();
    let silent = wait_until(&a, 20, |s| s.chats.iter().any(|c| c.waiting_for_you));
    assert!(!silent.unread);
    let perm = silent.items.iter().rfind(|i| i.role == "permission").unwrap();
    let rid = perm.meta["requestId"].as_str().unwrap().to_string();
    a.answer_permission(&rid, "allow").unwrap();
    assert!(a.answer_permission(&rid, "allow").is_err(), "double-click can't answer again");
    let silent = wait_until(&a, 20, |s| !s.busy);
    assert!(!silent.unread);
    assert!(!silent.chats[0].waiting_for_you);
    assert!(silent.items.iter().any(|i| i.role == "permission" && i.meta["status"] == "allowed"));

    // A real reply after approval still becomes unread.
    a.send("/plan the release".into(), vec![]).unwrap();
    let s = wait_until(&a, 20, |s| s.items.iter().any(|i| i.role == "permission" && i.meta["status"] == "pending"));
    let perm = s.items.iter().rfind(|i| i.role == "permission").unwrap();
    assert_eq!(perm.text, "Edit main.rs");
    a.answer_permission(perm.meta["requestId"].as_str().unwrap(), "allow").unwrap();
    let s = wait_until(&a, 20, |s| !s.busy);
    assert!(s.unread);
    assert!(s.items.iter().any(|i| i.role == "assistant" && i.text == "[smart] /plan the release / yes"), "{:?}", s.items);
    assert!(s.items.iter().any(|i| i.role == "tool" && i.text == "Edit main.rs"));
    // its conversations, as it lists them; opening one plays it back
    let list = a.conversations().unwrap();
    assert_eq!((list[0].id.as_str(), list[0].title.as_str()), ("s1", "Fix the login"));
    // (the chat on screen is s1 itself, and an open chat is shown as it is: close it first)
    assert!(a.close_conversation("custom:acp", "s1"));
    let snap = a.select(Selection { project: cwd.clone(), worktree: cwd.clone(), agent: "custom:acp".into(), conversation: "s1".into() });
    let said: Vec<&str> = snap.items.iter().map(|i| i.text.as_str()).collect();
    assert_eq!(said, ["Opening this conversation…"]);
    assert_eq!(snap.chats.len(), 1, "opening a saved chat lists it before sending");
    let s = wait_until(&a, 20, |s| s.items.len() >= 2 && !s.items.iter().any(|i| i.role == "info"));
    let told: Vec<(&str, &str)> = s.items.iter().map(|i| (i.role.as_str(), i.text.as_str())).collect();
    assert_eq!(told, [("user", "earlier question"), ("assistant", "earlier answer")]);
    assert!(s.items.iter().all(|i| i.meta["history"] == true), "and \"Opening…\" is gone once it's told");
    let blank = a.select(Selection { project: cwd.clone(), worktree: cwd.clone(), agent: "custom:acp".into(), ..Default::default() });
    assert_eq!(blank.chats.len(), 1, "blank chats are not added");
    a.shutdown();
    let a = new_agent(crate::config::load());
    let restored = a.snapshot();
    assert_eq!(restored.chats.len(), 1);
    assert!(!restored.chats[0].busy && restored.items.is_empty());
    let restored_id = restored.chats[0].id;
    assert_eq!(restored.chats[0].selection.conversation, "s1");
    a.show_chat(restored_id).unwrap();
    let s = wait_until(&a, 20, |s| s.items.iter().any(|i| i.text == "earlier answer"));
    let blank = a.unlist_chat(restored_id);
    assert_ne!(blank.chat, restored_id);
    assert!(blank.items.is_empty());
    let removed = crate::config::load();
    assert!(removed.open_chats.is_empty());
    assert!(removed.last.conversation.is_empty(), "removal must not resurrect the shown chat on startup");
    let reopened = a.select(s.selection);
    assert_ne!(reopened.chat, blank.chat);
    assert_eq!(reopened.chats.len(), 1);
    wait_until(&a, 20, |s| s.items.iter().any(|i| i.text == "earlier answer"));
    // it says it can delete: it's asked to
    a.acp_delete("s1").unwrap();
    assert_eq!(std::fs::read_to_string(work.join("agent-cli.deleted")).unwrap(), "s1");
    a.shutdown();
}

#[test]
fn pi_session_files_are_listed_and_read() {
    let root = temp_dir("pisessions");
    let _env = env_lock();
    std::env::set_var("PI_CODING_AGENT_SESSION_DIR", &root);
    let cwd = "/home/me/Second Brain";
    let dir = root.join(sessions::pi_folder_name(cwd));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("2026-11-28T10-00-00-000Z_abc.jsonl");
    let lines = [
        r#"{"type":"session","version":3,"id":"abc","timestamp":"2026-11-28T10:00:00.000Z","cwd":"/home/me/Second Brain"}"#,
        r#"{"type":"message","id":"m0","parentId":null,"timestamp":"x","message":{"role":"system","content":"","sections":{}}}"#,
        r#"{"type":"message","id":"m1","parentId":"m0","timestamp":"x","message":{"role":"user","content":"Tidy my notes","timestamp":1}}"#,
        r#"{"type":"message","id":"m2","parentId":"m1","timestamp":"x","message":{"role":"assistant","content":[{"type":"text","text":"Sure!"},{"type":"toolCall","id":"c1","name":"bash","arguments":{"command":"ls"}}],"stopReason":"toolUse","timestamp":2}}"#,
        r#"{"type":"message","id":"m3","parentId":"m2","timestamp":"x","message":{"role":"toolResult","toolCallId":"c1","toolName":"bash","content":[{"type":"text","text":"a.md"}],"isError":false,"timestamp":3}}"#,
        r#"{"type":"session_info","id":"i1","parentId":"m3","timestamp":"x","name":"Notes cleanup"}"#,
    ];
    std::fs::write(&file, lines.join("\n")).unwrap();
    let convs = sessions::list_conversations("pi", cwd);
    assert_eq!(convs.len(), 1);
    assert_eq!(convs[0].title, "Notes cleanup");
    // The named chat is in a different worktree than the selected chat and the
    // saved Open chats label is still just its first message.
    let a = new_agent(Config {
        last: Selection { worktree: "/elsewhere".into(), ..Default::default() },
        open_chats: vec![crate::config::SavedOpenChat {
            selection: Selection { worktree: cwd.into(), agent: "pi".into(), conversation: convs[0].id.clone(), ..Default::default() },
            title: "Tidy my notes".into(),
            unread: true,
        }],
        ..Default::default()
    });
    let before = a.snapshot();
    let titles = a.open_chat_titles();
    assert_eq!(titles.len(), 1);
    assert_eq!(titles[0].selection.worktree, cwd);
    assert_eq!(titles[0].title, "Notes cleanup");
    let after = a.snapshot();
    assert_eq!(after.chat, before.chat);
    assert!(!after.running && after.chats.iter().any(|c| c.unread));

    let hist = sessions::load_history("pi", cwd, &convs[0].id, 40);
    let flat: Vec<(String, String)> = hist.into_iter().map(|h| (h.role, h.text)).collect();
    assert_eq!(
        flat,
        vec![
            ("user".into(), "Tidy my notes".into()),
            ("assistant".into(), "Sure!".into()),
            ("tool".into(), "bash · ls".into())
        ]
    );
    std::fs::write(&file, format!("{}\n{{\"type\":\"session_info\",\"name\":\"Organising the vault\"}}", lines.join("\n"))).unwrap();
    assert_eq!(a.open_chat_titles()[0].title, "Organising the vault");
    std::fs::remove_file(&file).unwrap();
    assert!(a.open_chat_titles().is_empty());
    assert_eq!(a.snapshot().chats[0].title, "Tidy my notes", "a missing file keeps the saved fallback");
    std::env::remove_var("PI_CODING_AGENT_SESSION_DIR");
}

/// Even if Luna itself was started from an Orca terminal, the agents it starts must
/// not carry that terminal's ORCA_* identity (Orca's hooks would report them as that tab).
#[cfg(unix)]
#[test]
fn agents_do_not_inherit_orca_identity() {
    let _env = isolate_config();
    let work = temp_dir("env-work");
    let cwd = work.to_string_lossy().to_string();
    let script = work.join("fake-pi");
    write_executable_fixture(
        &script,
        r#"#!/usr/bin/env python3
import json, os, sys
def out(o):
    sys.stdout.write(json.dumps(o) + "\n"); sys.stdout.flush()
for line in sys.stdin:
    c = json.loads(line)
    if c["type"] == "prompt":
        seen = ",".join(sorted(k for k in os.environ if k.startswith("ORCA_"))) or "none"
        out({"id": c.get("id"), "type": "response", "command": "prompt", "success": True, "data": {"disposition": "started"}})
        out({"type": "message_update", "usage": {}, "assistantMessageEvent": {"type": "text_delta", "contentIndex": 0, "delta": "env:" + seen}})
        out({"type": "agent_settled", "aborted": False})
"#,
    );
    std::env::set_var("ORCA_PANE_KEY", "tab-123");
    std::env::set_var("ORCA_AGENT_HOOK_PORT", "4567");
    let a = new_agent(Config { pi_path: script.to_string_lossy().to_string(), ..Default::default() });
    a.select(Selection { project: cwd.clone(), worktree: cwd.clone(), agent: "pi".into(), ..Default::default() });
    a.send("hi".into(), vec![]).unwrap();
    let s = wait_until(&a, 20, |s| !s.busy);
    std::env::remove_var("ORCA_PANE_KEY");
    std::env::remove_var("ORCA_AGENT_HOOK_PORT");
    let reply = s.items.iter().find(|i| i.role == "assistant").map(|i| i.text.clone()).unwrap_or_default();
    assert_eq!(reply, "env:none", "{:#?}", s.items);
    a.shutdown();
}

/// Big conversation files: the title comes from the head/tail only, and history from the tail.
#[test]
fn large_claude_conversation_title_and_history() {
    let root = temp_dir("bigclaude");
    let _env = env_lock();
    std::env::set_var("CLAUDE_CONFIG_DIR", &root);
    let cwd = "/home/me/Big Project";
    let dir = root.join("projects").join(sessions::claude_folder_name(cwd));
    std::fs::create_dir_all(&dir).unwrap();
    let mut body = String::new();
    body.push_str(r#"{"type":"user","message":{"role":"user","content":"Plan the big refactor"},"cwd":"/home/me/Big Project","sessionId":"big"}"#);
    body.push('\n');
    let filler = format!(
        r#"{{"type":"assistant","message":{{"role":"assistant","content":[{{"type":"text","text":"{}"}}]}}}}"#,
        "x".repeat(2000)
    );
    while body.len() < 6 * 1024 * 1024 {
        body.push_str(&filler);
        body.push('\n');
    }
    body.push_str(r#"{"type":"user","message":{"role":"user","content":"Last question?"}}"#);
    body.push('\n');
    body.push_str(r#"{"type":"custom-title","customTitle":"Refactor plan","sessionId":"big"}"#);
    body.push('\n');
    std::fs::write(dir.join("big.jsonl"), &body).unwrap();

    let t = Instant::now();
    let convs = sessions::list_conversations("claude", cwd);
    let first = t.elapsed();
    assert_eq!(convs.len(), 1);
    assert_eq!(convs[0].title, "Refactor plan");
    let t = Instant::now();
    let _ = sessions::list_conversations("claude", cwd);
    assert!(t.elapsed() <= first + Duration::from_millis(5), "second listing should hit the cache");

    let hist = sessions::load_history("claude", cwd, "big", 5);
    assert_eq!(hist.last().map(|h| h.text.as_str()), Some("Last question?"));
    assert!(sessions::conversation_mtime("claude", cwd, "big").is_some());
    std::env::remove_var("CLAUDE_CONFIG_DIR");
}

/// Regression: Luna's voice reacts to agent events while the agent holds its lock.
/// Reading settings from inside that callback used to deadlock the whole app.
#[cfg(unix)]
#[test]
fn voice_never_deadlocks_the_agent() {
    use crate::companion::{Companion, Prefs};
    use std::sync::{Arc, Mutex, OnceLock};
    let _env = isolate_config();
    let work = temp_dir("voice-work");
    let cwd = work.to_string_lossy().to_string();
    let script = work.join("fake-pi");
    write_executable_fixture(
        &script,
        r#"#!/usr/bin/env python3
import json, sys
def out(o):
    sys.stdout.write(json.dumps(o) + "\n"); sys.stdout.flush()
for line in sys.stdin:
    c = json.loads(line)
    if c["type"] == "prompt":
        out({"id": c.get("id"), "type": "response", "command": "prompt", "success": True, "data": {"disposition": "started"}})
        out({"type": "message_update", "usage": {}, "assistantMessageEvent": {"type": "text_delta", "contentIndex": 0, "delta": "hi"}})
        out({"type": "agent_settled", "aborted": False})
"#,
    );

    let agent_slot: Arc<OnceLock<SharedAgent>> = Arc::new(OnceLock::new());
    let said: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(vec![]));
    let (slot2, said2) = (agent_slot.clone(), said.clone());
    let voice = Companion::new(
        Box::new(move |t, _| said2.lock().unwrap().push(t)),
        // like the real app: settings are read from the agent
        Box::new(move || {
            let c = slot2.get().map(|a| lock(&a.inner).cfg.clone()).unwrap_or_default();
            Prefs { greetings: c.talk_greetings, agent: c.talk_agent, wellbeing: c.talk_wellbeing }
        }),
        Box::new(|| 0.0),
        Box::new(|| false),
        Box::new(|_| {}),
        Box::new(|| {}),
    );
    let v2 = voice.clone();
    let a = Agent::new(
        Box::new(move |event, payload| {
            if event == "chat" {
                v2.on_chat_event(&payload);
            }
        }),
        Config { pi_path: script.to_string_lossy().to_string(), ..Default::default() },
    );
    let _ = agent_slot.set(a.clone());
    a.select(Selection { project: cwd.clone(), worktree: cwd.clone(), agent: "pi".into(), ..Default::default() });
    a.send("hi".into(), vec![]).unwrap();
    wait_until(&a, 10, |s| !s.busy);
    // the agent is still responsive and Luna announced the reply
    let t = Instant::now();
    while said.lock().unwrap().is_empty() && t.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(said.lock().unwrap().iter().any(|l| l.contains("Pi") || l.contains("done") || l.contains("Done") || l.contains("ready")), "{:?}", said.lock().unwrap());
    let _ = a.snapshot();
    a.shutdown();
}

#[cfg(unix)]
fn custom_agent_script(dir: &std::path::Path, body: &str) -> String {
    let p = dir.join("agent-cli");
    write_executable_fixture(&p, format!("#!/usr/bin/env python3\nimport sys, time, os\n{body}\n"));
    p.to_string_lossy().to_string()
}

/// Agents you add yourself: prompt in the arguments, coloured output, streamed.
#[cfg(unix)]
#[test]
fn custom_agent_with_prompt_argument() {
    use crate::config::CustomAgent;
    let _env = isolate_config();
    let work = temp_dir("custom-arg");
    let cwd = work.to_string_lossy().to_string();
    let cmd = custom_agent_script(
        &work,
        r#"msg = sys.argv[2]
sys.stdout.write("\x1b[32mthinking\x1b[0m about: ")
sys.stdout.flush(); time.sleep(0.2)
sys.stdout.write(msg + "\n")
sys.stdout.write("cwd=" + os.path.basename(os.getcwd()) + "\n")"#,
    );
    let cfg = Config {
        custom_agents: vec![CustomAgent { id: "x".into(), name: "My CLI".into(), command: cmd, args: "exec {prompt}".into() }],
        ..Default::default()
    };
    let a = new_agent(cfg);
    a.select(Selection { project: cwd.clone(), worktree: cwd.clone(), agent: "custom:x".into(), ..Default::default() });
    a.send("hello there".into(), vec![]).unwrap();
    let s = wait_until(&a, 20, |s| !s.busy);
    let reply = s.items.iter().find(|i| i.role == "assistant").map(|i| i.text.clone()).unwrap_or_default();
    assert_eq!(reply, format!("thinking about: hello there\ncwd={}", work.file_name().unwrap().to_string_lossy()), "{:#?}", s.items);
    assert!(!s.items.iter().any(|i| i.role == "error"));
    // a second message works too (a fresh run)
    a.send("again".into(), vec![]).unwrap();
    let s = wait_until(&a, 20, |s| !s.busy);
    assert_eq!(s.items.iter().filter(|i| i.role == "assistant").count(), 2);
}

/// A failing agent shows its error output.
#[cfg(unix)]
#[test]
fn custom_agent_failure_is_reported() {
    use crate::config::CustomAgent;
    let _env = isolate_config();
    let work = temp_dir("custom-fail");
    let cwd = work.to_string_lossy().to_string();
    let cmd = custom_agent_script(&work, r#"sys.stderr.write("error: not logged in\n"); sys.exit(2)"#);
    let cfg = Config {
        custom_agents: vec![CustomAgent { id: "z".into(), name: "Broken".into(), command: cmd, args: "{prompt}".into() }],
        ..Default::default()
    };
    let a = new_agent(cfg);
    a.select(Selection { project: cwd.clone(), worktree: cwd, agent: "custom:z".into(), ..Default::default() });
    a.send("hi".into(), vec![]).unwrap();
    let s = wait_until(&a, 20, |s| !s.busy);
    let err = s.items.iter().find(|i| i.role == "error").map(|i| i.text.clone()).unwrap_or_default();
    assert!(err.contains("not logged in"), "{:#?}", s.items);
}

#[test]
fn splits_arguments_like_a_shell() {
    assert_eq!(crate::util::split_args(r#"exec --model "gpt 5" {prompt}"#), vec!["exec", "--model", "gpt 5", "{prompt}"]);
    assert_eq!(crate::util::split_args("  -p   {prompt} "), vec!["-p", "{prompt}"]);
    assert_eq!(crate::util::strip_ansi("\x1b[1;32mok\x1b[0m\r\n"), "ok\n");
}

#[test]
#[ignore]
fn the_real_claude_code_lists_and_runs_its_own_commands() {
    let _cfg = isolate_config();
    let dir = temp_dir("claude-real-cmds").display().to_string();
    let a = new_agent(Config::default());
    a.select(Selection { project: dir.clone(), worktree: dir, agent: "claude".into(), ..Default::default() });
    let cmds = a.commands().unwrap();
    let model = cmds.iter().find(|c| c["name"] == "model").expect("/model is Claude Code's own");
    assert!(model["choices"].as_array().unwrap().iter().any(|c| c["value"] == "haiku"));
    assert!(cmds.iter().any(|c| c["name"] == "compact") && cmds.iter().any(|c| c["name"] == "context"));
    a.send("/model haiku".into(), vec![]).unwrap();
    let s = wait_until(&a, 60, |s| !s.busy && s.items.iter().any(|i| i.role == "assistant"));
    eprintln!("{:?}", s.items.iter().map(|i| (&i.role, &i.text)).collect::<Vec<_>>());
    assert!(s.items.iter().any(|i| i.role == "assistant" && i.text.contains("Haiku")));
    assert_eq!(lock(&a.inner).cfg.options("claude")["model"], "haiku");
    a.send("/context".into(), vec![]).unwrap();
    let s = wait_until(&a, 60, |s| !s.busy && s.items.iter().filter(|i| i.role == "assistant").count() >= 2);
    assert!(s.items.iter().any(|i| i.role == "assistant" && i.text.contains("Context")));
    a.shutdown();
}

#[test]
#[ignore]
fn the_real_pi_lists_its_commands_and_settings() {
    let _cfg = isolate_config();
    let dir = temp_dir("pi-real-cmds").display().to_string();
    let a = new_agent(Config::default());
    a.select(Selection { project: dir.clone(), worktree: dir, agent: "pi".into(), ..Default::default() });
    let cmds = a.commands().unwrap();
    let model = cmds.iter().find(|c| c["name"] == "model").unwrap();
    let choices = model["choices"].as_array().unwrap();
    assert!(!choices.is_empty() && !model["current"].as_str().unwrap().is_empty());
    let other = choices.iter().map(|c| c["value"].as_str().unwrap().to_string()).find(|v| *v != model["current"]).unwrap();
    a.send(format!("/model {other}"), vec![]).unwrap();
    wait_until(&a, 20, |s| s.items.iter().any(|i| i.text.ends_with("from now on.")));
    assert_eq!(lock(&a.inner).cfg.options("pi")["model"], other);
    a.send("/model nowhere/none".into(), vec![]).unwrap();
    wait_until(&a, 20, |s| s.items.iter().any(|i| i.role == "error"));
    assert_eq!(lock(&a.inner).cfg.options("pi")["model"], other, "a model Pi doesn't have isn't kept");
    let levels = cmds.iter().find(|c| c["name"] == "thinking").unwrap();
    assert!(levels["choices"].as_array().map(|c| !c.is_empty()).unwrap_or(false));
    a.send("/session".into(), vec![]).unwrap();
    wait_until(&a, 20, |s| s.items.iter().any(|i| i.text.contains("messages from you")));
    a.shutdown();
}

/// An agent you added deletes its conversations its own way: its own command (Gemini,
/// OpenCode), or its file (Codex), as Luna does for Pi's and Claude Code's.
#[cfg(unix)]
#[test]
fn agents_you_add_delete_their_conversations_their_own_way() {
    use crate::config::CustomAgent;
    let _env = env_lock();
    let bin = temp_dir("own-delete-bin");
    let work = temp_dir("own-delete-work");
    let cwd = work.to_string_lossy().to_string();
    // a stand-in "opencode": deletes s1 (and says nothing), refuses anything else
    let tool = bin.join("opencode");
    write_executable_fixture(&tool, "#!/bin/sh\n[ \"$1 $2 $3\" = \"session delete s1\" ] && touch deleted-$3 && exit 0\necho \"Session not found: $3\" >&2\nexit 1\n");
    let path = std::env::var("PATH").unwrap_or_default();
    std::env::set_var("PATH", format!("{}:{path}", bin.display()));
    let oc = CustomAgent { id: "oc".into(), name: "OpenCode".into(), command: "opencode".into(), args: "acp".into() };
    crate::setup::delete_conversation(&oc, &cwd, "s1").unwrap();
    assert!(work.join("deleted-s1").exists(), "it ran in the project folder");
    assert_eq!(crate::setup::delete_conversation(&oc, &cwd, "s2").unwrap_err(), "Session not found: s2");
    assert!(crate::setup::delete_conversation(&oc, &cwd, "../x").is_err(), "an id is never a path");
    std::env::set_var("PATH", path);
    // Codex: its file, wherever in its folder by date
    let home = temp_dir("own-delete-home");
    let day = home.join(".codex/sessions/2026/11/30");
    std::fs::create_dir_all(&day).unwrap();
    std::fs::write(day.join("rollout-2026-11-30T10-00-00-0199-abcd.jsonl"), "{}").unwrap();
    let old_home = std::env::var_os("HOME");
    std::env::set_var("HOME", &home);
    let codex = CustomAgent { id: "codex".into(), name: "Codex".into(), command: "codex-acp".into(), args: String::new() };
    crate::setup::delete_conversation(&codex, &cwd, "0199-abcd").unwrap();
    assert!(!day.join("rollout-2026-11-30T10-00-00-0199-abcd.jsonl").exists());
    assert!(crate::setup::delete_conversation(&codex, &cwd, "0199-abcd").is_err());
    // a tool with no way to: says so
    let other = CustomAgent { id: "z".into(), name: "Zed".into(), command: "zed-agent".into(), args: String::new() };
    assert_eq!(crate::setup::delete_conversation(&other, &cwd, "s1").unwrap_err(), "Zed can't delete conversations yet.");
    match old_home {
        Some(h) => std::env::set_var("HOME", h),
        None => std::env::remove_var("HOME"),
    }
}

/// When the agent asks you something, it's a question in the chat, and your answer goes
/// back in the agent's own words: Pi's extensions, Claude Code's AskUserQuestion, an ACP form.
#[cfg(unix)]
#[test]
fn agents_questions_are_asked_and_answered_in_the_chat() {
    use crate::config::CustomAgent;
    let _env = isolate_config();
    let work = temp_dir("questions");
    let cwd = work.to_string_lossy().to_string();
    let say = |a: &SharedAgent| {
        wait_until(a, 20, |s| s.items.iter().any(|i| i.role == "assistant")).items.iter().rfind(|i| i.role == "assistant").map(|i| i.text.clone()).unwrap()
    };
    let question = |a: &SharedAgent| wait_until(a, 20, |s| s.items.iter().any(|i| i.role == "question" && i.meta["status"] == "pending")).items.into_iter().rfind(|i| i.role == "question").unwrap();

    // Pi: an extension's choice
    let pi = work.join("fake-pi");
    write_executable_fixture(&pi, r#"#!/usr/bin/env python3
import json, sys
def out(o): sys.stdout.write(json.dumps(o) + "\n"); sys.stdout.flush()
for line in sys.stdin:
    c = json.loads(line)
    if c["type"] == "prompt":
        out({"id": c.get("id"), "type": "response", "command": "prompt", "success": True, "data": {"disposition": "started"}})
        out({"type": "extension_ui_request", "id": "q1", "method": "select", "title": "Deploy where?", "options": ["Staging", "Production"]})
    elif c["type"] == "extension_ui_response":
        out({"type": "message_update", "assistantMessageEvent": {"type": "text_delta", "delta": "deploying to " + c.get("value", "nowhere")}})
        out({"type": "agent_settled"})
"#);
    let a = new_agent(Config { pi_path: pi.to_string_lossy().to_string(), ..Default::default() });
    a.select(Selection { project: cwd.clone(), worktree: cwd.clone(), agent: "pi".into(), ..Default::default() });
    a.send("ship it".into(), vec![]).unwrap();
    let q = question(&a);
    assert_eq!(q.text, "Deploy where?");
    assert_eq!(q.meta["fields"][0]["kind"], "choice");
    assert_eq!(q.meta["fields"][0]["options"][1]["value"], "Production");
    assert!(wait_until(&a, 5, |s| s.busy).items.iter().any(|i| i.role == "question"), "she's waiting for you");
    a.answer_question(q.meta["questionId"].as_str().unwrap(), Some(serde_json::json!({ "answer": "Staging" }))).unwrap();
    assert_eq!(say(&a), "deploying to Staging");
    let s = wait_until(&a, 20, |s| !s.busy);
    let q = s.items.iter().find(|i| i.role == "question").unwrap();
    assert_eq!((q.meta["status"].as_str(), q.meta["answer"].as_str()), (Some("answered"), Some("Staging")));
    a.shutdown();

    // Claude Code: AskUserQuestion, answered with its options (or your own words)
    let claude = work.join("fake-claude");
    write_executable_fixture(&claude, r#"#!/usr/bin/env python3
import json, sys
def out(o): sys.stdout.write(json.dumps(o) + "\n"); sys.stdout.flush()
for line in sys.stdin:
    c = json.loads(line)
    if c["type"] == "user":
        out({"type": "control_request", "request_id": "r1", "request": {"subtype": "can_use_tool", "tool_name": "AskUserQuestion", "input": {"questions": [
            {"question": "Which database?", "header": "Database", "multiSelect": False, "options": [{"label": "Postgres", "description": "Relational"}, {"label": "SQLite", "description": "A file"}]}]}}})
    elif c["type"] == "control_response":
        r = c["response"]["response"]
        out({"type": "stream_event", "event": {"type": "content_block_delta", "delta": {"type": "text_delta", "text": r["behavior"] + ": " + json.dumps(r.get("updatedInput", {}).get("answers"))}}})
        out({"type": "result", "is_error": False})
"#);
    let a = new_agent(Config { claude_path: claude.to_string_lossy().to_string(), ..Default::default() });
    a.select(Selection { project: cwd.clone(), worktree: cwd.clone(), agent: "claude".into(), ..Default::default() });
    a.send("set it up".into(), vec![]).unwrap();
    let q = question(&a);
    assert_eq!(q.text, "Database");
    assert_eq!(q.meta["fields"][0]["key"], "Which database?");
    assert_eq!(q.meta["fields"][0]["other"], true, "your own words are an answer too");
    a.answer_question("r1", Some(serde_json::json!({ "Which database?": "SQLite" }))).unwrap();
    assert_eq!(say(&a), r#"allow: {"Which database?": "SQLite"}"#);
    a.shutdown();

    // an ACP agent's form: a choice, a yes or no and a number, back as the form says
    let acp = custom_agent_script(&work, r#"
import json
def out(o): sys.stdout.write(json.dumps(o) + "\n"); sys.stdout.flush()
for line in sys.stdin:
    m = json.loads(line)
    method, i = m.get("method"), m.get("id")
    if method == "initialize":
        assert m["params"]["clientCapabilities"]["elicitation"]["form"] == {}
        out({"jsonrpc": "2.0", "id": i, "result": {"protocolVersion": 1, "agentCapabilities": {}}})
    elif method == "session/new":
        out({"jsonrpc": "2.0", "id": i, "result": {"sessionId": "s1"}})
    elif method == "session/prompt":
        turn = i
        out({"jsonrpc": "2.0", "id": 70, "method": "elicitation/create", "params": {"sessionId": "s1", "mode": "form", "message": "A few details", "requestedSchema": {"type": "object", "properties": {
            "size": {"type": "string", "title": "Size", "enum": ["small", "large"]}, "tests": {"type": "boolean", "title": "Run tests"}, "count": {"type": "integer", "title": "How many"}}}}})
    elif i == 70:
        out({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "s1", "update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": json.dumps(m["result"], sort_keys=True)}}}})
        out({"jsonrpc": "2.0", "id": turn, "result": {"stopReason": "end_turn"}})
"#);
    let a = new_agent(Config { custom_agents: vec![CustomAgent { id: "f".into(), name: "Form".into(), command: acp, args: String::new() }], ..Default::default() });
    a.select(Selection { project: cwd.clone(), worktree: cwd.clone(), agent: "custom:f".into(), ..Default::default() });
    a.send("go".into(), vec![]).unwrap();
    let q = question(&a);
    let kinds: Vec<&str> = q.meta["fields"].as_array().unwrap().iter().map(|f| f["kind"].as_str().unwrap()).collect();
    assert_eq!(kinds, ["choice", "yesno", "number"]);
    assert_eq!(q.meta["message"], "A few details");
    a.answer_question(q.meta["questionId"].as_str().unwrap(), Some(serde_json::json!({ "size": "large", "tests": true, "count": "3" }))).unwrap();
    assert_eq!(say(&a), r#"{"action": "accept", "content": {"count": 3.0, "size": "large", "tests": true}}"#);
    a.shutdown();
}

/// While the agent works you can still send: Pi takes it at once (steer); an ACP agent gets
/// it when its reply is done. Pictures and files go the way each agent takes them.
#[cfg(unix)]
#[test]
fn messages_while_it_works_and_what_you_attach() {
    use crate::agent::Attachment;
    use crate::config::CustomAgent;
    let _env = isolate_config();
    let work = temp_dir("while-busy");
    let cwd = work.to_string_lossy().to_string();
    let picture = work.join("shot.png");
    std::fs::write(&picture, b"\x89PNG fake").unwrap();
    let notes = work.join("notes.txt");
    std::fs::write(&notes, "hello").unwrap();
    let files = || vec![
        Attachment { name: "shot.png".into(), path: picture.display().to_string(), ..Default::default() },
        Attachment { name: "notes.txt".into(), path: notes.display().to_string(), ..Default::default() },
    ];
    let replies = |a: &SharedAgent, n: usize| wait_until(a, 20, |s| !s.busy && s.items.iter().filter(|i| i.role == "assistant").count() >= n).items.into_iter().filter(|i| i.role == "assistant").map(|i| i.text).collect::<Vec<_>>();

    // Pi: the second message steers the first; the picture goes as an image, the file as its path
    let pi = work.join("fake-pi");
    write_executable_fixture(&pi, r#"#!/usr/bin/env python3
import json, sys
def out(o): sys.stdout.write(json.dumps(o) + "\n"); sys.stdout.flush()
for line in sys.stdin:
    c = json.loads(line)
    if c["type"] != "prompt": continue
    out({"id": c.get("id"), "type": "response", "command": "prompt", "success": True, "data": {"disposition": "queued" if c.get("streamingBehavior") else "started"}})
    if c.get("streamingBehavior") == "steer":
        out({"type": "message_update", "assistantMessageEvent": {"type": "text_start"}})
        out({"type": "message_update", "assistantMessageEvent": {"type": "text_delta", "delta": "steered by " + c["message"]}})
        out({"type": "agent_settled"})
    else:
        out({"type": "message_update", "assistantMessageEvent": {"type": "text_delta", "delta": "%d image(s); %s" % (len(c.get("images", [])), c["message"].replace("\n", " | "))}})
"#);
    let a = new_agent(Config { pi_path: pi.to_string_lossy().to_string(), ..Default::default() });
    a.select(Selection { project: cwd.clone(), worktree: cwd.clone(), agent: "pi".into(), ..Default::default() });
    a.send("look".into(), files()).unwrap();
    wait_until(&a, 20, |s| s.busy && s.items.iter().any(|i| i.role == "assistant"));
    a.send("smaller please".into(), vec![]).unwrap();
    let r = replies(&a, 2);
    assert_eq!(r[0], format!("1 image(s); look |  | Attached: | {}", notes.display()));
    assert_eq!(r[1], "steered by smaller please");
    let s = a.snapshot();
    assert_eq!(s.items.iter().find(|i| i.role == "user").unwrap().meta["files"], serde_json::json!(["shot.png", "notes.txt"]));
    a.shutdown();

    // an ACP agent: what you send meanwhile waits (and says so), then goes when it's done
    let acp = custom_agent_script(&work, r#"
import json, time
def out(o): sys.stdout.write(json.dumps(o) + "\n"); sys.stdout.flush()
for line in sys.stdin:
    m = json.loads(line)
    method, i, p = m.get("method"), m.get("id"), m.get("params", {})
    if method == "initialize":
        out({"jsonrpc": "2.0", "id": i, "result": {"protocolVersion": 1, "agentCapabilities": {"promptCapabilities": {"image": True}}}})
    elif method == "session/new":
        out({"jsonrpc": "2.0", "id": i, "result": {"sessionId": "s1"}})
    elif method == "session/prompt":
        time.sleep(0.6)
        kinds = "+".join(b["type"] for b in p["prompt"])
        text = " ".join(b.get("text", b.get("uri", "")) for b in p["prompt"] if b["type"] != "image")
        out({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "s1", "update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": kinds + ": " + text}}}})
        out({"jsonrpc": "2.0", "id": i, "result": {"stopReason": "end_turn"}})
"#);
    let a = new_agent(Config { custom_agents: vec![CustomAgent { id: "q".into(), name: "Queue".into(), command: acp, args: String::new() }], ..Default::default() });
    a.select(Selection { project: cwd.clone(), worktree: cwd.clone(), agent: "custom:q".into(), ..Default::default() });
    a.send("first".into(), files()).unwrap();
    wait_until(&a, 20, |s| s.busy);
    a.send("second".into(), vec![]).unwrap();
    let s = a.snapshot();
    assert_eq!(s.items.iter().rfind(|i| i.role == "user").unwrap().meta["queued"], true, "it says it's waiting");
    let r = replies(&a, 2);
    assert_eq!(r[0], format!("text+image+resource_link: first file://{}", notes.display()));
    assert_eq!(r[1], "text: second");
    assert!(a.snapshot().items.iter().all(|i| i.meta.get("queued").is_none()), "and then that it went");
    a.shutdown();
}

/// Open chats carry on side by side: one keeps working (and keeps what you sent it
/// meanwhile) while you talk in another, and Stop or an answer only reaches its own chat.
#[cfg(unix)]
#[test]
fn open_chats_carry_on_side_by_side() {
    use crate::config::CustomAgent;
    let _env = isolate_config();
    let work = temp_dir("side-by-side");
    let cwd = work.to_string_lossy().to_string();
    // each run is its own session; "slow" takes a while, "ask" asks first (always as
    // request 7, so both chats have a request with the same id)
    let script = custom_agent_script(&work, r#"
import json
def out(o): sys.stdout.write(json.dumps(o) + "\n"); sys.stdout.flush()
session = "s%d" % os.getpid()
def say(text, i, stop="end_turn"):
    if text:
        out({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": session, "update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": text}}}})
    out({"jsonrpc": "2.0", "id": i, "result": {"stopReason": stop}})
lines = iter(sys.stdin)
for line in lines:
    m = json.loads(line)
    method, i, p = m.get("method"), m.get("id"), m.get("params", {})
    if method == "initialize":
        out({"jsonrpc": "2.0", "id": i, "result": {"protocolVersion": 1, "agentCapabilities": {}}})
    elif method == "session/new":
        out({"jsonrpc": "2.0", "id": i, "result": {"sessionId": session}})
    elif method == "session/prompt":
        text = p["prompt"][0]["text"]
        if text.startswith("slow"):
            time.sleep(2)
        if text.startswith("ask"):
            out({"jsonrpc": "2.0", "id": 7, "method": "session/request_permission", "params": {"sessionId": session, "toolCall": {"title": "Edit " + text}, "options": [{"optionId": "y", "kind": "allow_once"}, {"optionId": "n", "kind": "reject_once"}]}})
            for line in lines:
                r = json.loads(line)
                if r.get("id") == 7 and "method" not in r:
                    o = r["result"]["outcome"]
                    if o["outcome"] == "cancelled":
                        say("", i, "cancelled")
                    else:
                        say(("allowed " if o["optionId"] == "y" else "denied ") + text, i)
                    break
        else:
            say("done: " + text, i)
"#);
    let a = new_agent(Config { custom_agents: vec![CustomAgent { id: "q".into(), name: "Side".into(), command: script, args: String::new() }], ..Default::default() });
    let here = Selection { project: cwd.clone(), worktree: cwd.clone(), agent: "custom:q".into(), ..Default::default() };
    let said = |s: &Snapshot| s.items.iter().filter(|i| i.role == "assistant").map(|i| i.text.clone()).collect::<Vec<_>>();
    let pending = |s: &Snapshot| s.items.iter().filter(|i| i.role == "permission" && i.meta["status"] == "pending").map(|i| i.meta["requestId"].as_str().unwrap_or("").to_string()).collect::<Vec<_>>();
    let working = |s: &Snapshot, chat: u64| s.chats.iter().any(|c| c.id == chat && c.busy);

    // A: a slow reply, and a message sent while it works (Luna holds it)
    let first = a.select(here.clone());
    assert!(first.chats.is_empty(), "a blank new chat isn't listed");
    let chat_a = first.chat;
    a.send("slow one".into(), vec![]).unwrap();
    assert!(a.snapshot().chats.iter().any(|c| c.id == chat_a), "the first send lists the chat");
    wait_until(&a, 20, |s| !s.selection.conversation.is_empty());
    assert_eq!(crate::config::load().open_chats.len(), 1, "the provider session is saved even before the reply");
    a.send("after".into(), vec![]).unwrap();
    assert_eq!(a.snapshot().items.iter().rfind(|i| i.role == "user").unwrap().meta["queued"], true);

    // B: a new conversation while A works; B is answered first, and A carries on
    let b = a.select(here.clone());
    let chat_b = b.chat;
    assert_ne!(chat_b, chat_a);
    assert!(b.items.is_empty());
    assert!(working(&b, chat_a), "A carries on in the background");
    a.send("quick".into(), vec![]).unwrap();
    let s = wait_until(&a, 20, |s| !s.busy && !said(s).is_empty());
    assert_eq!(said(&s), ["done: quick"]);
    assert!(working(&s, chat_a), "B was answered while A still worked");

    // back to A: its reply, and then the one it held, each in A only
    wait_until(&a, 20, |s| s.chats.iter().any(|c| c.id == chat_a && !c.busy && c.unread));
    let back = a.show_chat(chat_a).unwrap();
    assert_eq!(back.chat, chat_a);
    assert_eq!(said(&back), ["done: slow one", "done: after"]);
    assert!(back.items.iter().all(|i| i.text != "quick" && i.meta.get("queued").is_none()));
    assert_eq!(back.chats.len(), 2, "B stays open: you said something in it");

    // an approval in each, with the same request id: an answer goes to its own chat
    a.send("ask a".into(), vec![]).unwrap();
    wait_until(&a, 20, |s| !pending(s).is_empty());
    a.show_chat(chat_b).unwrap();
    a.send("ask b".into(), vec![]).unwrap();
    let s = wait_until(&a, 20, |s| !pending(s).is_empty());
    assert_eq!(pending(&s), ["7"]);
    a.answer_permission_in(Some(chat_b), "7", "deny").unwrap();
    let s = wait_until(&a, 20, |s| !s.busy);
    assert_eq!(said(&s).last().unwrap(), "denied ask b");
    let s = a.snapshot();
    assert!(working(&s, chat_a) && s.chats.iter().any(|c| c.id == chat_a && c.waiting_for_you), "A still waits for you");

    // Stop in B leaves A's approval waiting
    a.send("ask again".into(), vec![]).unwrap();
    wait_until(&a, 20, |s| !pending(s).is_empty());
    a.interrupt_in(Some(chat_b));
    let s = wait_until(&a, 20, |s| !s.busy);
    assert!(s.items.iter().any(|i| i.text == "Stopped."));
    let s = a.show_chat(chat_a).unwrap();
    assert_eq!(pending(&s), ["7"], "Stop in B left A as it was");
    a.answer_permission_in(Some(chat_a), "7", "allow").unwrap();
    let s = wait_until(&a, 20, |s| !s.busy);
    assert_eq!(said(&s).last().unwrap(), "allowed ask a");

    // Removing the current chat makes way for a new conversation without stopping B.
    a.send_in(Some(chat_b), "ask b again".into(), vec![]).unwrap();
    let shown = a.show_chat(chat_b).unwrap();
    assert_eq!(shown.chat, chat_b);
    wait_until(&a, 20, |s| !pending(s).is_empty());
    let removed = a.unlist_chat(chat_b);
    assert_ne!(removed.chat, chat_b);
    assert_eq!(removed.chats.iter().map(|c| c.id).collect::<Vec<_>>(), [chat_a]);
    assert_eq!(removed.selection, here);
    assert!(removed.items.is_empty() && !removed.busy);
    assert_eq!(a.snapshot().chat, removed.chat, "the new conversation stays selected");
    let saved = crate::config::load();
    assert_eq!(saved.last, here, "restart also starts in the new conversation");
    assert_eq!(saved.open_chats.len(), 1);

    a.answer_permission_in(Some(chat_b), "7", "allow").unwrap();
    let s = wait_until(&a, 20, |s| !s.any_working);
    assert_eq!(s.chat, removed.chat, "B's reply does not change the selected chat");
    assert!(s.items.is_empty());
    assert!(s.chats.iter().all(|c| c.id != chat_b));
    let b = a.select(shown.selection);
    assert_eq!(b.chat, chat_b, "B can still be opened explicitly");
    assert_eq!(said(&b).last().unwrap(), "allowed ask b again");
    a.shutdown();
}

/// One title search across Pi, Claude Code and agents added through ACP.
#[cfg(unix)]
#[test]
fn search_finds_conversations_everywhere() {
    use crate::config::CustomAgent;
    let _env = env_lock();
    let pi_root = temp_dir("search-pi");
    let claude_root = temp_dir("search-claude");
    std::env::set_var("PI_CODING_AGENT_SESSION_DIR", &pi_root);
    std::env::set_var("CLAUDE_CONFIG_DIR", &claude_root);
    let pi_dir = pi_root.join(sessions::pi_folder_name("/work/notes"));
    std::fs::create_dir_all(&pi_dir).unwrap();
    std::fs::write(pi_dir.join("2026-11-28T10-00-00-000Z_a.jsonl"), [
        r#"{"type":"session","version":3,"id":"a","cwd":"/work/notes"}"#,
        r#"{"type":"message","id":"m1","message":{"role":"user","content":"Tidy my notes"}}"#,
        r#"{"type":"message","id":"m2","message":{"role":"assistant","content":[{"type":"text","text":"I moved the recipes into a Kitchen folder and renamed the rest by date."}]}}"#,
    ].join("\n")).unwrap();
    let claude_dir = claude_root.join("projects").join(sessions::claude_folder_name("/work/shop"));
    std::fs::create_dir_all(&claude_dir).unwrap();
    std::fs::write(claude_dir.join("c-1.jsonl"), [
        r#"{"type":"user","cwd":"/work/shop","message":{"role":"user","content":"Fix the checkout total"}}"#,
        r#"{"type":"assistant","cwd":"/work/shop","message":{"role":"assistant","content":[{"type":"text","text":"The total forgot the shipping fee; fixed in cart.rs."}]}}"#,
    ].join("\n")).unwrap();
    let f = sessions::search_titles("NOTES tidy");
    assert_eq!(f.len(), 1);
    assert_eq!((f[0].agent.as_str(), f[0].cwd.as_str(), f[0].title.as_str()), ("pi", "/work/notes", "Tidy my notes"));
    let f = sessions::search_titles("checkout");
    assert_eq!((f[0].agent.as_str(), f[0].id.as_str(), f[0].cwd.as_str()), ("claude", "c-1", "/work/shop"));
    assert!(sessions::search_titles("recipes").is_empty());
    assert!(sessions::search_titles("shipping").is_empty());
    assert!(sessions::search_titles("checkout shipping").is_empty(), "every word must be in the title");
    // an agent you added: its own list, from every folder
    let work = temp_dir("search-acp");
    let script = custom_agent_script(&work, r#"
import json
def out(o): sys.stdout.write(json.dumps(o) + "\n"); sys.stdout.flush()
for line in sys.stdin:
    m = json.loads(line)
    if m.get("method") == "initialize":
        out({"jsonrpc": "2.0", "id": m["id"], "result": {"protocolVersion": 1, "agentCapabilities": {"sessionCapabilities": {"list": {}}}}})
    elif m.get("method") == "session/list":
        assert "cwd" not in m["params"]
        out({"jsonrpc": "2.0", "id": m["id"], "result": {"sessions": [{"sessionId": "g1", "cwd": "/work/api", "title": "Rate limits for the API", "updatedAt": "2026-11-29T09:00:00Z"}]}})
"#);
    let list = crate::agent::acp_list_everywhere(&CustomAgent { id: "g".into(), name: "Gem".into(), command: script, args: String::new() }).unwrap();
    assert_eq!((list[0]["sessionId"].as_str(), list[0]["cwd"].as_str()), (Some("g1"), Some("/work/api")));
    std::env::remove_var("PI_CODING_AGENT_SESSION_DIR");
    std::env::remove_var("CLAUDE_CONFIG_DIR");
}

#[test]
fn a_newer_release_is_only_a_higher_version() {
    use crate::updates::is_newer;
    assert!(is_newer("0.2.0", "0.1.0"));
    assert!(is_newer("v1.0", "0.9.9"));
    assert!(is_newer("0.1.10", "0.1.9"));
    assert!(!is_newer("0.1.0", "0.1.0"));
    assert!(!is_newer("v0.1.0-beta", "0.1.0"));
    assert!(!is_newer("0.0.9", "0.1.0"));
    // not a version at all: never offered
    assert!(!is_newer("latest", "0.1.0"));
    assert!(!is_newer("1.2.3.4", "0.1.0"));
}

#[test]
fn widget_reply_badges_are_keyed_by_owner_and_only_for_reachable_unread_replies() {
    let _config = isolate_config();
    let root = crate::widget_workspace::root();
    let a = "w-000000000000000000000031";
    let b = "w-000000000000000000000032";
    let chat = |path: &std::path::Path, unread, available| serde_json::json!({
        "unread": unread, "replyAvailable": available,
        "selection": { "worktree": path },
    });
    let chats = [
        chat(&root.join(a), true, true),
        chat(&root.join(a), true, true), // two replies, one dot
        chat(&root.join(b), false, true),
        chat(&root.join(b), true, false), // archived or deleted
        chat(std::path::Path::new("main"), true, true),
    ];
    assert_eq!(crate::widget_reply_scopes(&chats), std::collections::HashSet::from([a.to_string()]));
    assert!(crate::widget_reply_scopes(&chats[2..]).is_empty(), "reading A clears only its dot");
}

/// A reply left unread before quitting: what Luna herself is told at start-up (her Chat
/// bubble's dot) says so, from the restored open chats alone.
#[test]
fn unread_reply_from_the_last_run_reaches_luna_at_start() {
    let chat = |conversation: &str, unread| crate::config::SavedOpenChat {
        selection: Selection { project: "p".into(), worktree: "w".into(), agent: "pi".into(), conversation: conversation.into() },
        title: conversation.into(),
        unread,
    };
    let start = |open_chats| {
        let a = new_agent(Config { open_chats, ..Config::default() });
        let state = serde_json::json!({ "kind": "reset", "snapshot": a.snapshot() });
        crate::luna_view(&state)["snapshot"]["unread"].clone()
    };
    assert_eq!(start(vec![chat("read", false), chat("unread", true)]), true);
    assert_eq!(start(vec![chat("read", false)]), false);
}
