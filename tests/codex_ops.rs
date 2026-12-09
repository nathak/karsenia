//! The requests the web page sends about a Codex chat after it exists: the models of an account, and the model or reasoning effort of a
//! chat. Each change is answered with the chat's engine as it is afterwards (also after a refusal), and a Claude chat is never touched.
//! One test (it sets the variable that names the program).
#![cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::time::Duration;

use serde_json::{json, Value};
use tenrec::accounts::AccountKind;
use tenrec::server::{local, start, Config};

async fn next(rx: &mut tokio::sync::mpsc::UnboundedReceiver<String>, kinds: &[&str]) -> Value {
    loop {
        let line = tokio::time::timeout(Duration::from_secs(10), rx.recv()).await.expect("timed out").expect("closed");
        let got: Value = serde_json::from_str(&line).unwrap();
        if got["kind"].as_str().is_some_and(|k| kinds.contains(&k)) {
            return got;
        }
    }
}

#[tokio::test]
async fn a_codex_chats_model_and_effort_are_set_by_name_and_answered_with_its_engine() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let fake = root.join("codex");
    std::fs::write(&fake, "#!/bin/sh\nexit 0\n").unwrap();
    std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
    // SAFETY: the only test of this file, and nothing else is running yet.
    unsafe {
        std::env::set_var("TENREC_CODEX", &fake);
    }
    let project = root.join("p");
    std::fs::create_dir_all(&project).unwrap();
    let server = start(Config { port: 0, data_dir: root.join("data"), bin: None, mcp_bin: None, extract: Default::default(), propose: Default::default(), sched: Default::default() }).await.unwrap();
    let registry = server.registry.clone();
    let codex = registry.add_account("Codex Work", AccountKind::Codex).unwrap();
    let (ops, mut rx) = local(registry.clone());
    let cwd = project.display().to_string();
    let codex_id = codex.id.as_str().to_owned();

    ops.send(json!({"op": "new", "cwd": cwd, "engine": "codex", "account": codex_id})).unwrap();
    let made = next(&mut rx, &["created", "error"]).await;
    assert_eq!(made["kind"], "created", "{made}");
    let sid = made["sid"].as_str().unwrap().to_owned();

    // A model by name is kept; the answer carries the engine.
    ops.send(json!({"op": "set_codex_model", "sid": sid, "model": "gpt-6-luna"})).unwrap();
    let got = next(&mut rx, &["codex_settings", "error"]).await;
    assert_eq!(got["kind"], "codex_settings", "{got}");
    assert_eq!(got["data"]["engine"]["model"], "gpt-6-luna");
    assert!(got["data"]["error"].is_null());
    // A name the program would not make is refused and the engine stays as it was.
    for bad in ["a b", "--model x"] {
        ops.send(json!({"op": "set_codex_model", "sid": sid, "model": bad})).unwrap();
        let got = next(&mut rx, &["codex_settings", "error"]).await;
        assert!(got["data"]["error"].is_string(), "{bad} was taken: {got}");
        assert_eq!(got["data"]["engine"]["model"], "gpt-6-luna");
    }
    // The effort is a lower-case word.
    ops.send(json!({"op": "set_codex_effort", "sid": sid, "effort": "high"})).unwrap();
    let got = next(&mut rx, &["codex_settings", "error"]).await;
    assert_eq!(got["data"]["engine"]["effort"], "high", "{got}");
    assert_eq!(got["data"]["changed"], "effort");
    ops.send(json!({"op": "set_codex_effort", "sid": sid, "effort": "HIGH"})).unwrap();
    let got = next(&mut rx, &["codex_settings", "error"]).await;
    assert!(got["data"]["error"].is_string(), "{got}");
    assert_eq!(got["data"]["engine"]["effort"], "high");
    // "default" goes back to the account's own model while the chat has no conversation yet.
    ops.send(json!({"op": "set_codex_model", "sid": sid, "model": "default"})).unwrap();
    let got = next(&mut rx, &["codex_settings", "error"]).await;
    assert!(got["data"]["engine"]["model"].is_null(), "{got}");

    // A Claude chat is refused by both.
    ops.send(json!({"op": "new", "cwd": cwd, "model": "haiku"})).unwrap();
    let claude = next(&mut rx, &["created", "error"]).await;
    let claude_sid = claude["sid"].as_str().unwrap().to_owned();
    for op in [json!({"op": "set_codex_model", "sid": claude_sid, "model": "gpt-6-luna"}), json!({"op": "set_codex_effort", "sid": claude_sid, "effort": "low"})] {
        ops.send(op.clone()).unwrap();
        let got = next(&mut rx, &["codex_settings", "error"]).await;
        assert!(got["data"]["error"].is_string(), "{op} was taken: {got}");
    }
    assert_eq!(registry.get(&claude_sid).unwrap().info().await.unwrap().meta.model.as_deref(), Some("haiku"));

    // The models of an account: the answer always comes (the stand-in program gives none, so it carries an error), and no account is refused.
    ops.send(json!({"op": "codex_models", "account": ""})).unwrap();
    let got = next(&mut rx, &["codex_models"]).await;
    assert!(got["data"]["error"].is_string(), "{got}");
    ops.send(json!({"op": "codex_models", "account": codex_id})).unwrap();
    let got = next(&mut rx, &["codex_models"]).await;
    assert_eq!(got["data"]["account"], json!(codex_id));
    assert!(got["data"]["models"].is_array());
}
