//! A chat against a real, older `claude` (needs no login and no network: the API address is a closed port, so a turn never answers; what is
//! checked is that the program starts, says its `init`, and that the options it does not have are left out). Run on purpose, once per
//! version, with the program installed by `npm i --ignore-scripts @anthropic-ai/claude-code@<version>`:
//!   TENREC_OLD_CLAUDE=/path/node_modules/.bin/claude cargo test --test live_old_cli -- --ignored
use std::time::Duration;

use tenrec::server::{start, Config};

#[tokio::test]
#[ignore = "uses an older real claude; run with TENREC_OLD_CLAUDE=<path> and --ignored"]
async fn an_older_claude_starts_a_named_chat_and_says_its_init() {
    let Some(bin) = std::env::var_os("TENREC_OLD_CLAUDE") else { panic!("these tests use a real older claude: set TENREC_OLD_CLAUDE to its path") };
    // The inherited marker of a running Claude Code would make a newer program refuse to start inside it; the dead address keeps it offline.
    std::env::remove_var("CLAUDECODE");
    std::env::set_var("ANTHROPIC_BASE_URL", "http://127.0.0.1:9");
    std::env::set_var("ANTHROPIC_API_KEY", "x");
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let project = root.join("p");
    std::fs::create_dir_all(&project).unwrap();
    std::env::set_var("CLAUDE_CONFIG_DIR", root.join("cfg"));
    let server = start(Config { port: 0, data_dir: root.join("data"), bin: Some(bin.to_string_lossy().into_owned()), mcp_bin: None, extract: Default::default(), propose: Default::default(), sched: Default::default() }).await.unwrap();
    let chat = server.registry.create_in(project.to_str().unwrap(), None, None, false, None).unwrap();
    let (_, mut rx) = chat.subscribe(0).await.unwrap();
    // A named chat starts with `--name`, which the older programs do not have.
    chat.rename("old program".into()).await.unwrap();
    chat.send("hello".into(), vec![]).await.unwrap();
    let mut told = Vec::new();
    let init = loop {
        let got = tokio::time::timeout(Duration::from_secs(60), rx.recv()).await.expect("no init in time").unwrap();
        match (got.kind.as_str(), got.data["type"].as_str()) {
            ("error", _) if got.data["compat"].is_string() => told.push(got.data["compat"].as_str().unwrap().to_owned()),
            ("state", _) if got.data["state"] == "exited" => panic!("the chat ended: {told:?}"),
            ("claude", Some("system")) if got.data["subtype"] == "init" => break got.data.clone(),
            _ => {}
        }
    };
    eprintln!("VERSION {} left out {told:?}", init["claude_code_version"].as_str().unwrap_or("(none)"));
    assert!(init["session_id"].is_string());
}
