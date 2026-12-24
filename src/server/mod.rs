//! The HTTP and WebSocket server: static UI files, one WebSocket for everything a conversation needs, a path-checked image endpoint.
//! It binds 127.0.0.1 only and every request must carry the run's token (see `auth`).
pub mod account_ops;
pub mod artifact_ops;
pub mod cost_ops;
pub mod auth;
pub mod files;
pub mod mcp_host;
pub mod fs_ops;
pub mod memory_ops;
pub mod project_fs;
pub mod project_ops;
pub mod provider_ops;
pub mod sched_ops;
pub mod skill_ops;
#[cfg(unix)]
pub mod term_ops;
#[cfg(not(unix))]
#[path = "term_ops_stub.rs"]
pub mod term_ops;
pub mod wt_ops;

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Query, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::middleware;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::Router;
use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;
use serde_json::{json, Value};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

use crate::claude::protocol::Image;
use crate::index::SearchQuery;
use crate::random_hex;
use crate::registry::Registry;

/// The biggest WebSocket message: five 5 MB images are about 35 MB in base64.
pub const MAX_WS_MESSAGE: usize = 40 * 1024 * 1024;

#[derive(Clone)]
pub struct AppState {
    pub registry: Arc<Registry>,
    pub token: Arc<String>,
    pub port: u16,
    /// The terminal tab is on (a start option, never a setting a page can change).
    pub terminal: bool,
    /// How many terminals are open in the whole app.
    pub term_slots: Arc<std::sync::atomic::AtomicUsize>,
    /// What the chats showed as artifacts, and the port of the server that serves them (0: none, as in tests).
    pub artifacts: Arc<crate::artifact::Store>,
    pub art_port: u16,
}

pub struct Config {
    /// 0 picks a free port.
    pub port: u16,
    pub data_dir: PathBuf,
    /// The `claude` program (default: TENREC_CLAUDE, else `claude`).
    pub bin: Option<String>,
    /// The program `claude` runs as the MCP server (`<exe> mcp`); None turns history search for Claude off.
    pub mcp_bin: Option<PathBuf>,
    /// When auto-save reads (tests make the waits short).
    pub extract: crate::extract::ExtractConfig,
    /// When automatic skill proposals happen.
    pub propose: crate::propose::ProposeConfig,
    pub sched: crate::scheduler::SchedConfig,
}

pub struct Running {
    pub registry: Arc<Registry>,
    pub addr: SocketAddr,
    pub token: String,
    pub task: JoinHandle<()>,
}

impl Running {
    /// The address to open: the token rides in the fragment, which is never sent over HTTP.
    pub fn url(&self) -> String {
        format!("http://127.0.0.1:{}/#t={}", self.addr.port(), self.token)
    }
}

/// Starts the app; the terminal tab is on only when TENREC_TERMINAL=1.
pub async fn start(config: Config) -> anyhow::Result<Running> {
    let terminal = std::env::var("TENREC_TERMINAL").map(|v| v == "1").unwrap_or(false);
    start_with(config, terminal).await
}

/// Opens the data folder and starts what `claude` reaches the app through (the MCP socket, a named pipe on Windows). Used by the
/// web server and by the desktop app, which has no network listener at all. Needs a running tokio runtime.
pub fn start_core(config: Config) -> anyhow::Result<Arc<Registry>> {
    let registry = Arc::new(Registry::open_full(config.data_dir, config.bin, config.mcp_bin, config.extract, config.propose, config.sched)?);
    if let Some(gate) = registry.gate() {
        match mcp_host::listen(&gate) {
            Ok(listener) => {
                tokio::spawn(mcp_host::serve(listener, gate, registry.clone()));
            }
            Err(error) => tracing::warn!("the MCP socket is off: {error}"),
        }
    }
    // A named chat's `claude` is started now, not at its first message: its name is how other sessions find it.
    let warm = registry.clone();
    tokio::spawn(async move { warm.warm_named().await });
    Ok(registry)
}

pub async fn start_with(config: Config, terminal: bool) -> anyhow::Result<Running> {
    let listener = tokio::net::TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], config.port))).await?;
    let addr = listener.local_addr()?;
    let token = random_hex(32);
    let registry = start_core(config)?;
    let artifacts = Arc::new(crate::artifact::Store::default());
    let art_port = crate::artifact::server::start(artifacts.clone(), Some(addr.port())).await.unwrap_or_else(|error| {
        tracing::warn!("the artifact server is off: {error}");
        0
    });
    let state = AppState { registry: registry.clone(), token: Arc::new(token.clone()), port: addr.port(), terminal, term_slots: Default::default(), artifacts, art_port };
    let app = Router::new()
        .route("/ws", get(ws_upgrade))
        .route("/api/file", get(file))
        .fallback(get(static_file))
        .layer(middleware::from_fn_with_state(state.clone(), auth::guard))
        .with_state(state);
    let task = tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });

    Ok(Running { registry, addr, token, task })
}

