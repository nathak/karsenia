//! A chat that runs on `codex`, from the registry down to the program: made in a Codex account, one program per turn (the first turn, then
//! a resume of the conversation it named), what it prints shown as a Claude chat's log, a turn that fails or is ended, what a Codex chat
//! refuses, a restart of the app, and, above all, that `claude` is never started for it. The programs are shell scripts: a stand-in
//! `codex app-server` that records what it was given, and a `claude` that leaves a canary file if anything ever runs it. One test (it sets the
//! variable that names the program).
#![cfg(unix)]
mod support;

use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::time::Duration;

use serde_json::Value;
use tenrec::accounts::AccountKind;
use tenrec::codex::engine::Sandbox;
use tenrec::server::{start, Config};
use tenrec::session::{Envelope, SessionHandle};
use support::fake_codex::{install, Files, OK_INIT, THREAD};

fn script(path: &Path, body: &str) {
    std::fs::write(path, format!("#!/bin/sh\n{body}\n")).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

async fn idle(rx: &mut tokio::sync::broadcast::Receiver<Envelope>) -> Vec<Envelope> {
    let mut seen = Vec::new();
    loop {
        let got = tokio::time::timeout(Duration::from_secs(20), rx.recv()).await.expect("timed out").unwrap();
        let done = got.kind == "state" && got.data["state"] == "idle";
        seen.push(got);
        if done {
            return seen;
        }
    }
}

fn results(seen: &[Envelope]) -> Vec<(String, bool, String)> {
    seen.iter().filter(|e| e.kind == "claude" && e.data["type"] == "result").map(|e| (e.data["subtype"].as_str().unwrap_or("").to_owned(), e.data["is_error"] == true, e.data["result"].as_str().unwrap_or("").to_owned())).collect()
}

/// The conversation a request of the program's start named (`thread/start` names none) and the sandbox it was given, in the order the
/// programs were started.
fn starts(files: &Files) -> Vec<(String, Option<String>, String)> {
    files
        .requests()
        .iter()
        .filter(|r| r["method"] == "thread/start" || r["method"] == "thread/resume")
        .map(|r| (r["method"].as_str().unwrap().to_owned(), r["params"]["threadId"].as_str().map(str::to_owned), r["params"]["sandbox"].as_str().unwrap_or("").to_owned()))
        .collect()
}

#[tokio::test]
async fn a_codex_chat_runs_on_codex_alone_and_never_starts_claude() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let canary = root.join("claude-was-started");
    // The stand-in `codex app-server` (see support/fake_codex.rs): logs its arguments, its account folder and its folder, and plays what
    // the message asks for (a failure, a long wait, a slow exit) or a normal turn that names the conversation.
    let files = Files::in_dir(&root);
    install(&root.join("codex"), &files, Some(OK_INIT));
    script(&root.join("claude"), &format!("echo started >> '{}'\nexit 1", canary.display()));
    // SAFETY: the only test of this file, and nothing else is running yet.
    unsafe {
        std::env::set_var("TENREC_CODEX", root.join("codex"));
        std::env::set_var("TENREC_CLAUDE", root.join("claude"));
    }
    let project = root.join("p");
    std::fs::create_dir_all(&project).unwrap();
    let config = || Config { port: 0, data_dir: root.join("data"), bin: Some(root.join("claude").display().to_string()), mcp_bin: None, extract: Default::default(), propose: Default::default(), sched: Default::default() };
    let server = start(config()).await.unwrap();
    let registry = &server.registry;
    let claude_account = registry.add_account("Work", AccountKind::Claude).unwrap();
    let account = registry.add_account("Codex Work", AccountKind::Codex).unwrap();
    let project_text = project.to_str().unwrap();

    // What cannot be made.
    assert!(registry.create_codex(project_text, claude_account.id.as_str(), Sandbox::ReadOnly, None, false).is_err(), "a Claude account takes no Codex chat");
    assert!(registry.create_codex(project_text, "nope", Sandbox::ReadOnly, None, false).is_err());
    assert!(registry.create_codex("relative/path", account.id.as_str(), Sandbox::ReadOnly, None, false).is_err());
    assert!(registry.create_codex("/", account.id.as_str(), Sandbox::ReadOnly, None, false).is_err());

    // A Codex chat: no realm, a read-only sandbox, nothing of Claude's in its file.
    let chat: SessionHandle = registry.create_codex(project_text, account.id.as_str(), Sandbox::ReadOnly, None, false).unwrap();
    let (_, mut rx) = chat.subscribe(0).await.unwrap();
    let meta_file = root.join("data").join(format!("{}.meta.json", chat.sid));
    let meta: Value = serde_json::from_str(&std::fs::read_to_string(&meta_file).unwrap()).unwrap();
    assert_eq!(meta["engine"], serde_json::json!({"program": "codex", "sandbox": "read-only"}));
    assert!(meta.get("claude_session_id").is_none_or(Value::is_null) && meta.get("permission_mode").is_none() && meta.get("model").is_none_or(Value::is_null));

    // The first turn: the arguments name nothing of the chat; the thread is started with its sandbox and the message goes in the turn request.
    chat.send("hello there".into(), vec![]).await.unwrap();
    let seen = idle(&mut rx).await;
    assert_eq!(results(&seen), [("success".to_owned(), false, "ok: hello there".to_owned())]);
    assert!(seen.iter().any(|e| e.kind == "user" && e.data["text"] == "hello there"));
    assert!(seen.iter().any(|e| e.kind == "claude" && e.data["message"]["content"][0]["name"] == "Bash"), "the command is a card: {:?}", seen.iter().map(|e| format!("{} {}", e.kind, e.data)).collect::<Vec<_>>());
    assert_eq!(files.invocations(), ["ARGS app-server"]);
    assert_eq!(starts(&files), [("thread/start".to_owned(), None, "read-only".to_owned())]);
    let text = std::fs::read_to_string(&files.log).unwrap();
    let home = registry.codex_home(account.id.as_str()).unwrap();
    assert!(text.contains(&format!("HOME {}", home.display())) && text.contains(&format!("CWD {}", project.canonicalize().unwrap().display())), "{text}");
    assert!(text.contains("MSG hello there"));
    let info = chat.info().await.unwrap();
    assert!(matches!(info.state, tenrec::session::State::Idle), "idle after a turn, not 'ended'");
    assert_eq!(info.meta.title, "hello there");
    let meta: Value = serde_json::from_str(&std::fs::read_to_string(&meta_file).unwrap()).unwrap();
    assert_eq!(meta["engine"]["thread_id"], THREAD, "the conversation's id is kept");

    // The next turn resumes it, with the sandbox again.
    chat.send("--second message".into(), vec![]).await.unwrap();
    let seen = idle(&mut rx).await;
    assert_eq!(results(&seen), [("success".to_owned(), false, "ok: --second message".to_owned())]);
    assert_eq!(files.invocations().len(), 2);
    assert_eq!(starts(&files)[1], ("thread/resume".to_owned(), Some(THREAD.to_owned()), "read-only".to_owned()));
    assert!(files.requests().iter().any(|r| r["method"] == "turn/start" && r["params"]["input"][0]["text"] == "--second message"));

    // What a Codex chat refuses.
    // The model of a Codex chat is a name from the program's list, changed between turns (never while a turn runs; see below).
    assert!(chat.set_model(Some("a b".into())).await.is_err(), "not a name codex makes");
    assert!(chat.set_model(Some("--model".into())).await.is_err());
    chat.set_model(Some("gpt-6-luna".into())).await.unwrap();
    assert!(chat.set_model(None).await.is_err(), "once the conversation exists the default is named too: the program keeps the last model it was given");
    let meta: Value = serde_json::from_str(&std::fs::read_to_string(&meta_file).unwrap()).unwrap();
    assert_eq!(meta["engine"]["model"], "gpt-6-luna", "kept in the chat's file");
    assert!(chat.set_permission_mode(tenrec::claude::perm::PermMode::Plan).await.is_err());
    assert!(chat.set_provider(None).await.is_err());
    assert!(chat.stop_task("x".into()).await.is_err());
    assert!(chat.permission("r1".into(), true, None, false).await.is_err());
    assert!(chat.send("with a picture".into(), vec![tenrec::claude::protocol::Image { name: Some("a.png".into()), media_type: "image/png".into(), data: "AAAA".into() }]).await.is_err(), "no attachments yet");
    assert!(registry.continue_as(&chat.sid, None).await.is_err(), "a Codex chat is never carried to another account");
    assert!(registry.continue_as(&chat.sid, Some(claude_account.id.as_str())).await.is_err());

    // A turn that fails ends in an error result with what the program said, and the chat is idle and usable.
    chat.send("FAIL please".into(), vec![]).await.unwrap();
    // (the next turn asks for it, in the turn request and the thread request, and only there)
    let seen = idle(&mut rx).await;
    let failed = results(&seen);
    assert_eq!(failed.len(), 1);
    assert!(failed[0].1 && failed[0].2.contains("without finishing the turn (code 1)") && failed[0].2.contains("boom"), "{failed:?}");
    assert!(matches!(chat.info().await.unwrap().state, tenrec::session::State::Idle));

    // A turn is over when its program is gone: one that says it is done and then takes a moment to leave is not cut off by the next message
    // (the chat stays busy until it is gone, and the next message waits for that), and the program finishes what it was doing.
    chat.send("SLOWEXIT one".into(), vec![]).await.unwrap();
    loop {
        let got = tokio::time::timeout(Duration::from_secs(20), rx.recv()).await.expect("timed out").unwrap();
        if got.kind == "claude" && got.data["type"] == "result" {
            break;
        }
    }
    assert!(chat.send("too early".into(), vec![]).await.is_err(), "the program has not left yet: the chat is still busy");
    assert_eq!(results(&idle(&mut rx).await).len(), 0, "no second end of the turn");
    assert_eq!(std::fs::read_to_string(root.join("finished-turns")).unwrap().lines().count(), 1, "the program was left to finish");
    assert!(!std::fs::read_to_string(&files.log).unwrap().contains("too early"), "the early message never reached a program");

    // A turn ended from here is an interrupted turn. The account is not removed under it.
    chat.send("SLEEP now".into(), vec![]).await.unwrap();
    tokio::time::sleep(Duration::from_millis(600)).await;
    assert!(chat.set_model(Some("gpt-6-sol".into())).await.is_err(), "not while a turn runs");
    assert!(registry.delete_account(account.id.as_str()).await.is_err(), "not while a turn runs in one of its chats");
    chat.interrupt().await.unwrap();
    let seen = idle(&mut rx).await;
    assert_eq!(results(&seen).iter().map(|r| r.0.as_str()).collect::<Vec<_>>(), ["error_during_execution"]);
    chat.rename("A name".into()).await.unwrap();
    chat.send("after the interruption".into(), vec![]).await.unwrap();
    assert_eq!(results(&idle(&mut rx).await)[0].0, "success");

    let asked: Vec<Option<String>> = files.requests().iter().filter(|r| r["method"] == "turn/start").map(|r| r["params"]["model"].as_str().map(str::to_owned)).collect();
    assert_eq!(asked[0], None, "a chat that never chose a model is not told one: {asked:?}");
    assert_eq!(asked.last().unwrap().as_deref(), Some("gpt-6-luna"), "the later turns ask for the model that was chosen: {asked:?}");
    // The app is started again: the chat is found as a Codex chat with its conversation, and goes on with `resume`.
    drop(rx);
    drop(chat);
    drop(server);
    let server = start(config()).await.unwrap();
    let sid = std::fs::read_dir(root.join("data")).unwrap().filter_map(|e| e.ok()).find_map(|e| e.file_name().to_str().and_then(|n| n.strip_suffix(".meta.json")).map(str::to_owned)).unwrap();
    let chat = server.registry.get(&sid).expect("the chat is found again");
    let info = chat.info().await.unwrap();
    assert!(info.meta.engine.is_codex());
    let (_, mut rx) = chat.subscribe(0).await.unwrap();
    let before = files.invocations().len();
    chat.send("once more".into(), vec![]).await.unwrap();
    assert_eq!(results(&idle(&mut rx).await)[0].2, "ok: once more");
    assert_eq!(files.invocations().len(), before + 1);
    assert_eq!(starts(&files).last().unwrap(), &("thread/resume".to_owned(), Some(THREAD.to_owned()), "read-only".to_owned()));

    // The account is removed: the chat stays and can be read, and no turn starts in it (and still no `claude`).
    // (deleting an account runs the program too, to log it out: only the starts of a turn are counted)
    let turns = files.invocations().iter().filter(|l| l.as_str() == "ARGS app-server").count();
    server.registry.delete_account(account.id.as_str()).await.unwrap();
    assert!(server.registry.get(&sid).is_some());
    assert!(chat.send("after the account is gone".into(), vec![]).await.is_err());
    assert_eq!(files.invocations().iter().filter(|l| l.as_str() == "ARGS app-server").count(), turns, "no turn ran");

    // The point of it all: through creating, six turns, a failure, an interruption, a rename, every refusal and a restart, no `claude`.
    assert!(!canary.exists(), "claude was started for a Codex chat: {}", std::fs::read_to_string(&canary).unwrap_or_default());
}
