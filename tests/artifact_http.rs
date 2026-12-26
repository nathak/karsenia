//! Artifacts over the WebSocket and their own server: a page asks to see a piece of text as an artifact and gets an address; the address
//! answers with a header that sandboxes it, the app's page may frame it, and nothing else of the app is reachable on that port.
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
}

async fn fixture() -> Fx {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    std::fs::write(root.join("scenario.jsonl"), "{\"$wait\":\"user\"}\n{\"type\":\"result\",\"subtype\":\"success\",\"is_error\":false}\n{\"$wait\":\"user\"}\n").unwrap();
    let wrapper = root.join("claude");
    std::fs::write(&wrapper, format!("#!/bin/sh\nFAKE_SCENARIO='{}' exec '{}' \"$@\"\n", root.join("scenario.jsonl").display(), FAKE)).unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&wrapper, std::fs::Permissions::from_mode(0o755)).unwrap();
    let data = root.join("data");
    let server = start(Config { port: 0, data_dir: data, bin: Some(wrapper.display().to_string()), mcp_bin: None, extract: Default::default(), propose: Default::default(), sched: Default::default() }).await.unwrap();
    Fx { _dir: dir, server }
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

async fn ask(ws: &mut Ws, op: Value) -> Value {
    ws.send(Message::Text(op.to_string())).await.unwrap();
    loop {
        let got = next_json(ws).await;
        if matches!(got["kind"].as_str(), Some("artifact" | "error")) {
            return got;
        }
    }
}

#[tokio::test]
async fn an_artifact_is_served_on_its_own_port_sandboxed_and_nothing_else_of_the_app_is() {
    let fx = fixture().await;
    let mut ws = good(&fx).await;
    let http = reqwest::Client::new();

    let html = ask(&mut ws, json!({"op": "artifact_preview", "sid": "s1", "kind": "html", "title": "Hi\nsecond", "text": "<h1>hello</h1><script>1</script>"})).await;
    assert_eq!(html["kind"], "artifact", "{html}");
    let url = html["data"]["url"].as_str().unwrap().to_owned();
    assert_eq!((html["data"]["title"].as_str(), html["data"]["kind"].as_str()), (Some("Hi"), Some("html")));
    let art_port: u16 = url.split(':').nth(2).unwrap().split('/').next().unwrap().parse().unwrap();
    assert_ne!(art_port, fx.server.addr.port(), "its own origin");

    let got = http.get(&url).send().await.unwrap();
    assert_eq!(got.status(), 200);
    let csp = got.headers()["content-security-policy"].to_str().unwrap().to_owned();
    assert!(csp.starts_with("sandbox allow-scripts;") && csp.contains("connect-src 'none'") && !csp.contains("allow-same-origin"), "{csp}");
    assert_eq!(got.headers()["x-content-type-options"], "nosniff");
    assert!(got.text().await.unwrap().contains("<h1>hello</h1>"));
    // Scripts off: the same page with a header that allows none.
    let off = http.get(format!("{url}?js=0")).send().await.unwrap();
    let csp = off.headers()["content-security-policy"].to_str().unwrap().to_owned();
    assert!(csp.starts_with("sandbox;") && csp.contains("script-src 'none'"), "{csp}");

    let svg = ask(&mut ws, json!({"op": "artifact_preview", "sid": "s1", "kind": "svg", "text": "<svg xmlns='http://www.w3.org/2000/svg'/>"})).await;
    let got = http.get(svg["data"]["url"].as_str().unwrap()).send().await.unwrap();
    assert_eq!(got.headers()["content-type"], "image/svg+xml");
    let mermaid = ask(&mut ws, json!({"op": "artifact_preview", "sid": "s1", "kind": "mermaid", "text": "graph TD; A-->B"})).await;
    let page = http.get(mermaid["data"]["url"].as_str().unwrap()).send().await.unwrap().text().await.unwrap();
    assert!(page.contains("/lib/mermaid.js") && page.contains("A--&gt;B"));
    let lib = http.get(format!("http://127.0.0.1:{art_port}/lib/mermaid.js")).send().await.unwrap();
    assert_eq!(lib.status(), 200);
    let md = ask(&mut ws, json!({"op": "artifact_preview", "sid": "s1", "kind": "markdown", "text": "# Head\n\n<script>1</script> [out](https://e.example)"})).await;
    let got = http.get(md["data"]["url"].as_str().unwrap()).send().await.unwrap();
    assert_eq!(got.headers()["content-type"], "text/html; charset=utf-8");
    let csp = got.headers()["content-security-policy"].to_str().unwrap().to_owned();
    assert!(csp.starts_with("sandbox;") && !csp.contains("allow-scripts"), "{csp}");
    let page = got.text().await.unwrap();
    assert!(page.contains("<h1>Head</h1>") && !page.contains("<script") && !page.contains("href="), "{page}");

    // Nothing else of the app lives there, and a wrong Host is refused.
    for path in ["/", "/ws", "/api/file?sid=s1&path=x", "/a/nope", "/a/"] {
        assert_eq!(http.get(format!("http://127.0.0.1:{art_port}{path}")).send().await.unwrap().status(), 404, "{path}");
    }
    assert_eq!(http.get(&url).header("Host", "evil.example:80").send().await.unwrap().status(), 421);

    // The app's page may frame the artifact server and no other.
    let main = http.get(format!("http://127.0.0.1:{}/", fx.server.addr.port())).send().await.unwrap();
    let csp = main.headers()["content-security-policy"].to_str().unwrap().to_owned();
    assert!(csp.contains(&format!("frame-src http://127.0.0.1:{art_port} http://localhost:{art_port}")), "{csp}");

    // Refused: no kind, no text, too big.
    for op in [json!({"op": "artifact_preview", "kind": "js", "text": "x"}), json!({"op": "artifact_preview", "kind": "html"}), json!({"op": "artifact_preview", "kind": "html", "text": "x".repeat(600 * 1024)})] {
        assert_eq!(ask(&mut ws, op).await["kind"], "error");
    }
}