// ---- static files ----

macro_rules! asset {
    ($path:literal, $type:literal) => {
        ($path, $type, include_bytes!(concat!("../../ui/", $path)) as &[u8])
    };
}

const ASSETS: [(&str, &str, &[u8]); 16] = [
    asset!("index.html", "text/html; charset=utf-8"),
    asset!("favicon.png", "image/png"),
    asset!("app.js", "text/javascript; charset=utf-8"),
    asset!("theme.css", "text/css; charset=utf-8"),
    asset!("util.js", "text/javascript; charset=utf-8"),
    asset!("files.js", "text/javascript; charset=utf-8"),
    asset!("graph.js", "text/javascript; charset=utf-8"),
    asset!("artifact.js", "text/javascript; charset=utf-8"),
    asset!("modelmenu.js", "text/javascript; charset=utf-8"),
    asset!("term.js", "text/javascript; charset=utf-8"),
    asset!("wt.js", "text/javascript; charset=utf-8"),
    asset!("vendor/marked.js", "text/javascript; charset=utf-8"),
    asset!("vendor/purify.js", "text/javascript; charset=utf-8"),
    asset!("vendor/fonts/pretendard-400.otf", "font/otf"),
    asset!("vendor/fonts/pretendard-600.otf", "font/otf"),
    asset!("vendor/fonts/jetbrains-mono-400.woff2", "font/woff2"),
];

async fn static_file(uri: axum::http::Uri) -> Response {
    let wanted = match uri.path().trim_start_matches('/') {
        "" => "index.html",
        other => other,
    };
    let Some((name, kind, bytes)) = ASSETS.iter().find(|(name, _, _)| *name == wanted) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    // TENREC_UI_DIR serves the UI from disk, so editing it needs no rebuild while developing.
    let body: Vec<u8> = match std::env::var_os("TENREC_UI_DIR") {
        Some(dir) => std::fs::read(PathBuf::from(dir).join(name)).unwrap_or_else(|_| bytes.to_vec()),
        None => bytes.to_vec(),
    };
    ([(header::CONTENT_TYPE, *kind)], body).into_response()
}

// ---- image files ----

#[derive(Deserialize)]
struct FileQuery {
    sid: String,
    path: String,
}

async fn file(State(state): State<AppState>, headers: HeaderMap, Query(query): Query<FileQuery>) -> Response {
    if !auth::bearer_ok(&headers, &state.token) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let Some(handle) = state.registry.get(&query.sid) else { return StatusCode::NOT_FOUND.into_response() };
    let Some(info) = handle.info().await else { return StatusCode::NOT_FOUND.into_response() };
    // The same project check as the editor's (not the app's data folder or a place that holds it, not the home folder or a place that
    // keeps credentials), then the image rules; the disk work runs off the async threads.
    let (project, data_dir, home, wanted) = (info.meta.cwd.clone(), state.registry.dir().to_path_buf(), crate::platform::home_dir(), query.path.clone());
    let found = tokio::task::spawn_blocking(move || {
        let root = fs_ops::check_project(&project, &data_dir, home.as_deref(), false).ok()?;
        let real = files::resolve(&root, &wanted)?;
        let kind = files::image_type(&real)?;
        Some((kind, files::read_image(&real)?))
    })
    .await
    .ok()
    .flatten();
    let Some((kind, bytes)) = found else { return StatusCode::NOT_FOUND.into_response() };
    ([(header::CONTENT_TYPE, kind)], bytes).into_response()
}

// ---- the WebSocket ----

async fn ws_upgrade(State(state): State<AppState>, headers: HeaderMap, upgrade: WebSocketUpgrade) -> Response {
    if !auth::origin_ok(&headers, state.port) {
        return StatusCode::FORBIDDEN.into_response();
    }
    upgrade.max_message_size(MAX_WS_MESSAGE).max_frame_size(MAX_WS_MESSAGE).on_upgrade(move |socket| connection(socket, state))
}

/// What a "new" request says about the program the chat runs on: `Ok(None)` is a Claude chat (no `engine`, null, or "claude"); `"codex"`
/// is a Codex chat in the account `account` with the sandbox `sandbox` (read-only when absent), and then every Claude field of the
/// request must be absent (the model may be given). Any other word, or a sandbox that is not one of the two, is refused, and so is a Codex chat with no account.
/// What a "new" request for a Codex chat asks for.
struct CodexNew {
    account: String,
    sandbox: crate::codex::engine::Sandbox,
    model: Option<String>,
    network: bool,
    approvals: crate::codex::engine::Approvals,
}

