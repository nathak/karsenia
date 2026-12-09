//! Making a Codex chat through the "new" request (what the web page and any other client send): the fields that belong to a Claude chat
//! are refused beside `"engine": "codex"`, a Codex account is not taken by the Claude path, and a good request makes a Codex chat with the
//! sandbox it asked for (read-only when it said nothing). One test (it sets the variable that names the program).
#![cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::time::Duration;

use serde_json::{json, Value};
use tenrec::accounts::AccountKind;
use tenrec::server::{local, start, Config};

async fn answer(rx: &mut tokio::sync::mpsc::UnboundedReceiver<String>) -> Value {
    loop {
        let line = tokio::time::timeout(Duration::from_secs(8), rx.recv()).await.expect("timed out").expect("closed");
        let got: Value = serde_json::from_str(&line).unwrap();
        if got["kind"] == "created" || got["kind"] == "error" {
            return got;
        }
    }
}

#[tokio::test]
async fn a_new_request_makes_a_codex_chat_only_when_it_asks_for_nothing_of_claude() {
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
    let claude = registry.add_account("Work", AccountKind::Claude).unwrap();
    let (ops, mut rx) = local(registry.clone());
    let cwd = project.display().to_string();
    let codex_id = codex.id.as_str().to_owned();
    let ask = |extra: Value| {
        let mut op = json!({"op": "new", "cwd": cwd});
        for (k, v) in extra.as_object().unwrap() {
            op[k] = v.clone();
        }
        ops.send(op).unwrap();
    };

    let refused = [
        json!({"engine": "codex"}),
        json!({"engine": "codex", "account": codex_id, "model": "a b"}),
        json!({"engine": "codex", "account": codex_id, "model": "--model x"}),
        json!({"engine": "codex", "account": codex_id, "model": 7}),
        json!({"engine": "codex", "account": codex_id, "permission": "plan"}),
        json!({"engine": "codex", "account": codex_id, "confirm_bypass": true}),
        json!({"engine": "codex", "account": codex_id, "worktree": true}),
        json!({"engine": "codex", "account": codex_id, "container": true}),
        json!({"engine": "codex", "account": codex_id, "provider": "p"}),
        json!({"engine": "codex", "account": codex_id, "sandbox": "danger-full-access"}),
        json!({"engine": "codex", "account": codex_id, "sandbox": 7}),
        json!({"engine": "codex", "account": claude.id.as_str()}),
        json!({"engine": "gpt", "account": codex_id}),
        json!({"engine": 5}),
        // The Claude path never takes a Codex account.
        json!({"account": codex_id}),
        json!({"engine": "claude", "account": codex_id}),
    ];
    for extra in refused {
        ask(extra.clone());
        let got = answer(&mut rx).await;
        assert_eq!(got["kind"], "error", "{extra} was taken: {got}");
    }
    assert!(registry.list().await.is_empty(), "no chat was made by any of them");

    // A good request: read-only when no sandbox is named, then the one asked for.
    ask(json!({"engine": "codex", "account": codex_id, "name": "Review"}));
    let got = answer(&mut rx).await;
    assert_eq!(got["kind"], "created", "{got}");
    assert_eq!(got["data"]["engine"], json!({"program": "codex", "sandbox": "read-only"}));
    assert_eq!(got["data"]["title"], "Review");
    ask(json!({"engine": "codex", "account": codex_id, "sandbox": "workspace-write"}));
    let got = answer(&mut rx).await;
    assert_eq!(got["kind"], "created", "{got}");
    assert_eq!(got["data"]["engine"]["sandbox"], "workspace-write");
    // The model is a name from the program's list: given, it is kept in the chat's file; "default" is no model at all.
    ask(json!({"engine": "codex", "account": codex_id, "model": "gpt-6-luna"}));
    let got = answer(&mut rx).await;
    assert_eq!(got["kind"], "created", "{got}");
    assert_eq!(got["data"]["engine"], json!({"program": "codex", "sandbox": "read-only", "model": "gpt-6-luna"}));
    ask(json!({"engine": "codex", "account": codex_id, "model": "default"}));
    let got = answer(&mut rx).await;
    assert_eq!(got["data"]["engine"], json!({"program": "codex", "sandbox": "read-only"}));
    // The network is off unless the request says true, and anything but a boolean is refused.
    ask(json!({"engine": "codex", "account": codex_id, "network": true}));
    let got = answer(&mut rx).await;
    assert_eq!(got["data"]["engine"], json!({"program": "codex", "sandbox": "read-only", "network": true}));
    ask(json!({"engine": "codex", "account": codex_id, "network": "yes"}));
    assert_eq!(answer(&mut rx).await["kind"], "error");
    // Whether the program may ask for what the sandbox forbids: never unless the request says "on-request".
    ask(json!({"engine": "codex", "account": codex_id, "approvals": "on-request"}));
    let got = answer(&mut rx).await;
    assert_eq!(got["data"]["engine"], json!({"program": "codex", "sandbox": "read-only", "approvals": "on-request"}));
    for bad in [json!("always"), json!(true), json!(1)] {
        ask(json!({"engine": "codex", "account": codex_id, "approvals": bad}));
        assert_eq!(answer(&mut rx).await["kind"], "error");
    }
    ask(json!({"engine": null, "model": "haiku"}));
    assert_eq!(answer(&mut rx).await["kind"], "created", "an ordinary request still makes an ordinary chat");
    let list = registry.list().await;
    assert_eq!(list.iter().filter(|i| i.meta.engine.is_codex()).count(), 6);
    assert_eq!(list.len(), 7);
    // What a Codex chat was made with is not remembered for the next form of the folder.
    assert!(!registry.project_defaults(&cwd, None).to_string().contains("workspace-write"));
}
