//! One turn of a Codex chat, against a stand-in `codex app-server` (a shell script that answers the way the real program was measured to,
//! see `support/fake_codex.rs`). Unix only: the stand-in is a shell script.
#![cfg(unix)]
mod support;

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use support::fake_codex::{install, Files, OK_INIT, THREAD};
use tenrec::claude::env::EnvPlan;
use tenrec::claude::process::{ClaudeProcess, CodexRun, ProcEvent};
use tenrec::claude::protocol::Event;
use tenrec::codex::engine::{app_server_args, Sandbox, Timing};

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("karsenia-codex-turn-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn quick() -> Timing {
    Timing { grace: Duration::from_millis(400), handshake: Duration::from_secs(20), exit: Duration::from_millis(600) }
}

fn run(dir: &Path, bin: PathBuf, prompt: &str, thread: Option<&str>, timing: Timing) -> CodexRun {
    CodexRun {
        bin,
        args: app_server_args(),
        cwd: dir.to_path_buf(),
        env: EnvPlan { set: vec![("CODEX_HOME".into(), "/account/home".into())], remove: Vec::new() },
        sandbox: Sandbox::WorkspaceWrite,
        thread: thread.map(str::to_owned),
        model: None,
        network: false,
        effort: None,
        images: Vec::new(),
        approvals: tenrec::codex::engine::Approvals::Never,
        prompt: prompt.to_owned(),
        turn: 3,
        timing,
    }
}

/// Starts a turn. A script that was just written can be refused with "Text file busy" while another test of this file is forking (it
/// inherits the open file for a moment): only that is tried again.
fn spawn(run: &CodexRun) -> (ClaudeProcess, tokio::sync::mpsc::UnboundedReceiver<ProcEvent>) {
    for _ in 0..40 {
        match ClaudeProcess::spawn_codex(run) {
            Ok(started) => return started,
            Err(error) if format!("{error:#}").contains("Text file busy") => std::thread::sleep(Duration::from_millis(50)),
            Err(error) => panic!("{error:#}"),
        }
    }
    panic!("the stand-in stayed busy");
}

async fn all_events(mut rx: tokio::sync::mpsc::UnboundedReceiver<ProcEvent>) -> Vec<ProcEvent> {
    let mut out = Vec::new();
    while let Ok(Some(event)) = tokio::time::timeout(Duration::from_secs(20), rx.recv()).await {
        let end = matches!(event, ProcEvent::Exited(_));
        out.push(event);
        if end {
            break;
        }
    }
    out
}

/// A stand-in in a fresh folder, and the turn started against it.
async fn turn(name: &str, init: Option<&str>, prompt: &str, thread: Option<&str>, timing: Timing) -> (PathBuf, Files, ClaudeProcess, Vec<ProcEvent>) {
    let dir = scratch(name);
    let files = Files::in_dir(&dir);
    let bin = dir.join("codex");
    install(&bin, &files, init);
    let (process, rx) = spawn(&run(&dir, bin, prompt, thread, timing));
    let events = all_events(rx).await;
    (dir, files, process, events)
}

fn results(events: &[ProcEvent]) -> Vec<(String, bool, String)> {
    events.iter().filter_map(|e| if let ProcEvent::Line(Event::Result { subtype, is_error, raw, .. }) = e { Some((subtype.clone(), *is_error, raw["result"].as_str().unwrap_or("").to_owned())) } else { None }).collect()
}

fn raw_lines(events: &[ProcEvent]) -> Vec<&Value> {
    events.iter().filter_map(|e| if let ProcEvent::Line(Event::Raw(v)) = e { Some(v) } else { None }).collect()
}