fn codex_request(op: &Value) -> Result<Option<CodexNew>, String> {
    match op.get("engine") {
        None | Some(Value::Null) => return Ok(None),
        Some(Value::String(name)) if name == "claude" => return Ok(None),
        Some(Value::String(name)) if name == "codex" => {}
        Some(_) => return Err("unknown engine".to_owned()),
    }
    if ["provider", "container", "worktree", "permission", "confirm_bypass"].iter().any(|key| op.get(*key).is_some_and(|v| !v.is_null())) {
        return Err("a Codex chat has no provider, container, worktree or permission mode".to_owned());
    }
    // The model is a name from the program's own list: none (or "default") is the account's default; a name it would not make is refused.
    let model = match op.get("model") {
        None | Some(Value::Null) => None,
        Some(Value::String(name)) if name == "default" => None,
        Some(Value::String(name)) if crate::codex::engine::valid_model(name) => Some(name.clone()),
        Some(_) => return Err("unknown model".to_owned()),
    };
    let account = op["account"].as_str().filter(|id| !id.is_empty()).ok_or("a Codex chat needs a Codex account")?;
    let sandbox = match op.get("sandbox") {
        None | Some(Value::Null) => crate::codex::engine::Sandbox::ReadOnly,
        Some(Value::String(name)) => crate::codex::engine::Sandbox::parse(name).ok_or("unknown sandbox")?,
        Some(_) => return Err("unknown sandbox".to_owned()),
    };
    // Whether the commands may reach the network: off unless the request says true (chosen when the chat is made).
    let network = match op.get("network") {
        None | Some(Value::Null) => false,
        Some(Value::Bool(on)) => *on,
        Some(_) => return Err("unknown network setting".to_owned()),
    };
    // Whether the program may ask for what the sandbox forbids ("never" unless the request says "on-request"; anything else is refused).
    let approvals = match op.get("approvals") {
        None | Some(Value::Null) => crate::codex::engine::Approvals::Never,
        Some(Value::String(name)) if name == "never" => crate::codex::engine::Approvals::Never,
        Some(Value::String(name)) if name == "on-request" => crate::codex::engine::Approvals::OnRequest,
        Some(_) => return Err("unknown approvals setting".to_owned()),
    };
    Ok(Some(CodexNew { account: account.to_owned(), sandbox, model, network, approvals }))
}

fn codex_models_json(list: &[crate::codex::engine::CodexModel]) -> Value {
    Value::Array(list.iter().map(|m| json!({"id": m.id, "label": m.label, "default": m.default, "efforts": m.efforts, "default_effort": m.default_effort})).collect())
}

/// Sets the model (`""` and "default" are the account's default) or the reasoning effort of a Codex chat; a Claude chat is refused.
/// A new model that does not take the chat's effort moves the effort to the model's own default, as the window does.
async fn codex_setting(registry: &crate::registry::Registry, handle: &crate::session::SessionHandle, is_model: bool, word: &str) -> Result<(), String> {
    use crate::codex::engine::{valid_effort, valid_model, Engine};
    let info = handle.info().await.ok_or("no such session")?;
    let Engine::Codex { effort, .. } = &info.meta.engine else { return Err("this is not a Codex chat".to_owned()) };
    if !is_model {
        if !valid_effort(word) {
            return Err("unknown reasoning effort".to_owned());
        }
        return handle.set_codex_effort(Some(word.to_owned())).await;
    }
    let model = if word.is_empty() || word == "default" { None } else if valid_model(word) { Some(word.to_owned()) } else { return Err("unknown model".to_owned()) };
    // The effort the chat keeps is checked against the list the account gave (when it is known), before the model changes.
    let account = info.meta.account.as_ref().map(|a| a.id.clone()).unwrap_or_default();
    let fitting = registry.codex_models_cached(&account).and_then(|list| {
        let entry = match &model {
            Some(id) => list.iter().find(|m| &m.id == id),
            None => list.iter().find(|m| m.default),
        }?;
        match effort {
            Some(current) if !entry.efforts.is_empty() && !entry.efforts.contains(current) => entry.default_effort.clone(),
            _ => None,
        }
    });
    handle.set_model(model).await?;
    if let Some(better) = fitting {
        handle.set_codex_effort(Some(better)).await?;
    }
    Ok(())
}

pub(crate) fn plain(kind: &str, sid: Option<&str>, data: Value) -> String {
    json!({"v": 1, "kind": kind, "sid": sid, "data": data}).to_string()
}

