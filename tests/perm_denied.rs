//! A call refused with nobody asked (a background job cannot show a window) is said in the chat after its turn; one a person declined
//! in a window is not told again, and a turn with no such refusal says nothing.
use std::time::Duration;

use serde_json::{json, Value};
use tenrec::server::{start, Config};

const FAKE: &str = env!("CARGO_BIN_EXE_fake-claude");

const ASK: &str = r#"{"type":"control_request","request_id":"r1","request":{"subtype":"can_use_tool","tool_name":"Write","display_name":"Write","input":{"file_path":"/p/a.txt","content":"x"},"permission_suggestions":[],"tool_use_id":"t2"}}"#;

async fn wait_event(rx: &mut tokio::sync::broadcast::Receiver<tenrec::session::Envelope>, kind: &str) -> Value {
    loop {
        let got = tokio::time::timeout(Duration::from_secs(8), rx.recv()).await.expect("timed out").unwrap();
        if got.kind == kind {
            return got.data;
        }
    }
}

#[tokio::test]
async fn a_refusal_nobody_was_asked_about_is_told_once_and_a_persons_own_is_not() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let result = json!({"type": "result", "subtype": "success", "is_error": false, "permission_denials": [
        {"tool_name": "Bash", "tool_use_id": "t1", "tool_input": {"command": "pnpm exec tsc --noEmit"}},
        {"tool_name": "Write", "tool_use_id": "t2", "tool_input": {"file_path": "/p/a.txt"}}
    ]});
    let quiet = json!({"type": "result", "subtype": "success", "is_error": false, "permission_denials": []});
    let scenario = format!("{{\"$wait\":\"user\"}}\n{ASK}\n{{\"$wait\":\"control_response\"}}\n{result}\n{{\"$wait\":\"user\"}}\n{quiet}\n{{\"$wait\":\"user\"}}\n");
    std::fs::write(root.join("scenario.jsonl"), scenario).unwrap();
    let wrapper = root.join("claude");
    std::fs::write(&wrapper, format!("#!/bin/sh\nFAKE_SCENARIO='{}' exec '{}' \"$@\"\n", root.join("scenario.jsonl").display(), FAKE)).unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&wrapper, std::fs::Permissions::from_mode(0o755)).unwrap();
    let project = root.join("p");
    std::fs::create_dir_all(&project).unwrap();
    let server = start(Config { port: 0, data_dir: root.join("data"), bin: Some(wrapper.display().to_string()), mcp_bin: None, extract: Default::default(), propose: Default::default(), sched: Default::default() }).await.unwrap();
    let chat = server.registry.create_in(project.to_str().unwrap(), None, None, false, None).unwrap();
    let (_, mut rx) = chat.subscribe(0).await.unwrap();
    chat.send("go".into(), vec![]).await.unwrap();
    let ask = wait_event(&mut rx, "permission").await;
    assert_eq!(ask["request_id"], "r1");
    chat.answer("r1".into(), false, None, tenrec::session::Grant::None).await.unwrap();
    let told = wait_event(&mut rx, "perm_denied").await;
    assert_eq!(told["n"], 1, "{told}");
    assert_eq!(told["calls"], json!([{"tool": "Bash", "what": "pnpm exec tsc --noEmit"}]));
    // The next turn has nothing refused: nothing is said (the quiet result comes and no second note follows it).
    chat.send("again".into(), vec![]).await.unwrap();
    loop {
        let got = tokio::time::timeout(Duration::from_secs(8), rx.recv()).await.expect("timed out").unwrap();
        assert_ne!(got.kind, "perm_denied", "said again");
        if got.kind == "claude" && got.data["type"] == "result" && got.data["permission_denials"] == json!([]) {
            break;
        }
    }
}