#[tokio::test]
async fn a_turn_says_everything_through_the_protocol_and_its_events_come_out_in_the_shape_of_a_claude_chat() {
    // A message that starts with a dash and holds quotes and a newline: nothing of it may reach the command line.
    let message = "PATCH --last 'quoted' \"double\"\nsecond line; $(touch /tmp/never)";
    let (dir, files, process, events) = turn("ok", Some(OK_INIT), message, None, Timing::default()).await;

    assert_eq!(files.invocations(), ["ARGS app-server"], "the command line names nothing of the chat");
    let log = std::fs::read_to_string(&files.log).unwrap();
    assert!(log.contains("HOME /account/home"), "the account's own folder: {log}");
    let requests = files.requests();
    let methods: Vec<&str> = requests.iter().map(|r| r["method"].as_str().unwrap_or("")).collect();
    assert_eq!(methods, ["initialize", "initialized", "thread/start", "turn/start", "thread/loaded/list"], "in this order, and the last one asks for the end");
    assert_eq!(requests[0]["params"]["clientInfo"]["name"], "app-client");
    let start = &requests[2]["params"];
    assert_eq!((start["sandbox"].clone(), start["approvalPolicy"].clone()), (json!("workspace-write"), json!("never")));
    assert_eq!(start["cwd"], dir.to_str().unwrap());
    assert!(start.get("threadId").is_none());
    assert_eq!(requests[3]["params"]["threadId"], THREAD);
    assert_eq!(requests[3]["params"]["input"][0]["text"], message, "the whole message, and only here");
    let raw = std::fs::read_to_string(&files.requests).unwrap();
    assert_eq!(raw.matches("quoted").count(), 1, "the message is in the turn request and nowhere else");

    let thread = events.iter().find_map(|e| if let ProcEvent::Thread(id) = e { Some(id.clone()) } else { None });
    assert_eq!(thread.as_deref(), Some(THREAD));
    assert_eq!(results(&events).iter().map(|r| (r.0.as_str(), r.1)).collect::<Vec<_>>(), [("success", false)], "one end, and it is a Claude chat's `result`");
    let lines = raw_lines(&events);
    let uses: Vec<&str> = lines.iter().filter_map(|v| v["message"]["content"][0]["name"].as_str()).collect();
    assert_eq!(uses, ["Bash", "Edit", "Write", "Edit"], "a command and the three files of a patch");
    let patched = lines.iter().find(|v| v["tool_use_result"]["filePath"] == "/w/hello.txt").expect("the edit's result");
    assert_eq!(patched["tool_use_result"]["structuredPatch"][0]["lines"], json!([" hi", "+there"]), "the diff comes with the change");
    assert!(matches!(events.last(), Some(ProcEvent::Exited(Some(0)))), "its stdin was closed after the result, and it left: {:?}", events.last());
    assert!(!events.iter().any(|e| matches!(e, ProcEvent::Line(Event::Init { .. }))), "a Codex start is not a Claude session");
    assert!(!process.send_line("more".into()), "nothing can be sent to a turn after its start");
}

#[tokio::test]
async fn a_later_turn_resumes_the_conversation_without_its_history() {
    let (_, files, _, events) = turn("resume", Some(OK_INIT), "again", Some(THREAD), Timing::default()).await;
    let requests = files.requests();
    let resume = requests.iter().find(|r| r["method"] == "thread/resume").expect("a resume");
    assert_eq!(resume["params"]["threadId"], THREAD);
    assert_eq!(resume["params"]["excludeTurns"], true);
    assert_eq!(resume["params"]["sandbox"], "workspace-write");
    assert_eq!(results(&events)[0].0, "success");
}

#[tokio::test]
async fn a_turn_whose_end_never_comes_is_over_after_the_grace_with_one_result() {
    let began = Instant::now();
    let (_, files, _, events) = turn("nocomplete", Some(OK_INIT), "NOCOMPLETE now", None, quick()).await;
    assert_eq!(results(&events).iter().map(|r| (r.0.as_str(), r.1)).collect::<Vec<_>>(), [("success", false)]);
    assert!(began.elapsed() >= Duration::from_millis(400), "the grace was waited");
    assert!(files.requests().iter().any(|r| r["method"] == "thread/loaded/list"), "the end was asked for");
    assert!(matches!(events.last(), Some(ProcEvent::Exited(Some(0)))), "{:?}", events.last());
}

#[tokio::test]
async fn what_the_program_asks_of_this_app_is_declined_and_the_turn_goes_on() {
    let (_, files, _, events) = turn("ask", Some(OK_INIT), "ASK please", None, quick()).await;
    let answer = files.requests().into_iter().find(|r| r["id"] == "s1").expect("an answer to the request");
    assert_eq!(answer, json!({"id": "s1", "result": {"decision": "decline"}}), "never yes");
    assert_eq!(results(&events).iter().map(|r| (r.0.as_str(), r.1)).collect::<Vec<_>>(), [("success", false)]);
}