/// The realm a message names: `"account": "<id>"` for an extra account, `"account": null` for the default one. A message without the key
/// is refused, so no page acts on an account it did not choose, and an id that is not open is refused rather than answered from the
/// default account.
pub(crate) fn realm_of(state: &AppState, op: &Value) -> Result<std::sync::Arc<crate::realm::Realm>, String> {
    match op.get("account") {
        None => Err("account is required".to_owned()),
        Some(Value::Null) => state.registry.realm(None),
        Some(Value::String(id)) => state.registry.realm(Some(id)),
        Some(_) => Err("account must be an id or null".to_owned()),
    }
}

async fn connection(socket: WebSocket, state: AppState) {
    let (mut sink, mut stream) = socket.split();

    // The first message must be the token, soon.
    let first = tokio::time::timeout(Duration::from_secs(5), stream.next()).await;
    let given = match first {
        Ok(Some(Ok(Message::Text(text)))) => serde_json::from_str::<Value>(&text).ok(),
        _ => None,
    };
    let authed = given.as_ref().map(|v| v["op"] == "auth" && v["token"].as_str().map(|t| auth::ct_eq(t, &state.token)).unwrap_or(false)).unwrap_or(false);
    if !authed {
        let _ = sink.send(Message::Close(None)).await;
        return;
    }

    let (out_tx, mut out_rx) = mpsc::unbounded_channel::<String>();
    // Terminal output rides a small bounded channel of its own: a page that reads slowly makes the shell wait, nothing piles up.
    let (bin_tx, mut bin_rx) = mpsc::channel::<Vec<u8>>(32);
    let writer = tokio::spawn(async move {
        loop {
            let message = tokio::select! {
                text = out_rx.recv() => match text { Some(text) => Message::Text(text), None => break },
                frame = bin_rx.recv() => match frame { Some(frame) => Message::Binary(frame), None => break },
            };
            if sink.send(message).await.is_err() {
                break;
            }
        }
    });

    // Subscribed before hello, so nothing said in between is missed.
    let mut conn = Conn::open(state.clone(), out_tx.clone(), true);
    let mut terms = term_ops::Terms::default();
    let sessions = serde_json::to_value(state.registry.list().await).unwrap_or(Value::Null);
    let _ = out_tx.send(plain("hello", None, json!({"sessions": sessions, "terminal": state.terminal})));

    while let Some(Ok(message)) = stream.next().await {
        let Message::Text(text) = message else {
            if matches!(message, Message::Close(_)) {
                break;
            }
            continue;
        };
        let Ok(op) = serde_json::from_str::<Value>(&text) else {
            let _ = out_tx.send(plain("error", None, json!({"message": "not JSON"})));
            continue;
        };
        match op["op"].as_str() {
            Some(name) if name.starts_with("term_") => term_ops::handle(&state, name, &op, &out_tx, &bin_tx, &mut terms).await,
            _ => conn.dispatch(&op).await,
        }
    }
    // Every shell this page opened ends with it.
    drop(terms);
    drop(conn);
    writer.abort();
    // A closed page does not stop the sessions or answer what waits: permissions stay pending until a person answers.
}

/// One page's link to the app: where its replies go, the chats it follows and the app-wide events forwarded to it. Shared by
/// the WebSocket and the desktop window's in-process link, so both are answered by the same code.
struct Conn {
    state: AppState,
    out: mpsc::UnboundedSender<String>,
    /// None: this link does not follow chats (the desktop window reads them from the registry itself).
    attached: Option<std::collections::HashMap<String, JoinHandle<()>>>,
    forward: JoinHandle<()>,
}

impl Conn {
    fn open(state: AppState, out: mpsc::UnboundedSender<String>, follows: bool) -> Self {
        // What every page should hear (a note changed, an auto-save happened) goes to this one too.
        let mut heard = state.registry.events.subscribe();
        let forward = {
            let out = out.clone();
            tokio::spawn(async move {
                loop {
                    match heard.recv().await {
                        Ok(value) => {
                            if out.send(value.to_string()).is_err() {
                                break;
                            }
                        }
                        Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                        Err(_) => break,
                    }
                }
            })
        };
        Conn { state, out, attached: follows.then(Default::default), forward }
    }

    async fn dispatch(&mut self, op: &Value) {
        match op["op"].as_str() {
            Some("artifact_preview") => artifact_ops::handle(&self.state, op, &self.out),
            Some("artifact_file") => artifact_ops::handle_file(&self.state, op, &self.out),
            Some(name @ ("project_rename" | "project_pin" | "project_collapse")) => project_ops::handle(&self.state, name, op, &self.out),
            Some(name) if name.starts_with("wt_") => wt_ops::handle(&self.state, name, op, &self.out),
            _ => handle_op(&self.state, op, &self.out, self.attached.as_mut()).await,
        }
    }
}

