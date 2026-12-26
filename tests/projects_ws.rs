//! Projects over the WebSocket: each listed chat names its project, the rows come with the list, and a rename, pin or fold is kept in
//! `projects.json`, told to every page, and refused when it asks for nothing real.
#![allow(clippy::result_large_err)]
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use tenrec::server::{start, Config, Running};
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::tungstenite::Message;

const FAKE: &str = env!("CARGO_BIN_EXE_fake-claude");

struct Fx {
    _dir: tempfile::TempDir,
    server: Running,
    project: std::path::PathBuf,
    data: std::path::PathBuf,
}

async fn fixture() -> Fx {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    std::fs::write(root.join("scenario.jsonl"), "{\"$wait\":\"user\"}\n{\"type\":\"result\",\"subtype\":\"success\",\"is_error\":false}\n{\"$wait\":\"user\"}\n").unwrap();
    let wrapper = root.join("claude");
    std::fs::write(&wrapper, format!("#!/bin/sh\nFAKE_SCENARIO='{}' exec '{}' \"$@\"\n", root.join("scenario.jsonl").display(), FAKE)).unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&wrapper, std::fs::Permissions::from_mode(0o755)).unwrap();
    let project = root.join("project");
    std::fs::create_dir_all(&project).unwrap();
    let data = root.join("data");
    let server = start(Config { port: 0, data_dir: data.clone(), bin: Some(wrapper.display().to_string()), mcp_bin: None, extract: Default::default(), propose: Default::default(), sched: Default::default() }).await.unwrap();
    Fx { _dir: dir, server, project, data }
}

type Ws = tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

async fn good(fx: &Fx) -> Ws {
    let port = fx.server.addr.port();
    let mut request = format!("ws://127.0.0.1:{port}/ws").into_client_request().unwrap();
    request.headers_mut().insert("Origin", HeaderValue::from_str(&format!("http://127.0.0.1:{port}")).unwrap());
    let (mut ws, _) = tokio_tungstenite::connect_async(request).await.unwrap();
    ws.send(Message::Text(json!({"op": "auth", "token": fx.server.token}).to_string())).await.unwrap();
    ws
}

async fn next_json(ws: &mut Ws) -> Value {
    loop {
        let got = tokio::time::timeout(Duration::from_secs(8), ws.next()).await.expect("timed out").expect("closed").expect("error");
        if let Message::Text(text) = got {
            return serde_json::from_str(&text).unwrap();
        }
    }
}

/// The first `created` or `error` answer.
async fn answer(ws: &mut Ws) -> Value {
    loop {
        let got = next_json(ws).await;
        if got["kind"] == "created" || got["kind"] == "error" {
            return got;
        }
    }
}

async fn make(fx: &Fx, ws: &mut Ws, extra: Value) -> Value {
    let mut op = json!({"op": "new", "cwd": fx.project.display().to_string()});
    for (k, v) in extra.as_object().unwrap() {
        op[k] = v.clone();
    }
    ws.send(Message::Text(op.to_string())).await.unwrap();
    answer(ws).await
}



async fn event(ws: &mut Ws, kind: &str) -> Value {
    loop {
        let got = next_json(ws).await;
        if got["kind"] == kind || got["kind"] == "error" {
            return got;
        }
    }
}

async fn hello(ws: &mut Ws) -> Value {
    ws.send(Message::Text(json!({"op": "list"}).to_string())).await.unwrap();
    event(ws, "hello").await
}

#[tokio::test]
async fn chats_of_one_folder_share_a_project_and_changes_are_kept_told_and_checked() {
    let fx = fixture().await;
    let mut ws = good(&fx).await;
    let a = make(&fx, &mut ws, json!({})).await;
    let b = make(&fx, &mut ws, json!({})).await;
    assert_eq!(a["kind"], "created");
    let id = a["data"]["project"].as_str().expect("a created chat names its project").to_owned();
    assert_eq!(b["data"]["project"], json!(id));
    let got = hello(&mut ws).await;
    let chats = got["data"]["sessions"].as_array().unwrap();
    assert_eq!(chats.len(), 2);
    assert!(chats.iter().all(|c| c["project"] == json!(id)), "{got}");
    let rows = got["data"]["projects"].as_array().unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!((rows[0]["name"].as_str(), rows[0]["pinned"].clone(), rows[0]["collapsed"].clone()), (Some("project"), json!(false), json!(false)));

    // A change is told to another page too.
    let mut other = good(&fx).await;
    let _ = hello(&mut other).await;
    ws.send(Message::Text(json!({"op": "project_rename", "project": id, "name": "Site"}).to_string())).await.unwrap();
    let told = event(&mut other, "projects").await;
    assert_eq!(told["kind"], "projects", "{told}");
    assert_eq!(told["data"]["projects"][0]["name"], "Site");
    ws.send(Message::Text(json!({"op": "project_pin", "project": id, "pinned": true}).to_string())).await.unwrap();
    assert_eq!(event(&mut other, "projects").await["data"]["projects"][0]["pinned"], true);
    ws.send(Message::Text(json!({"op": "project_collapse", "project": id, "collapsed": true}).to_string())).await.unwrap();
    assert_eq!(event(&mut other, "projects").await["data"]["projects"][0]["collapsed"], true);

    // What asks for nothing real is refused, and the file stays as it was.
    let file = fx.data.join("projects.json");
    let before = std::fs::read(&file).unwrap();
    let long = "x".repeat(61);
    for bad in [
        json!({"op": "project_rename", "project": id, "name": ""}),
        json!({"op": "project_rename", "project": id, "name": long}),
        json!({"op": "project_rename", "project": id, "name": 5}),
        json!({"op": "project_pin", "project": id, "pinned": "yes"}),
        json!({"op": "project_pin", "project": "00000000", "pinned": true}),
        json!({"op": "project_collapse", "project": "not-hex!", "collapsed": true}),
        json!({"op": "project_collapse", "project": 7, "collapsed": true}),
    ] {
        ws.send(Message::Text(bad.to_string())).await.unwrap();
        assert_eq!(event(&mut ws, "error").await["kind"], "error", "{bad} was taken");
    }
    assert_eq!(std::fs::read(&file).unwrap(), before);
    let got = hello(&mut ws).await;
    assert_eq!(got["data"]["projects"][0]["name"], "Site");
    assert_eq!(got["data"]["projects"][0]["collapsed"], true);
}

#[tokio::test]
async fn a_page_that_only_connects_gets_the_projects_too() {
    let fx = fixture().await;
    let mut ws = good(&fx).await;
    let id = make(&fx, &mut ws, json!({})).await["data"]["project"].clone();
    let mut fresh = good(&fx).await;
    let got = event(&mut fresh, "hello").await;
    assert_eq!(got["data"]["sessions"][0]["project"], id, "{got}");
    assert_eq!(got["data"]["projects"][0]["id"], id, "{got}");
}
