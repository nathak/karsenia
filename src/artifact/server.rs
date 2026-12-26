//! The artifact server: its own loopback port (so its pages are another origin than the app's page, which holds the token in its storage),
//! two kinds of path (`/a/<id>` and the Mermaid library), no token, no API. Every page of it answers with a header that makes the document
//! sandboxed and shuts the network, so what a model wrote can draw and run but can neither read the app nor send anything out.
use std::net::SocketAddr;
use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::Router;
use serde::Deserialize;

use super::{Kind, Store};

const MERMAID: &[u8] = include_bytes!("../../ui/vendor/mermaid.min.js");
const MERMAID_INIT: &str = "mermaid.initialize({ startOnLoad: true, securityLevel: 'strict', theme: 'neutral' })";

#[derive(Clone)]
struct Shared {
    store: Arc<Store>,
    port: u16,
    /// The port of the app's own page, which may put an artifact in a frame (None: nobody may).
    parent: Option<u16>,
}

/// Starts the server and says which port it got.
pub async fn start(store: Arc<Store>, parent: Option<u16>) -> std::io::Result<u16> {
    let listener = tokio::net::TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], 0))).await?;
    let port = listener.local_addr()?.port();
    let app = Router::new().route("/a/:id", get(page)).route("/lib/mermaid.js", get(lib)).route("/lib/mermaid-init.js", get(init)).with_state(Shared { store, port, parent });
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    Ok(port)
}

/// The header that makes a page of this server harmless. `scripts` is whether the page's own scripts may run (an HTML page the person left
/// them on for; a diagram always, as its script is the library's own).
pub fn csp(kind: Kind, scripts: bool, parent: Option<u16>) -> String {
    let ancestors = match parent {
        Some(p) => format!("http://127.0.0.1:{p} http://localhost:{p}"),
        None => "'none'".to_owned(),
    };
    let sandbox = if scripts && kind != Kind::Markdown { "sandbox allow-scripts" } else { "sandbox" };
    let script = match (kind, scripts) {
        (Kind::Mermaid, _) => "script-src 'self'",
        (Kind::Html, true) => "script-src 'unsafe-inline'",
        _ => "script-src 'none'",
    };
    format!("{sandbox}; default-src 'none'; {script}; style-src 'unsafe-inline'; img-src data: blob:; font-src data:; connect-src 'none'; frame-src 'none'; object-src 'none'; form-action 'none'; base-uri 'none'; frame-ancestors {ancestors}")
}

/// A text as the content of an HTML element or attribute.
pub(super) fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn wrapper(title: &str, diagram: &str) -> String {
    format!("<!doctype html><meta charset=\"utf-8\"><title>{}</title><body style=\"margin:16px;font-family:system-ui,sans-serif\"><pre class=\"mermaid\">{}</pre><script src=\"/lib/mermaid.js\"></script><script src=\"/lib/mermaid-init.js\"></script>", escape(title), escape(diagram))
}

fn headers(parent: Option<u16>, kind: Option<Kind>, scripts: bool, content_type: &'static str) -> HeaderMap {
    let mut h = HeaderMap::new();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static(content_type));
    if let Ok(v) = HeaderValue::from_str(&csp(kind.unwrap_or(Kind::Svg), scripts && kind.is_some(), parent)) {
        h.insert(header::CONTENT_SECURITY_POLICY, v);
    }
    h.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    h.insert(header::REFERRER_POLICY, HeaderValue::from_static("no-referrer"));
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    h.insert("permissions-policy", HeaderValue::from_static("camera=(), microphone=(), geolocation=(), payment=(), usb=(), clipboard-read=(), clipboard-write=()"));
    h
}

fn host_ok(headers: &HeaderMap, port: u16) -> bool {
    crate::server::auth::host_ok(headers, port)
}

#[derive(Deserialize)]
struct Q {
    /// `js=0`: an HTML page is shown with its scripts off.
    js: Option<String>,
}

async fn page(State(s): State<Shared>, Path(id): Path<String>, Query(q): Query<Q>, request: HeaderMap) -> Response {
    if !host_ok(&request, s.port) {
        return (StatusCode::MISDIRECTED_REQUEST, "wrong host").into_response();
    }
    let Some(art) = s.store.get(&id) else { return StatusCode::NOT_FOUND.into_response() };
    let scripts = q.js.as_deref() != Some("0");
    let (kind_type, body) = match art.kind {
        Kind::Html => ("text/html; charset=utf-8", art.text),
        Kind::Svg => ("image/svg+xml", art.text),
        Kind::Mermaid => ("text/html; charset=utf-8", wrapper(&art.title, &art.text)),
        Kind::Markdown => ("text/html; charset=utf-8", super::markdown::page(&art.title, &art.text)),
    };
    (headers(s.parent, Some(art.kind), scripts, kind_type), body).into_response()
}

async fn lib(State(s): State<Shared>, request: HeaderMap) -> Response {
    if !host_ok(&request, s.port) {
        return (StatusCode::MISDIRECTED_REQUEST, "wrong host").into_response();
    }
    (headers(s.parent, None, false, "text/javascript; charset=utf-8"), MERMAID).into_response()
}

async fn init(State(s): State<Shared>, request: HeaderMap) -> Response {
    if !host_ok(&request, s.port) {
        return (StatusCode::MISDIRECTED_REQUEST, "wrong host").into_response();
    }
    (headers(s.parent, None, false, "text/javascript; charset=utf-8"), MERMAID_INIT).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_is_sandboxed_with_the_network_shut_and_only_what_it_needs_allowed() {
        for kind in [Kind::Html, Kind::Svg, Kind::Mermaid, Kind::Markdown] {
            let c = csp(kind, true, Some(7000));
            assert!(c.starts_with("sandbox"), "{c}");
            assert!(!c.contains("allow-same-origin") && !c.contains("allow-top-navigation") && !c.contains("allow-popups") && !c.contains("allow-forms"), "{c}");
            assert!(c.contains("default-src 'none'") && c.contains("connect-src 'none'") && c.contains("form-action 'none'") && c.contains("base-uri 'none'"), "{c}");
            assert!(c.contains("frame-ancestors http://127.0.0.1:7000 http://localhost:7000"), "{c}");
        }
        assert!(csp(Kind::Html, true, None).contains("sandbox allow-scripts") && csp(Kind::Html, true, None).contains("frame-ancestors 'none'"));
        assert!(!csp(Kind::Html, false, None).contains("allow-scripts") && csp(Kind::Html, false, None).contains("script-src 'none'"));
        assert!(!csp(Kind::Svg, true, None).contains("script-src 'unsafe-inline'"));
        assert!(!csp(Kind::Markdown, true, None).contains("allow-scripts") && csp(Kind::Markdown, true, None).contains("script-src 'none'"));
        assert!(csp(Kind::Mermaid, false, None).contains("script-src 'self'"));
    }

    #[test]
    fn a_diagram_goes_into_the_page_as_text_only() {
        let w = wrapper("a<b", "A-->B; <img src=x onerror=alert(1)>");
        assert!(w.contains("&lt;img src=x onerror=alert(1)&gt;") && !w.contains("<img") && w.contains("<title>a&lt;b</title>"));
    }
}