impl Drop for Conn {
    fn drop(&mut self) {
        for (_, task) in self.attached.take().unwrap_or_default() {
            task.abort();
        }
        self.forward.abort();
    }
}

/// The desktop window's link to the app: the same operations and replies as a page's WebSocket, with no socket, token or
/// terminal, and no chat following (the window reads chats from the registry). It ends when every sender is dropped. Needs a
/// running tokio runtime.
pub fn local(registry: Arc<Registry>) -> (mpsc::UnboundedSender<Value>, mpsc::UnboundedReceiver<String>) {
    let (op_tx, out_rx, _bin) = local_with_terminal(registry, false);
    (op_tx, out_rx)
}

/// `local`, and the terminal's output frames (see `term_ops`) when `terminal` is true. The caller decides that from the start
/// options only (TENREC_TERMINAL=1), never from anything a chat or a file says; with it off every `term_*` operation is refused.
/// The shells end when the operation sender is dropped.
pub fn local_with_terminal(registry: Arc<Registry>, terminal: bool) -> (mpsc::UnboundedSender<Value>, mpsc::UnboundedReceiver<String>, mpsc::Receiver<Vec<u8>>) {
    let (op_tx, mut op_rx) = mpsc::unbounded_channel::<Value>();
    let (out_tx, out_rx) = mpsc::unbounded_channel::<String>();
    // The same small bounded channel the socket uses: a window that reads slowly makes the shell wait.
    let (bin_tx, bin_rx) = mpsc::channel::<Vec<u8>>(32);
    // The token never meets HTTP here; a random one rather than an empty one all the same.
    let state = AppState { registry, token: Arc::new(random_hex(32)), port: 0, terminal, term_slots: Default::default(), artifacts: Default::default(), art_port: 0 };
    tokio::spawn(async move {
        let mut conn = Conn::open(state.clone(), out_tx.clone(), false);
        let mut terms = term_ops::Terms::default();
        while let Some(op) = op_rx.recv().await {
            match op["op"].as_str() {
                Some(name) if name.starts_with("term_") => term_ops::handle(&state, name, &op, &out_tx, &bin_tx, &mut terms).await,
                _ => conn.dispatch(&op).await,
            }
        }
    });
    (op_tx, out_rx, bin_rx)
}

