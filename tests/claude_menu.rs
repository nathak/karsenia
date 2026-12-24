//! The model menu of a Claude chat: what the program answers to `initialize` is what is offered, and an effort is changed in the
//! running program, or by starting it again when it refuses.
use std::time::Duration;

use tenrec::server::{start, Config};

const FAKE: &str = env!("CARGO_BIN_EXE_fake-claude");

async fn until(rx: &mut tokio::sync::broadcast::Receiver<tenrec::session::Envelope>, kind: &str, state: Option<&str>) {
    loop {
        let got = tokio::time::timeout(Duration::from_secs(8), rx.recv()).await.expect("timed out").unwrap();
        if got.kind == kind && state.is_none_or(|s| got.data["state"] == s) {
            return;
        }
    }
}

#[tokio::test]
async fn the_menu_shows_what_the_program_offers_and_the_effort_is_kept() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let models = r#"{"models":[{"value":"default","resolvedModel":"claude-sonnet-5-6"},{"value":"sonnet","resolvedModel":"claude-sonnet-5-6","displayName":"Sonnet 5.6","supportedEffortLevels":["low","high"]}]}"#;
    let scenario = format!(
        "{{\"$reply\":\"initialize\",\"response\":{models}}}\n{{\"$wait\":\"user\"}}\n{{\"type\":\"result\",\"subtype\":\"success\",\"is_error\":false}}\n{{\"$reply\":\"apply_flag_settings\",\"response\":{{}}}}\n{{\"$reply\":\"apply_flag_settings\",\"error\":\"unsupported\"}}\n"
    );
    std::fs::write(root.join("scenario.jsonl"), scenario).unwrap();
    let log = root.join("fake.log");
    let wrapper = root.join("claude");
    std::fs::write(&wrapper, format!("#!/bin/sh\nFAKE_SCENARIO='{}' FAKE_LOG='{}' exec '{}' \"$@\"\n", root.join("scenario.jsonl").display(), log.display(), FAKE)).unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&wrapper, std::fs::Permissions::from_mode(0o755)).unwrap();
    let project = root.join("p");
    std::fs::create_dir_all(&project).unwrap();
    let server = start(Config { port: 0, data_dir: root.join("data"), bin: Some(wrapper.display().to_string()), mcp_bin: None, extract: Default::default(), propose: Default::default(), sched: Default::default() }).await.unwrap();
    let chat = server.registry.create_in(project.to_str().unwrap(), None, None, false, None).unwrap();
    let meta = || async { chat.info().await.unwrap().meta };
    assert!(server.registry.claude_menu(&meta().await).efforts.is_empty(), "aliases until the program has said");

    let (_, mut rx) = chat.subscribe(0).await.unwrap();
    chat.send("one".into(), vec![]).await.unwrap();
    until(&mut rx, "state", Some("idle")).await;
    let menu = server.registry.claude_menu(&meta().await);
    assert_eq!((menu.label.as_str(), menu.rows[0].label.as_str(), menu.efforts.join(",").as_str()), ("Sonnet 5.6", "Sonnet 5.6", ""), "the default has no effort list here");
    chat.set_model(None).await.unwrap();

    chat.set_effort(Some("low".into())).await.unwrap();
    assert_eq!(meta().await.effort.as_deref(), Some("low"));
    chat.set_effort(Some("high".into())).await.unwrap();
    assert_eq!(meta().await.effort.as_deref(), Some("high"));
    let text = std::fs::read_to_string(&log).unwrap();
    let starts: Vec<&str> = text.lines().filter(|l| l.starts_with("ARGV ")).collect();
    assert_eq!(starts.len(), 1, "no new process until the next message of an unnamed chat: {text}");
    chat.send("two".into(), vec![]).await.unwrap();
    until(&mut rx, "state", Some("idle")).await;
    for _ in 0..100 {
        if std::fs::read_to_string(&log).unwrap_or_default().contains("--effort high") {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(std::fs::read_to_string(&log).unwrap().contains("--effort high"), "the new process starts with the refused level");
    chat.stop();
}