#[tokio::test]
async fn a_file_of_the_project_is_previewed_and_nothing_outside_it() {
    let fx = fixture().await;
    let root = fx._dir.path().canonicalize().unwrap();
    let project = root.join("project");
    std::fs::create_dir_all(&project).unwrap();
    std::fs::write(project.join("page.html"), "<h1>from disk</h1>").unwrap();
    std::fs::write(project.join("x.svg"), "<svg xmlns='http://www.w3.org/2000/svg'/>").unwrap();
    std::fs::write(project.join("note.txt"), "x").unwrap();
    std::fs::write(project.join(".env"), "KEY=1").unwrap();
    std::fs::write(project.join("big.html"), "x".repeat(600 * 1024)).unwrap();
    std::fs::write(root.join("outside.html"), "secret").unwrap();
    std::os::unix::fs::symlink(root.join("outside.html"), project.join("out.html")).unwrap();
    std::os::unix::fs::symlink(project.join(".env"), project.join("link.html")).unwrap();
    let fifo = std::ffi::CString::new(project.join("f.html").to_str().unwrap()).unwrap();
    assert_eq!(unsafe { libc::mkfifo(fifo.as_ptr(), 0o600) }, 0);

    let mut ws = good(&fx).await;
    ws.send(Message::Text(json!({"op": "new", "cwd": project.display().to_string()}).to_string())).await.unwrap();
    let sid = loop {
        let got = next_json(&mut ws).await;
        if let Some(sid) = got["sid"].as_str() {
            break sid.to_owned();
        }
    };

    let page = ask(&mut ws, json!({"op": "artifact_file", "sid": sid, "path": "page.html", "req": 7})).await;
    assert_eq!((page["kind"].as_str(), page["data"]["req"].as_u64(), page["data"]["kind"].as_str(), page["data"]["title"].as_str()), (Some("artifact"), Some(7), Some("html"), Some("page.html")), "{page}");
    let body = reqwest::Client::new().get(page["data"]["url"].as_str().unwrap()).send().await.unwrap().text().await.unwrap();
    assert_eq!(body, "<h1>from disk</h1>");
    let svg = ask(&mut ws, json!({"op": "artifact_file", "sid": sid, "path": project.join("x.svg").display().to_string()})).await;
    assert_eq!(svg["data"]["kind"], "svg", "{svg}");

    for path in ["../outside.html", "out.html", "link.html", "f.html", "big.html", "note.txt", ".env", "gone.html"] {
        let got = ask(&mut ws, json!({"op": "artifact_file", "sid": sid, "path": path})).await;
        assert_eq!(got["kind"], "error", "{path}: {got}");
    }
    let got = ask(&mut ws, json!({"op": "artifact_file", "sid": "nope", "path": "page.html"})).await;
    assert_eq!(got["kind"], "error", "{got}");
}