async fn handle_op(state: &AppState, op: &Value, out: &mpsc::UnboundedSender<String>, attached: Option<&mut std::collections::HashMap<String, JoinHandle<()>>>) {
    let name = op["op"].as_str().unwrap_or_default();
    let sid = op["sid"].as_str().unwrap_or_default().to_owned();
    let fail = |message: &str| {
        let _ = out.send(plain("error", Some(&sid), json!({"message": message})));
    };
    match name {
        "list" => {
            let infos = state.registry.list().await;
            let mut sessions = serde_json::to_value(&infos).unwrap_or(Value::Null);
            project_ops::tag(state.registry.projects(), &mut sessions, &infos);
            let _ = out.send(plain("hello", None, json!({"sessions": sessions, "terminal": state.terminal, "projects": project_ops::rows(state.registry.projects())})));
        }
        "new" => {
            let cwd = op["cwd"].as_str().unwrap_or_default();
            let model = op["model"].as_str().map(str::to_owned);
            let provider = op["provider"].as_str().filter(|id| !id.is_empty());
            let container = op["container"].as_bool() == Some(true);
            let isolated = op["worktree"].as_bool() == Some(true);
            let account = op["account"].as_str().filter(|id| !id.is_empty());
            // The permission mode: absent is the default; present, it is one of the six names exactly (a client cannot make another
            // one up), and skipping every check also needs the request to say it was confirmed, so a bare message cannot choose it.
            let mode = match op.get("permission") {
                None | Some(Value::Null) => Ok(crate::claude::perm::PermMode::Default),
                Some(Value::String(name)) => match crate::claude::perm::PermMode::parse(name) {
                    Some(crate::claude::perm::PermMode::Bypass) if op["confirm_bypass"].as_bool() != Some(true) => Err("skipping every permission check needs confirm_bypass".to_owned()),
                    Some(mode) => Ok(mode),
                    None => Err("unknown permission mode".to_owned()),
                },
                Some(_) => Err("unknown permission mode".to_owned()),
            };
            let chat_name = op["name"].as_str().map(str::to_owned);
            let made = match codex_request(op) {
                Err(message) => Err(message),
                Ok(Some(new)) => state.registry.create_codex(cwd, &new.account, new.sandbox, new.model, new.network, new.approvals).map(|handle| (handle, None)),
                Ok(None) => match mode {
                    Err(message) => Err(message),
                    Ok(_) if isolated && container => Err("a chat in a worktree cannot also run in a container".to_owned()),
                    Ok(mode) if isolated => state.registry.create_isolated_mode(cwd, model, provider, account, mode).await,
                    Ok(mode) => state.registry.create_in_mode(cwd, model, provider, container, account, mode).map(|handle| (handle, None)),
                },
            };
            match made {
                Ok((handle, notice)) => {
                    // A name given when the chat is made: a first message does not replace it.
                    if let Some(name) = chat_name.filter(|n| !n.trim().is_empty()) {
                        let _ = handle.rename(name).await;
                    }
                    let info = handle.info().await;
                    if let Some(info) = &info {
                        state.registry.remember_defaults(&info.meta, Some(cwd));
                    }
                    let project = info.as_ref().and_then(|i| state.registry.projects().ensure(&i.meta.project_dir()));
                    let mut data = serde_json::to_value(info).unwrap_or(Value::Null);
                    if let (Some(map), Some(notice)) = (data.as_object_mut(), notice) {
                        map.insert("notice".into(), json!(notice));
                    }
                    if let (Some(map), Some(id)) = (data.as_object_mut(), project) {
                        map.insert("project".into(), json!(id.0));
                        // A folder that is new as a project is told to every page.
                        let _ = state.registry.events.send(json!({"v": 1, "kind": "projects", "data": {"projects": project_ops::rows(state.registry.projects())}}));
                    }
                    let _ = out.send(plain("created", Some(&handle.sid), data));
                    if let Some(attached) = attached {
                        attach(&handle, 0, out, attached).await;
                    }
                }
                Err(message) => fail(&message),
            }
        }
        // The board: one line for every listed chat (see `board`). Read only; it never approves, merges or removes anything.
        "board" => {
            let rows = state.registry.board(op["force"].as_bool() == Some(true)).await;
            let _ = out.send(plain("board", None, json!({"rows": rows})));
        }
        // The folders chats were lately made in, for the new-chat form to offer.
        "recent_projects" => {
            let folders = state.registry.recent_projects().await;
            let _ = out.send(plain("recent_projects", None, json!({"folders": folders})));
        }
        // The trust remembered for a project folder (and an account) is forgotten: new chats there ask again.
        "project_trust_forget" => {
            let cwd = op["cwd"].as_str().unwrap_or_default();
            let forgot = state.registry.forget_trust(cwd, op["account"].as_str().filter(|a| !a.is_empty()));
            let _ = out.send(plain("project_trust_forgot", None, json!({"cwd": cwd, "forgot": forgot})));
        }
        // What the new-chat form starts with for a folder (the answer says which folder it is for, so a late one can be told).
        "project_defaults" => {
            let cwd = op["cwd"].as_str().unwrap_or_default();
            let _ = out.send(plain("project_defaults", None, state.registry.project_defaults(cwd, op.get("account").map(|a| a.as_str().filter(|id| !id.is_empty())))));
        }
        "attach" => match (state.registry.get(&sid), attached) {
            (_, None) => fail("this connection does not follow chats"),
            (Some(handle), Some(attached)) => attach(&handle, op["after_seq"].as_u64().unwrap_or(0), out, attached).await,
            (None, _) => fail("no such session"),
        },
        "send" => match state.registry.get(&sid) {
            Some(handle) => {
                let images: Vec<Image> = serde_json::from_value(op["images"].clone()).unwrap_or_default();
                if let Err(message) = handle.send(op["text"].as_str().unwrap_or_default().to_owned(), images).await {
                    fail(&message);
                }
            }
            None => fail("no such session"),
        },
        "rename" => match state.registry.get(&sid) {
            Some(handle) => {
                if let Err(message) = handle.rename(op["title"].as_str().unwrap_or_default().to_owned()).await {
                    fail(&message);
                }
            }
            None => fail("no such session"),
        },
        // Put a chat away from the list (refused while a turn runs or a question waits) or bring it back; the chat tells its subscribers.
        "archive" | "unarchive" => match state.registry.get(&sid) {
            Some(handle) => {
                if let Err(message) = handle.set_archived(op["op"].as_str() == Some("archive")).await {
                    fail(&message);
                }
            }
            None => fail("no such session"),
        },
        "delete" => match state.registry.delete(&sid).await {
            Ok(()) => {
                let _ = out.send(plain("deleted", Some(&sid), json!({})));
            }
            Err(message) => fail(&message),
        },
        "set_model" => match state.registry.get(&sid) {
            Some(handle) => {
                let name = op["model"].as_str().unwrap_or_default();
                // Blank or "default" is the CLI's default; anything else must be a plain model name.
                match (crate::registry::clean_model(name), name.trim() == "default" || name.trim().is_empty()) {
                    (None, false) => fail("not a model name"),
                    (model, _) => {
                        if let Err(message) = handle.set_model(model).await {
                            fail(&message);
                        }
                    }
                }
            }
            None => fail("no such session"),
        },
        "set_effort" => match state.registry.get(&sid) {
            Some(handle) => {
                let word = op["effort"].as_str().unwrap_or_default();
                if !word.is_empty() && !crate::claude::models::valid_effort(word) {
                    fail("not an effort level");
                } else if let Err(message) = handle.set_effort(Some(word.to_owned()).filter(|w| !w.is_empty())).await {
                    fail(&message);
                }
            }
            None => fail("no such session"),
        },
        // The model menu of a Claude chat, from what its program said it offers.
        "claude_menu" => match state.registry.get(&sid) {
            Some(handle) => {
                if let Some(info) = handle.info().await {
                    let menu = state.registry.claude_menu(&info.meta);
                    let _ = out.send(plain("claude_menu", Some(&sid), serde_json::to_value(menu).unwrap_or_default()));
                }
            }
            None => fail("no such session"),
        },
        // The models (and their reasoning efforts) a Codex account offers. Asking the program can take a while, so it runs beside the socket.
        "codex_models" => {
            let account = op["account"].as_str().unwrap_or_default().to_owned();
            let (out, registry) = (out.clone(), state.registry.clone());
            tokio::spawn(async move {
                let data = if account.is_empty() {
                    json!({"account": account, "models": [], "error": "a Codex chat needs a Codex account"})
                } else {
                    match registry.codex_models(&account).await {
                        Ok(list) => json!({"account": account, "models": codex_models_json(&list)}),
                        Err(error) => json!({"account": account, "models": [], "error": error}),
                    }
                };
                let _ = out.send(plain("codex_models", None, data));
            });
        }
        // The model or reasoning effort of a Codex chat. Both are answered with the chat's engine as it is afterwards (also when refused),
        // so the page draws its pickers from the answer.
        "set_codex_model" | "set_codex_effort" => match state.registry.get(&sid) {
            Some(handle) => {
                let is_model = name == "set_codex_model";
                let word = op[if is_model { "model" } else { "effort" }].as_str().unwrap_or_default().trim();
                let outcome = codex_setting(&state.registry, &handle, is_model, word).await;
                let engine = handle.info().await.map(|info| serde_json::to_value(&info.meta.engine).unwrap_or(Value::Null)).unwrap_or(Value::Null);
                let changed = if is_model { "model" } else { "effort" };
                let data = match outcome {
                    Ok(()) => json!({"engine": engine, "changed": changed}),
                    Err(error) => json!({"engine": engine, "changed": changed, "error": error}),
                };
                let _ = out.send(plain("codex_settings", Some(&sid), data));
            }
            None => fail("no such session"),
        },
        "permission" => match state.registry.get(&sid) {
            Some(handle) => {
                let request_id = op["request_id"].as_str().unwrap_or_default().to_owned();
                let allow = op["allow"].as_bool() == Some(true);
                let message = op["message"].as_str().map(str::to_owned);
                let remember = op["remember"].as_bool() == Some(true);
                // What to ask Claude Code to remember besides this call: one of two names or nothing; anything else is refused and
                // changes nothing (the request stays open). The rule itself is never sent by the page: the host builds it.
                let grant = match op.get("grant") {
                    None | Some(Value::Null) if remember => Ok(crate::session::Grant::Remember),
                    None | Some(Value::Null) => Ok(crate::session::Grant::None),
                    Some(Value::String(name)) if name == "session" => Ok(crate::session::Grant::Session),
                    Some(Value::String(name)) if name == "always" => Ok(crate::session::Grant::Always),
                    Some(_) => Err("unknown grant"),
                };
                match grant {
                    Err(message) => fail(message),
                    Ok(grant) => {
                        if let Err(message) = handle.answer(request_id, allow, message, grant).await {
                            fail(&message);
                        }
                    }
                }
            }
            None => fail("no such session"),
        },
        "search" => {
            let req = op["req"].clone();
            let query = SearchQuery {
                q: op["q"].as_str().unwrap_or_default().to_owned(),
                cwd: op["cwd"].as_str().map(str::to_owned),
                sid: op["sid"].as_str().map(str::to_owned),
                since: op["since"].as_u64(),
                limit: op["limit"].as_u64().unwrap_or(30) as usize,
            };
            // The account whose history is searched is named by the page; a chat named in the query must be of that account.
            let realm = match realm_of(state, op) {
                Ok(realm) => realm,
                Err(error) => return drop(out.send(plain("search_results", None, json!({"req": req, "hits": [], "error": error})))),
            };
            let (out, registry) = (out.clone(), state.registry.clone());
            // A search can take a moment: it runs beside the socket's other messages.
            tokio::spawn(async move {
                if let Some(sid) = &query.sid {
                    let of_account = match registry.get(sid) {
                        Some(handle) => handle.info().await.map(|i| i.meta.account.as_ref().map(|a| a.id.clone()) == realm.account && i.meta.provider.is_none()),
                        None => None,
                    };
                    if of_account != Some(true) {
                        return drop(out.send(plain("search_results", None, json!({"req": req, "hits": [], "error": "that chat belongs to another account"}))));
                    }
                }
                let found = match realm.index.clone() {
                    Some(index) => tokio::task::spawn_blocking(move || index.search(&query)).await.ok().and_then(Result::ok),
                    None => None,
                };
                let data = match found {
                    Some(hits) => {
                        // Titles only of this account's chats: a hit never names a chat of another account.
                        let titles: std::collections::HashMap<String, String> = registry.list().await.into_iter().filter(|i| i.meta.account.as_ref().map(|a| &a.id) == realm.account.as_ref()).map(|i| (i.meta.sid, i.meta.title)).collect();
                        let hits: Vec<Value> = hits
                            .into_iter()
                            .map(|hit| {
                                let title = titles.get(&hit.sid).cloned().unwrap_or_default();
                                let mut value = serde_json::to_value(&hit).unwrap_or(Value::Null);
                                value["title"] = Value::String(title);
                                value
                            })
                            .collect();
                        json!({"req": req, "hits": hits})
                    }
                    None => json!({"req": req, "hits": [], "error": "search is not available"}),
                };
                let _ = out.send(plain("search_results", None, data));
            });
        }
        "interrupt" => match state.registry.get(&sid) {
            Some(handle) => {
                if let Err(message) = handle.interrupt().await {
                    fail(&message);
                }
            }
            None => fail("no such session"),
        },
        // One background job of the chat (the chat itself checks that the id is in its own list).
        "stop_task" => match (state.registry.get(&sid), op["task_id"].as_str()) {
            (_, None | Some("")) => fail("task_id is required"),
            (_, Some(id)) if id.len() > 128 => fail("task_id is too long"),
            (Some(handle), Some(id)) => {
                if let Err(message) = handle.stop_task(id.to_owned()).await {
                    fail(&message);
                }
            }
            (None, _) => fail("no such session"),
        },
        "stop" => match state.registry.get(&sid) {
            Some(handle) => handle.stop(),
            None => fail("no such session"),
        },
        other if other.starts_with("fs_") => fs_ops::handle(state, other, op, out),
        other if other.starts_with("memory_") => memory_ops::handle(state, other, op, out),
        other if other.starts_with("skill_") => skill_ops::handle(state, other, op, out),
        other if other.starts_with("sched_") => sched_ops::handle(state, other, op, out),
        other if other.starts_with("provider_") => provider_ops::handle(state, other, op, out),
        other if other.starts_with("account_") => account_ops::handle(state, other, op, out),
        other if other.starts_with("cost_") => cost_ops::handle(state, other, op, out),
        _ => fail("unknown op"),
    }
}