#[tokio::test]
async fn a_program_that_dies_after_the_turn_began_ends_in_an_error_result_with_what_it_said() {
    let (_, _, _, events) = turn("dies", Some(OK_INIT), "FAIL now", None, quick()).await;
    let end = results(&events);
    assert_eq!(end.len(), 1);
    assert!(end[0].1 && end[0].2.starts_with("codex ended without finishing the turn (code 1)") && end[0].2.contains("boom"), "{end:?}");
    assert!(matches!(events.last(), Some(ProcEvent::Exited(Some(1)))));
}

#[tokio::test]
async fn a_build_without_app_server_gives_words_that_say_so() {
    let init = r#"{"id":1,"error":{"code":-32601,"message":"Method not found"}}"#;
    let (_, _, _, events) = turn("old", Some(init), "hi", None, quick()).await;
    let end = results(&events);
    assert_eq!(end.len(), 1);
    assert!(end[0].1 && end[0].2.starts_with("this codex build has no usable app-server (update codex)"), "{end:?}");
    assert!(matches!(events.last(), Some(ProcEvent::Exited(_))), "and the program is gone: {:?}", events.last());
}

#[tokio::test]
async fn a_program_that_does_not_answer_the_start_is_given_up_on() {
    let timing = Timing { grace: Duration::from_millis(400), handshake: Duration::from_millis(500), exit: Duration::from_millis(600) };
    let (_, _, _, events) = turn("silent", None, "hi", None, timing).await;
    let end = results(&events);
    assert_eq!(end.len(), 1);
    assert!(end[0].1 && end[0].2.contains("did not answer in time"), "{end:?}");
    assert!(matches!(events.last(), Some(ProcEvent::Exited(_))));
}

#[tokio::test]
async fn a_program_that_stays_after_its_stdin_is_closed_is_ended_and_the_turn_has_one_result() {
    let began = Instant::now();
    let (_, _, _, events) = turn("hang", Some(OK_INIT), "HANG on", None, quick()).await;
    assert_eq!(results(&events).iter().map(|r| (r.0.as_str(), r.1)).collect::<Vec<_>>(), [("success", false)], "one result, not a second one for the kill");
    assert!(matches!(events.last(), Some(ProcEvent::Exited(_))));
    assert!(began.elapsed() < Duration::from_secs(10), "it was ended after the exit wait, not left for its 30 s");
}

#[tokio::test]
async fn a_program_that_closes_its_stdout_and_hangs_is_ended_before_and_after_the_turn_has_its_result() {
    // Before the end: no result came, so the one result is an error that says so. After it: the turn's own result stands, once.
    let began = Instant::now();
    let (_, _, _, events) = turn("closeout", Some(OK_INIT), "CLOSEOUT now", None, quick()).await;
    let end = results(&events);
    assert_eq!(end.len(), 1, "{end:?}");
    assert!(end[0].1 && end[0].2.starts_with("codex ended without finishing the turn"), "{end:?}");
    assert!(matches!(events.last(), Some(ProcEvent::Exited(_))), "the chat is not left busy: {:?}", events.last());
    let (_, _, _, events) = turn("closeafter", Some(OK_INIT), "CLOSEAFTER now", None, quick()).await;
    assert_eq!(results(&events).iter().map(|r| (r.0.as_str(), r.1)).collect::<Vec<_>>(), [("success", false)], "the result it had stands, once");
    assert!(matches!(events.last(), Some(ProcEvent::Exited(_))), "{:?}", events.last());
    assert!(began.elapsed() < Duration::from_secs(15), "both were ended after the exit wait, not left for their 30 s");
}

