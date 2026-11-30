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

/// Tests that point environment variables somewhere take turns: the variables are shared by
/// the whole test run, so two at once would read each other's folders.
pub fn env_lock() -> std::sync::MutexGuard<'static, ()> {
    static L: std::sync::Mutex<()> = std::sync::Mutex::new(());
    L.lock().unwrap_or_else(|e| e.into_inner())
}

/// Keep Luna's own config out of the real user folder (held until the test ends).
fn isolate_config() -> std::sync::MutexGuard<'static, ()> {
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
fn reads_orca_project_list_from_sqlite() {
    let root = temp_dir("orca");
    let _env = env_lock();
    std::env::set_var("XDG_CONFIG_HOME", &root);
    let orca = root.join("orca");
    let prof = orca.join("profiles").join("p1");
    std::fs::create_dir_all(&prof).unwrap();
    std::fs::write(orca.join("orca-profile-index.json"), r#"{"schemaVersion":1,"activeProfileId":"p1","profiles":[]}"#).unwrap();
    let real = temp_dir("orca-proj");
    let repos = serde_json::json!([
        { "id": "a", "path": real.to_string_lossy(), "displayName": "Second Brain", "kind": "git" },
        { "id": "b", "path": "/does/not/exist", "displayName": "Gone" },
        { "id": "c", "path": real.to_string_lossy(), "displayName": "Remote", "connectionId": "ssh-1" }
    ]);
    let conn = rusqlite::Connection::open(prof.join("profile-state.db")).unwrap();
    conn.execute_batch(
        "PRAGMA journal_mode=WAL; CREATE TABLE profile_state_documents (domain TEXT PRIMARY KEY NOT NULL, payload TEXT NOT NULL, domain_version INTEGER NOT NULL, revision INTEGER NOT NULL, updated_at INTEGER NOT NULL, content_hash TEXT NOT NULL);",
    )
    .unwrap();
    conn.execute(
        "INSERT INTO profile_state_documents VALUES ('repos', ?1, 1, 1, 0, 'x')",
        [repos.to_string()],
    )
    .unwrap();
    // Keep the connection open (like a running Orca) while we read.
    let list = projects::list_projects(&[]);
    assert_eq!(list.projects.len(), 1, "{:?}", list);
    assert_eq!(list.projects[0].name, "Second Brain");
    assert_eq!(list.projects[0].source, "orca");
    drop(conn);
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
    a.send("Use the Bash tool to run exactly this command: echo luna-ok > out.txt   Then reply with only the word DONE.".into())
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
    a.send("What single word did you reply with in your previous message? Answer with just that word.".into()).unwrap();
    let s = wait_until(&a, 120, |s| !s.busy);
    let last = s.items.iter().rev().find(|i| i.role == "assistant").unwrap();
    assert!(last.text.contains("DONE"), "resume lost context: {:#?}", s.items);
    assert_eq!(s.selection.conversation, session_id, "resume should keep the same session");

    // 4. Denying works too.
    a.send("Use the Bash tool to run: echo second > second.txt".into()).unwrap();
    let s = wait_until(&a, 120, |s| s.items.iter().any(|i| i.role == "permission" && i.meta["status"] == "pending") || !s.busy);
    if let Some(p) = s.items.iter().find(|i| i.role == "permission" && i.meta["status"] == "pending") {
        a.answer_permission(p.meta["requestId"].as_str().unwrap(), "deny").unwrap();
    }
    wait_until(&a, 120, |s| !s.busy);
    assert!(!work.join("second.txt").exists());

    // 5. Stop button interrupts a long reply.
    a.send("Count slowly from 1 to 300, one number per line.".into()).unwrap();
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
    a.send("Say hello".into()).unwrap();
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
    use std::os::unix::fs::PermissionsExt;
    let _env = isolate_config();
    let work = temp_dir("fakepi-work");
    let cwd = work.to_string_lossy().to_string();
    let script = work.join("fake-pi");
    std::fs::write(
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
    )
    .unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    let cfg = Config { pi_path: script.to_string_lossy().to_string(), ..Default::default() };
    let a = new_agent(cfg);
    a.select(Selection { project: cwd.clone(), worktree: cwd.clone(), agent: "pi".into(), ..Default::default() });
    a.send("hi".into()).unwrap();
    let s = wait_until(&a, 20, |s| !s.busy);
    let texts: Vec<(&str, &str)> = s.items.iter().map(|i| (i.role.as_str(), i.text.as_str())).collect();
    assert!(texts.contains(&("assistant", "Hello there")), "{texts:?}");
    assert!(texts.contains(&("tool", "bash · ls -la")), "{texts:?}");
    let tool = s.items.iter().find(|i| i.role == "tool").unwrap();
    assert_eq!(tool.meta["failed"], true);
    assert_eq!(s.selection.conversation, "/tmp/fake-session.jsonl");
    // Second message on the same process works.
    a.send("again".into()).unwrap();
    let s = wait_until(&a, 20, |s| !s.busy);
    assert_eq!(s.items.iter().filter(|i| i.role == "assistant").count(), 2);
    a.shutdown();
}

#[test]
fn pi_skills_are_listed_and_run_like_in_orca() {
    use std::os::unix::fs::PermissionsExt;
    let _env = isolate_config();
    let work = temp_dir("fakepi-skills");
    let cwd = work.to_string_lossy().to_string();
    let script = work.join("fake-pi");
    std::fs::write(
        &script,
        r#"#!/usr/bin/env python3
import json, sys
def out(o):
    sys.stdout.write(json.dumps(o) + "\n"); sys.stdout.flush()
for line in sys.stdin:
    c = json.loads(line)
    if c["type"] == "get_commands":
        out({"id": c.get("id"), "type": "response", "command": "get_commands", "success": True, "data": {"commands": [
            {"name": "skill:review", "description": "Review the changes", "source": "skill", "location": "user"},
            {"name": "standup", "description": "Write my standup", "source": "prompt", "location": "project"}]}})
    elif c["type"] == "prompt":
        out({"id": c.get("id"), "type": "response", "command": "prompt", "success": True, "data": {"disposition": "started"}})
        out({"type": "message_update", "usage": {}, "assistantMessageEvent": {"type": "text_start", "contentIndex": 0}})
        # echo what Pi was given, so the test can see the skill command arrived intact
        out({"type": "message_update", "usage": {}, "assistantMessageEvent": {"type": "text_delta", "contentIndex": 0, "delta": "got: " + c["message"]}})
        out({"type": "agent_settled", "aborted": False})
"#,
    )
    .unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    let cfg = Config { pi_path: script.to_string_lossy().to_string(), ..Default::default() };
    let a = new_agent(cfg);
    a.select(Selection { project: cwd.clone(), worktree: cwd.clone(), agent: "pi".into(), ..Default::default() });
    // the "/" list comes from Pi itself (it starts Pi if needed)
    let cmds = a.commands().unwrap();
    let names: Vec<&str> = cmds.iter().filter_map(|c| c["name"].as_str()).collect();
    assert_eq!(names, vec!["skill:review", "standup"]);
    // and a skill command goes to Pi exactly as typed, for Pi to expand (as in Orca)
    a.send("/skill:review the auth module".into()).unwrap();
    let s = wait_until(&a, 20, |s| !s.busy);
    assert!(s.items.iter().any(|i| i.role == "assistant" && i.text == "got: /skill:review the auth module"), "{:?}", s.items);
    a.shutdown();
}

#[test]
fn claude_skills_and_commands_are_found() {
    let home = temp_dir("claude-home");
    let proj = temp_dir("claude-proj");
    std::fs::create_dir_all(home.join(".claude/skills/pdf")).unwrap();
    std::fs::write(home.join(".claude/skills/pdf/SKILL.md"), "---\nname: pdf\ndescription: Work with PDFs\n---\n# PDF").unwrap();
    std::fs::create_dir_all(proj.join(".claude/commands/frontend")).unwrap();
    std::fs::write(proj.join(".claude/commands/frontend/test.md"), "Run the frontend tests").unwrap();
    let list = crate::agent::claude_commands(&proj, Some(&home));
    let got: Vec<(String, String)> = list.iter().map(|c| (c["name"].as_str().unwrap().to_string(), c["description"].as_str().unwrap().to_string())).collect();
    assert!(got.contains(&("pdf".into(), "Work with PDFs".into())), "{got:?}");
    assert!(got.contains(&("frontend:test".into(), "Run the frontend tests".into())), "{got:?}");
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
    std::env::remove_var("PI_CODING_AGENT_SESSION_DIR");
}

/// Even if Luna itself was started from an Orca terminal, the agents it starts must
/// not carry that terminal's ORCA_* identity (Orca's hooks would report them as that tab).
#[cfg(unix)]
#[test]
fn agents_do_not_inherit_orca_identity() {
    use std::os::unix::fs::PermissionsExt;
    let _env = isolate_config();
    let work = temp_dir("env-work");
    let cwd = work.to_string_lossy().to_string();
    let script = work.join("fake-pi");
    std::fs::write(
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
    )
    .unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    std::env::set_var("ORCA_PANE_KEY", "tab-123");
    std::env::set_var("ORCA_AGENT_HOOK_PORT", "4567");
    let a = new_agent(Config { pi_path: script.to_string_lossy().to_string(), ..Default::default() });
    a.select(Selection { project: cwd.clone(), worktree: cwd.clone(), agent: "pi".into(), ..Default::default() });
    a.send("hi".into()).unwrap();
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
    use std::os::unix::fs::PermissionsExt;
    use std::sync::{Arc, Mutex, OnceLock};
    let _env = isolate_config();
    let work = temp_dir("voice-work");
    let cwd = work.to_string_lossy().to_string();
    let script = work.join("fake-pi");
    std::fs::write(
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
    )
    .unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();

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
    a.send("hi".into()).unwrap();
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
    use std::os::unix::fs::PermissionsExt;
    let p = dir.join("agent-cli");
    std::fs::write(&p, format!("#!/usr/bin/env python3\nimport sys, time, os\n{body}\n")).unwrap();
    std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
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
    a.send("hello there".into()).unwrap();
    let s = wait_until(&a, 20, |s| !s.busy);
    let reply = s.items.iter().find(|i| i.role == "assistant").map(|i| i.text.clone()).unwrap_or_default();
    assert_eq!(reply, format!("thinking about: hello there\ncwd={}", work.file_name().unwrap().to_string_lossy()), "{:#?}", s.items);
    assert!(!s.items.iter().any(|i| i.role == "error"));
    // a second message works too (a fresh run)
    a.send("again".into()).unwrap();
    let s = wait_until(&a, 20, |s| !s.busy);
    assert_eq!(s.items.iter().filter(|i| i.role == "assistant").count(), 2);
}

/// No {prompt} in the arguments: the message is typed into the agent.
#[cfg(unix)]
#[test]
fn custom_agent_reads_prompt_from_input() {
    use crate::config::CustomAgent;
    let _env = isolate_config();
    let work = temp_dir("custom-stdin");
    let cwd = work.to_string_lossy().to_string();
    let cmd = custom_agent_script(&work, r#"print("you said: " + sys.stdin.read().strip())"#);
    let cfg = Config {
        custom_agents: vec![CustomAgent { id: "y".into(), name: "Stdin CLI".into(), command: cmd, args: "".into() }],
        ..Default::default()
    };
    let a = new_agent(cfg);
    a.select(Selection { project: cwd.clone(), worktree: cwd, agent: "custom:y".into(), ..Default::default() });
    a.send("purr".into()).unwrap();
    let s = wait_until(&a, 20, |s| !s.busy);
    assert_eq!(s.items.iter().find(|i| i.role == "assistant").map(|i| i.text.as_str()), Some("you said: purr"));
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
    a.send("hi".into()).unwrap();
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
fn pi_lists_its_models_and_switches_on_the_spot() {
    let _cfg = isolate_config();
    let dir = temp_dir("pi-models");
    let cfg = Config { last: Selection { project: dir.display().to_string(), worktree: dir.display().to_string(), agent: "pi".into(), conversation: String::new() }, ..Config::default() };
    let a = new_agent(cfg);
    let list = a.models().expect("Pi lists its models");
    let models = list["models"].as_array().unwrap();
    assert!(!models.is_empty());
    assert!(models[0]["id"].as_str().unwrap().contains('/'), "provider/model ids");
    // another model than the one it's on
    let current = list["current"].as_str().unwrap().to_string();
    let other = models.iter().map(|m| m["id"].as_str().unwrap().to_string()).find(|id| *id != current).unwrap();
    a.set_model(&other).unwrap();
    let s = wait_until(&a, 15, |s| s.items.iter().any(|i| i.role == "info" && i.text.contains("from now on")));
    eprintln!("{:?}", s.items.last().map(|i| &i.text));
    assert_eq!(lock(&a.inner).cfg.pi_model, other);
    assert_eq!(a.models().unwrap()["current"], other.as_str());
    // a model Pi doesn't have: it says why, and keeps the one it had
    a.set_model("nowhere/not-a-model").unwrap();
    wait_until(&a, 15, |s| s.items.iter().any(|i| i.role == "error"));
    assert_eq!(lock(&a.inner).cfg.pi_model, other);
    a.shutdown();
}

#[test]
#[ignore]
fn pi_starts_on_the_model_you_chose() {
    let _cfg = isolate_config();
    let dir = temp_dir("pi-model-start");
    let first = {
        let cfg = Config { last: Selection { project: dir.display().to_string(), worktree: dir.display().to_string(), agent: "pi".into(), conversation: String::new() }, ..Config::default() };
        let a = new_agent(cfg);
        let l = a.models().unwrap();
        let id = l["models"].as_array().unwrap().iter().map(|m| m["id"].as_str().unwrap().to_string()).find(|id| *id != l["current"]).unwrap();
        a.shutdown();
        id
    };
    let cfg = Config { pi_model: first.clone(), last: Selection { project: dir.display().to_string(), worktree: dir.display().to_string(), agent: "pi".into(), conversation: String::new() }, ..Config::default() };
    let a = new_agent(cfg);
    let l = a.models().unwrap();
    // Pi reports the model it started on
    std::thread::sleep(Duration::from_millis(800));
    assert_eq!(a.models().unwrap()["current"], first.as_str(), "{l}");
    a.shutdown();
}