/// Sends the events missed since `after`, then follows the session.
async fn attach(handle: &crate::session::SessionHandle, after: u64, out: &mpsc::UnboundedSender<String>, attached: &mut std::collections::HashMap<String, JoinHandle<()>>) {
    if let Some(old) = attached.remove(&handle.sid) {
        old.abort();
    }
    let Some((missed, mut rx)) = handle.subscribe(after).await else { return };
    let mut last = after;
    for envelope in missed {
        last = last.max(envelope.seq);
        let _ = out.send(serde_json::to_string(&envelope).unwrap_or_default());
    }
    let _ = out.send(plain("attached", Some(&handle.sid), json!({})));
    let out = out.clone();
    let follow = handle.clone();
    let task = tokio::spawn(async move {
        loop {
            match rx.recv().await {
                Ok(envelope) => {
                    last = last.max(envelope.seq);
                    if out.send(serde_json::to_string(&envelope).unwrap_or_default()).is_err() {
                        break;
                    }
                }
                // Events were dropped for a slow reader: take them again from the log, so a permission is never missed.
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {
                    let Some((missed, fresh)) = follow.subscribe(last).await else { break };
                    rx = fresh;
                    for envelope in missed {
                        last = last.max(envelope.seq);
                        let _ = out.send(serde_json::to_string(&envelope).unwrap_or_default());
                    }
                }
                Err(_) => break,
            }
        }
    });
    attached.insert(handle.sid.clone(), task);
}
