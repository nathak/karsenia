//! `artifact_preview` {sid, kind, text, title?}: a page asks to see a piece of what a chat wrote (a fenced block, a file) as an artifact. The
//! answer is an `artifact` message with the address to put in a frame. Nothing is run or read here: the text is only stored and served.
use serde_json::{json, Value};
use tokio::sync::mpsc::UnboundedSender;

use super::{plain, AppState};
use crate::artifact::Kind;

pub(crate) fn handle(state: &AppState, op: &Value, out: &UnboundedSender<String>) {
    let fail = |message: String| {
        let _ = out.send(plain("error", None, json!({"message": message})));
    };
    if state.art_port == 0 {
        return fail("the artifact server is off".into());
    }
    let (Some(kind), Some(text)) = (op["kind"].as_str().and_then(|k| Kind::try_from(k).ok()), op["text"].as_str()) else {
        return fail("an artifact needs a kind (html, svg or mermaid) and text".into());
    };
    let sid = op["sid"].as_str().unwrap_or_default();
    let title = op["title"].as_str().unwrap_or_default();
    match state.artifacts.put(sid, title, kind, text) {
        Ok(art) => {
            let _ = out.send(plain("artifact", Some(sid), json!({"id": art.id, "kind": art.kind, "title": art.title, "url": format!("http://127.0.0.1:{}/a/{}", state.art_port, art.id), "req": op["req"]})));
        }
        Err(refused) => fail(refused.to_string()),
    }
}
