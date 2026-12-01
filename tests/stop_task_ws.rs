//! The `stop_task` op: one background job of a chat is stopped by its id, and only an id the chat itself listed reaches the program.
#![allow(clippy::result_large_err)]
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use tenrec::server::{start, Config};
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::tungstenite::Message;

const FAKE: &str = env!("CARGO_BIN_EXE_fake-claude");

async fn next_json<S>(ws: &mut S) -> Value
where
    S: StreamExt<Item = Result<Message, tokio_tungstenite::tungstenite::Error>> + Unpin,
{
    loop {
        let got = tokio::time::timeout(Duration::from_secs(8), ws.next()).await.expect("timed out").expect("closed").expect("error");
        if let Message::Text(text) = got {
            return serde_json::from_str(&text).unwrap();
        }
    }
}

#[tokio::test]
async fn a_job_id_the_chat_did_not_list_is_refused_with_a_reason_and_a_listed_one_is_passed_on() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let jobs = r#"{"type":"system","subtype":"background_tasks_changed","tasks":[{"task_id":"job-1","task_type":"local_agent","description":"review"}]}"#;
    let done = r#"{"type":"result","subtype":"success","is_error":false}"#;
    std::fs::write(root.join("scenario.jsonl"), format!("{{\"$wait\":\"user\"}}\n{jobs}\n{done}\n{{\"$reply\":\"stop_task\",\"response\":{{}}}}\n{{\"$sleep\":20000}}\n")).unwrap();
    let wrapper = root.join("claude");
    std::fs::write(&wrapper, format!("#!/bin/sh\nFAKE_SCENARIO='{}' FAKE_LOG='{}' exec '{}' \"$@\"\n", root.join("scenario.jsonl").display(), root.join("fake.log").display(), FAKE)).unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&wrapper, std::fs::Permissions::from_mode(0o755)).unwrap();
    let project = root.join("p");
    std::fs::create_dir_all(&project).unwrap();
    let server = start(Config { port: 0, data_dir: root.join("data"), bin: Some(wrapper.display().to_string()), mcp_bin: None, extract: Default::default(), propose: Default::default(), sched: Default::default() }).await.unwrap();
    let chat = server.registry.create_in(project.to_str().unwrap(), None, None, false, None).unwrap();
    let (_, mut rx) = chat.subscribe(0).await.unwrap();
    chat.send("go".into(), vec![]).await.unwrap();
    loop {
        let got = tokio::time::timeout(Duration::from_secs(8), rx.recv()).await.expect("an event in time").unwrap();
        if got.kind == "state" && got.data["state"] == "idle" {
            break;
        }
    }

    let port = server.addr.port();
    let mut request = format!("ws://127.0.0.1:{port}/ws").into_client_request().unwrap();
    request.headers_mut().insert("Origin", HeaderValue::from_str(&format!("http://127.0.0.1:{port}")).unwrap());
    let (mut ws, _) = tokio_tungstenite::connect_async(request).await.unwrap();
    ws.send(Message::Text(json!({"op": "auth", "token": server.token}).to_string())).await.unwrap();
    assert_eq!(next_json(&mut ws).await["kind"], "hello");

    let ask = |sid: &str, task: Value| json!({"op": "stop_task", "sid": sid, "task_id": task}).to_string();
    for (sid, task, why) in [
        (chat.sid.as_str(), json!(null), "task_id is required"),
        (chat.sid.as_str(), json!(""), "task_id is required"),
        (chat.sid.as_str(), json!("x".repeat(129)), "task_id is too long"),
        ("no-such-chat", json!("job-1"), "no such session"),
        (chat.sid.as_str(), json!("job-2"), "that job is not running in this chat any more"),
    ] {
        ws.send(Message::Text(ask(sid, task.clone()))).await.unwrap();
        let got = next_json(&mut ws).await;
        assert_eq!(got["kind"], "error", "{task}");
        assert_eq!(got["data"]["message"], why, "{task}");
    }
    let log = || std::fs::read_to_string(root.join("fake.log")).unwrap_or_default();
    assert!(!log().lines().any(|l| l.starts_with("IN ") && l.contains("stop_task")), "{}", log());

    ws.send(Message::Text(ask(&chat.sid, json!("job-1")))).await.unwrap();
    let mut seen = false;
    for _ in 0..80 {
        if log().lines().any(|l| l.starts_with("IN ") && l.contains("\"task_id\":\"job-1\"")) {
            seen = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(seen, "{}", log());
    chat.stop();
}