#[tokio::test]
async fn ending_a_turn_from_here_shows_an_interrupted_turn_and_no_exit_code() {
    let dir = scratch("stop");
    let files = Files::in_dir(&dir);
    let bin = dir.join("codex");
    install(&bin, &files, Some(OK_INIT));
    let (process, rx) = spawn(&run(&dir, bin, "SLEEP now", None, Timing::default()));
    // Let the program start and begin the turn before it is ended.
    let began = Instant::now();
    while !std::fs::read_to_string(&files.log).unwrap_or_default().contains("MSG SLEEP now") {
        assert!(began.elapsed() < Duration::from_secs(10), "the turn never began");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    process.stop();
    let events = all_events(rx).await;
    let subtypes: Vec<String> = results(&events).into_iter().map(|r| r.0).collect();
    assert_eq!(subtypes, ["error_during_execution"]);
    assert!(matches!(events.last(), Some(ProcEvent::Exited(None))), "{:?}", events.last());
}

#[tokio::test]
async fn a_program_that_is_not_there_is_an_error_at_the_start_and_a_bad_conversation_id_starts_nothing() {
    let dir = scratch("missing");
    assert!(ClaudeProcess::spawn_codex(&run(&dir, dir.join("no-such-codex"), "hi", None, quick())).is_err());
    let files = Files::in_dir(&dir);
    let bin = dir.join("codex");
    install(&bin, &files, Some(OK_INIT));
    for bad in ["--last", "a b", ""] {
        assert!(ClaudeProcess::spawn_codex(&run(&dir, bin.clone(), "hi", Some(bad), quick())).is_err(), "{bad:?}");
    }
    assert!(files.invocations().is_empty(), "the program was never started for them");
}

#[tokio::test]
async fn a_model_goes_in_the_thread_request_and_the_turn_request_and_nowhere_else() {
    let dir = scratch("model");
    let files = Files::in_dir(&dir);
    let bin = dir.join("codex");
    install(&bin, &files, Some(OK_INIT));
    let mut r = run(&dir, bin, "hello", None, quick());
    r.model = Some("gpt-6-luna".into());
    let (_process, rx) = spawn(&r);
    let events = all_events(rx).await;
    assert_eq!(results(&events)[0].0, "success");
    let requests = files.requests();
    assert_eq!(files.invocations(), ["ARGS app-server"], "a model is not an argument");
    let model_of = |method: &str| requests.iter().find(|q| q["method"] == method).map(|q| q["params"]["model"].clone());
    assert_eq!(model_of("thread/start"), Some(json!("gpt-6-luna")));
    assert_eq!(model_of("turn/start"), Some(json!("gpt-6-luna")));
    assert!(std::fs::read_to_string(&files.log).unwrap().matches("gpt-6-luna").count() == 0, "nothing of it in the program's arguments or environment record");
    // A name the program would not make never starts it.
    let mut bad = run(&dir, dir.join("codex"), "hi", None, quick());
    bad.model = Some("--model x".into());
    assert!(ClaudeProcess::spawn_codex(&bad).is_err());
}

#[tokio::test]
async fn the_programs_model_list_is_asked_for_by_a_program_of_its_own_that_is_then_ended() {
    let dir = scratch("models");
    let files = Files::in_dir(&dir);
    let bin = dir.join("codex");
    install(&bin, &files, Some(OK_INIT));
    let env = EnvPlan { set: vec![("CODEX_HOME".into(), "/account/home".into())], remove: Vec::new() };
    let list = loop {
        match ClaudeProcess::list_codex_models(&bin, &env, &dir, Duration::from_secs(20)).await {
            Err(error) if error.contains("Text file busy") => tokio::time::sleep(Duration::from_millis(50)).await,
            other => break other.unwrap(),
        }
    };
    assert_eq!(list.iter().map(|m| (m.id.as_str(), m.label.as_str(), m.default)).collect::<Vec<_>>(), [("gpt-6-astra", "GPT-6-Astra", true), ("gpt-6-sol", "GPT-6-Sol", false)], "the default first; the hidden and the invalid left out");
    let methods: Vec<String> = files.requests().iter().map(|r| r["method"].as_str().unwrap_or("").to_owned()).collect();
    assert_eq!(methods, ["initialize", "initialized", "model/list"], "no thread, no turn: {methods:?}");
    assert_eq!(files.invocations(), ["ARGS app-server"]);
    // A program that does not answer in time gives an error, and is not left running.
    let silent = scratch("models-silent");
    let silent_bin = silent.join("codex");
    std::fs::write(&silent_bin, "#!/bin/sh\ncat > /dev/null &\nsleep 30\n").unwrap();
    std::os::unix::fs::PermissionsExt::set_mode(&mut std::fs::metadata(&silent_bin).unwrap().permissions(), 0o755);
    std::fs::set_permissions(&silent_bin, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    let began = Instant::now();
    let late = ClaudeProcess::list_codex_models(&silent_bin, &env, &silent, Duration::from_millis(600)).await;
    assert!(late.is_err() && began.elapsed() < Duration::from_secs(15), "{late:?}");
}

#[tokio::test]
async fn a_chat_made_with_the_network_asks_for_it_in_the_protocol_and_one_made_without_does_not() {
    let dir = scratch("network");
    let files = Files::in_dir(&dir);
    let bin = dir.join("codex");
    install(&bin, &files, Some(OK_INIT));
    let mut on = run(&dir, bin.clone(), "hi", None, quick());
    on.sandbox = Sandbox::ReadOnly;
    on.network = true;
    let (_p, rx) = spawn(&on);
    assert_eq!(results(&all_events(rx).await)[0].0, "success");
    let requests = files.requests();
    let turn_request = requests.iter().find(|q| q["method"] == "turn/start").unwrap();
    assert_eq!(turn_request["params"]["sandboxPolicy"], json!({"type": "readOnly", "networkAccess": true}));
    assert_eq!(requests.iter().find(|q| q["method"] == "thread/start").unwrap()["params"]["sandbox"], "read-only", "still read-only");
    let (dir2, files2, _p2, events2) = turn("network-off", Some(OK_INIT), "hi", None, quick()).await;
    assert_eq!(results(&events2)[0].0, "success");
    let _ = dir2;
    let off = files2.requests();
    assert!(off.iter().find(|q| q["method"] == "turn/start").unwrap()["params"].get("sandboxPolicy").is_none());
    assert_eq!(off.iter().find(|q| q["method"] == "thread/start").unwrap()["params"]["config"]["sandbox_workspace_write"]["network_access"], false);
}

#[tokio::test]
async fn pictures_go_to_the_program_by_the_path_of_the_files_the_app_saved_and_before_the_words() {
    let dir = scratch("pictures");
    let files = Files::in_dir(&dir);
    let bin = dir.join("codex");
    install(&bin, &files, Some(OK_INIT));
    let first = dir.join("one.png");
    let second = dir.join("two.png");
    std::fs::write(&first, b"x").unwrap();
    std::fs::write(&second, b"y").unwrap();
    let mut r = run(&dir, bin.clone(), "what is this?", None, quick());
    r.images = vec![first.clone(), second.clone()];
    let (_p, rx) = spawn(&r);
    assert_eq!(results(&all_events(rx).await)[0].0, "success");
    let input = files.requests().into_iter().find(|q| q["method"] == "turn/start").unwrap()["params"]["input"].clone();
    assert_eq!(input, json!([{"type": "localImage", "path": first.to_str().unwrap()}, {"type": "localImage", "path": second.to_str().unwrap()}, {"type": "text", "text": "what is this?"}]));
    // Pictures alone: no empty text item. A path with a control character never starts the program.
    let dir2 = scratch("pictures-alone");
    let files2 = Files::in_dir(&dir2);
    let bin2 = dir2.join("codex");
    install(&bin2, &files2, Some(OK_INIT));
    let mut alone = run(&dir2, bin2.clone(), "", None, quick());
    alone.images = vec![first.clone()];
    let (_p2, rx2) = spawn(&alone);
    assert_eq!(results(&all_events(rx2).await)[0].0, "success");
    let input = files2.requests().into_iter().find(|q| q["method"] == "turn/start").unwrap()["params"]["input"].clone();
    assert_eq!(input, json!([{"type": "localImage", "path": first.to_str().unwrap()}]));
    let mut bad = run(&dir2, bin2, "hi", None, quick());
    bad.images = vec![PathBuf::from("/tmp/a\nb.png")];
    assert!(ClaudeProcess::spawn_codex(&bad).is_err());
}
