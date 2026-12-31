//! Switching a chat to the other kind: a new chat in the same folder with the narrowest rights, the old words as a text for its
//! message box, nothing sent, and the old chat left as it is. One test (it sets the variable that names the program).
#![cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::time::Duration;

use tenrec::accounts::AccountKind;
use tenrec::claude::perm::PermMode;
use tenrec::codex::engine::{Approvals, Engine, Sandbox};
use tenrec::engine_switch::SwitchRights;
use tenrec::server::{start, Config};
use tenrec::view::i18n::Lang;

fn program(path: &std::path::Path, text: &str) -> String {
    std::fs::write(path, text).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path.display().to_string()
}

async fn idle(rx: &mut tokio::sync::broadcast::Receiver<tenrec::session::Envelope>) {
    loop {
        let got = tokio::time::timeout(Duration::from_secs(8), rx.recv()).await.expect("an event in time").unwrap();
        if got.kind == "state" && got.data["state"] != "running" {
            return;
        }
    }
}

#[tokio::test]
async fn a_switch_makes_a_new_chat_of_the_other_kind_and_sends_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let codex_bin = program(&root.join("codex"), "#!/bin/sh\nexit 0\n");
    // SAFETY: the only test of this file, and nothing else is running yet.
    unsafe {
        std::env::set_var("TENREC_CODEX", &codex_bin);
    }
    let scenario = root.join("say.jsonl");
    std::fs::write(&scenario, concat!(
        "{\"$wait\":\"user\"}\n",
        "{\"type\":\"system\",\"subtype\":\"init\",\"session_id\":\"S1\"}\n",
        "{\"type\":\"assistant\",\"parent_tool_use_id\":null,\"message\":{\"id\":\"m1\",\"role\":\"assistant\",\"content\":[{\"type\":\"text\",\"text\":\"the answer\"}]}}\n",
        "{\"type\":\"result\",\"subtype\":\"success\",\"is_error\":false}\n",
    )).unwrap();
    let claude_bin = program(&root.join("claude"), &format!("#!/bin/sh\nFAKE_SCENARIO='{}' exec '{}' \"$@\"\n", scenario.display(), env!("CARGO_BIN_EXE_fake-claude")));
    let project = root.join("p");
    std::fs::create_dir_all(&project).unwrap();
    let server = start(Config { port: 0, data_dir: root.join("data"), bin: Some(claude_bin), mcp_bin: None, extract: Default::default(), propose: Default::default(), sched: Default::default() }).await.unwrap();
    let registry = server.registry.clone();
    let codex = registry.add_account("Codex Work", AccountKind::Codex).unwrap();
    let claude = registry.add_account("Work", AccountKind::Claude).unwrap();
    let (codex, claude) = (codex.id.as_str().to_owned(), claude.id.as_str().to_owned());

    let old = registry.create_in_mode(project.to_str().unwrap(), None, None, false, None, PermMode::AcceptEdits).unwrap();
    assert!(registry.switch_engine(&old.sid, Some(&codex), SwitchRights::narrowest(true), Lang::En).await.is_err(), "nothing was said yet");
    let (_, mut rx) = old.subscribe(0).await.unwrap();
    old.send("the question".into(), vec![]).await.unwrap();
    idle(&mut rx).await;

    for wrong in [None, Some(claude.as_str())] {
        assert!(registry.switch_engine(&old.sid, wrong, SwitchRights::narrowest(true), Lang::En).await.is_err(), "{wrong:?}");
    }
    assert_eq!(registry.list().await.len(), 1);

    let (new, text) = registry.switch_engine(&old.sid, Some(&codex), SwitchRights::narrowest(true), Lang::En).await.unwrap();
    assert!(text.contains("> the question") && text.contains("[Claude]\n> the answer"), "{text}");
    let meta = new.info().await.unwrap().meta;
    assert_eq!(meta.engine, Engine::Codex { thread_id: None, sandbox: Sandbox::ReadOnly, model: None, network: false, effort: None, approvals: Approvals::Never });
    assert_eq!(meta.cwd, project);
    assert!(new.subscribe(0).await.unwrap().0.iter().all(|e| e.kind != "user"), "nothing is sent");
    assert_eq!(old.subscribe(0).await.unwrap().0.iter().filter(|e| e.kind == "user").count(), 1);
    let kept = old.info().await.unwrap().meta;
    assert!(kept.engine.is_claude() && kept.permission_mode == PermMode::AcceptEdits);

    // And back: what was written to the Codex chat goes to a Claude chat in the default permission mode.
    let (_, mut rx) = new.subscribe(0).await.unwrap();
    new.send("asked of codex".into(), vec![]).await.unwrap();
    idle(&mut rx).await;
    assert!(registry.switch_engine(&new.sid, Some(&codex), SwitchRights::narrowest(false), Lang::En).await.is_err(), "a Codex account runs no Claude chat");
    let (back, text) = registry.switch_engine(&new.sid, None, SwitchRights::narrowest(false), Lang::En).await.unwrap();
    assert!(text.contains("with Codex") && text.contains("> asked of codex"), "{text}");
    let meta = back.info().await.unwrap().meta;
    assert!(meta.engine.is_claude() && meta.account.is_none());
    assert_eq!(meta.permission_mode, PermMode::Default);

    // Picked rights go to the new chat as picked; skipping every check and the other kind's rights make no chat.
    let count = registry.list().await.len();
    for wrong in [SwitchRights::Claude(PermMode::Default), SwitchRights::Claude(PermMode::Bypass)] {
        assert!(registry.switch_engine(&old.sid, Some(&codex), wrong, Lang::En).await.is_err(), "{wrong:?}");
    }
    assert!(registry.switch_engine(&new.sid, None, SwitchRights::Claude(PermMode::Bypass), Lang::En).await.is_err());
    assert_eq!(registry.list().await.len(), count);
    let wide = SwitchRights::Codex { sandbox: Sandbox::WorkspaceWrite, network: true, approvals: Approvals::OnRequest };
    let (chat, _) = registry.switch_engine(&old.sid, Some(&codex), wide, Lang::En).await.unwrap();
    assert_eq!(chat.info().await.unwrap().meta.engine, Engine::Codex { thread_id: None, sandbox: Sandbox::WorkspaceWrite, model: None, network: true, effort: None, approvals: Approvals::OnRequest });
    let (chat, _) = registry.switch_engine(&new.sid, None, SwitchRights::Claude(PermMode::AcceptEdits), Lang::En).await.unwrap();
    assert_eq!(chat.info().await.unwrap().meta.permission_mode, PermMode::AcceptEdits);
}
