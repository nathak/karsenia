//! Karsenia as a native desktop app (Slint). The core runs in this process on a tokio runtime; the window runs Slint's event loop
//! on the main thread. There is no network listener: `claude` reaches the app only through the MCP socket (a named pipe on
//! Windows) that `start_core` opens. A chat's events are read here, turned into rows by `tenrec::view::transcript`, and
//! handed to the window at most every 33 ms.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

slint::include_modules!();

mod accounts;
mod attach;
mod board;
mod files;
mod home;
mod live;
mod import;
mod bus;
mod changed;
mod panels;
mod prov;
mod sched;
mod shots;
mod team;
mod usage;
mod notify;
mod palette;
mod slash;
mod proj;
mod term;
mod tray;
mod vhdb;
mod wt;
mod zoom;

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use slint::{ComponentHandle, Model, ModelRc, SharedString, StyledText, VecModel};
use tenrec::registry::Registry;
use tenrec::view::i18n::{fill, tr, Lang};
use tenrec::view::new_form::{differs, prefill, revert, unseen, Fill, Touched};
use tenrec::view::panels::{ago, attention, in_context, listed, Known, Mark, View};
use tenrec::view::transcript::{model_label, BgKind, Row, Transcript};

/// What the core side keeps about the chat on screen.
struct Current {
    sid: Option<String>,
    transcript: Transcript,
    /// Changes each time another chat is opened, so a late update of the old one is dropped.
    epoch: u64,
    follow: Option<tokio::task::JoinHandle<()>>,
}

struct App {
    registry: Arc<Registry>,
    lang: Lang,
    current: Mutex<Current>,
    weak: slint::Weak<AppWindow>,
    data: PathBuf,
    /// The in-process link the panels speak over (the web page's operations).
    bus: bus::Bus,
    /// The folder the open chat runs in (a worktree chat: the worktree's folder).
    cwd: Mutex<Option<String>>,
    /// The open chat's project (a worktree chat: the folder the worktree was made from) as notes are filed: the Memory panel's "this project".
    project: Mutex<Option<String>>,
    /// The open chat's account (None: the default one); a skill proposed from the chat belongs to it.
    chat_acct: Mutex<Option<String>>,
    /// The command names the open chat's program listed (its skills and custom commands): the "/" menu offers them.
    slash_names: Mutex<Vec<String>>,
    /// The job stops asked for and not yet answered (chat and job id): a second click on the same stop waits for the first.
    stopping: Mutex<std::collections::HashSet<(String, String)>>,
}

/// The most of a chat the text view puts on screen (the copy of all of it is not cut): a text that long is laid out twice.
const PLAIN_MAX_CHARS: usize = 200_000;

/// Counts the picks of a permission mode (one more at the start and one at the end of each): a refresh of the chat list that began before
/// the count changed does not set the picker, so a pick that was refused goes back to the real mode and one that was made is not undone.
static PERM_TICKET: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// The number of the latest pick: a pick that ends frees the picker only when no later pick (in another chat, say) has started since.
static PERM_PICK: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

thread_local! {
    // The names the gateway picker shows (to set its model only when they change).
    static GW_NAMES: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    // The chat as text the last time the text view was opened or refreshed: what the "something new" note compares with.
    static PLAIN: RefCell<String> = const { RefCell::new(String::new()) };
    // The UI thread's copy of the rows on screen, to change only what changed.
    static SHOWN: RefCell<Vec<Row>> = const { RefCell::new(Vec::new()) };
    // Set when a card or a run of steps is opened or closed: the next update of the rows does not carry the list to its end (the row
    // that was clicked must stay where it is, however near the end it is).
    static NO_FOLLOW: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    // Every chat the host listed with what the account badges need; the list on screen is the part of it under the account shown.
    // The project folders of the chat list that are closed.
    static COLLAPSED: RefCell<std::collections::HashSet<String>> = RefCell::new(std::collections::HashSet::new());
    static ALL: RefCell<Vec<(SessionItem, Mark)>> = const { RefCell::new(Vec::new()) };
    // Whether the chat list shows the archived chats.
    static SHOW_ARCHIVED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static ROWS: RefCell<Option<Rc<VecModel<ChatRow>>>> = const { RefCell::new(None) };
    // Set when a chat is opened or a message is sent: the list follows the end until that turn is over.
    // What was typed in the composer of each chat that was left, put back when the chat is opened again.
    static DRAFTS: RefCell<std::collections::HashMap<String, String>> = RefCell::new(std::collections::HashMap::new());
    static STICK: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    // Kept for the window's life: on Linux the copied text is served by this process and is lost when the clipboard is dropped.
    static CLIPBOARD: RefCell<Option<arboard::Clipboard>> = const { RefCell::new(None) };
}

fn main() {
    // macOS: a program opened from Finder has the system's short PATH, not the shell's: add where `claude` and `node` usually are.
    #[cfg(target_os = "macos")]
    {
        let path = std::env::var_os("PATH").unwrap_or_default();
        std::env::set_var("PATH", tenrec::platform::with_usual_program_dirs(&path, tenrec::platform::home_dir().as_deref()));
    }
    // In the app the built-in workbench is the only one: the plug-in is never used (before anything can start a `claude`).
    tenrec::settings::force_native();
    // `karsenia-desktop mcp`: the MCP server claude starts for a chat (stdio), not the window.
    if std::env::args().nth(1).as_deref() == Some("mcp") {
        let rt = tokio::runtime::Runtime::new().expect("no tokio runtime");
        std::process::exit(rt.block_on(tenrec::mcp::run_stdio()));
    }
    // `karsenia-desktop guard --data <folder> --sid <chat>`: the PreToolUse hook of a chat's claude (the app's own guard), not the window.
    if std::env::args_os().nth(1).is_some_and(|a| a == "guard") {
        let rest: Vec<String> = std::env::args_os().skip(2).map(|a| a.to_string_lossy().into_owned()).collect();
        std::process::exit(tenrec::workbench::hook::run(&rest));
    }
    // `karsenia-desktop stop-gate --data <folder> --sid <chat>`: the Stop hook of a chat's claude (holds the first stop while a done condition is unmet,
    // only when the person turned that on), not the app itself.
    if std::env::args_os().nth(1).is_some_and(|a| a == "stop-gate") {
        let rest: Vec<String> = std::env::args_os().skip(2).map(|a| a.to_string_lossy().into_owned()).collect();
        std::process::exit(tenrec::workbench::hook::run_stop(&rest));
    }
    let mut data: Option<PathBuf> = None;
    let mut claude: Option<String> = None;
    let mut size: Option<(u32, u32)> = None;
    let mut args = std::env::args().skip(1);
    while let Some(flag) = args.next() {
        match flag.as_str() {
            "--data" => data = args.next().map(PathBuf::from),
            "--claude" => claude = args.next(),
            // `--size 1280x820`: the window's size in pixels.
            "--size" => size = args.next().and_then(|v| v.split_once('x').and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)))),
            _ => {}
        }
    }
    let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build().expect("no tokio runtime");
    // Some core calls are plain functions that start tasks: the runtime must be entered for as long as the window lives.
    let _entered = rt.enter();
    let data = data.unwrap_or_else(tenrec::registry::data_dir);
    // The language chosen in Settings wins over the system's.
    let lang = desktop_settings(&data).get("lang").and_then(|v| v.as_str()).and_then(Lang::from_code).unwrap_or_else(Lang::from_system);
    #[cfg(windows)]
    {
        let inside = tenrec::platform::home_dir().is_some_and(|profile| tenrec::platform::data_dir_in_profile(&data, &profile));
        if !inside {
            fatal("the data folder must be inside your user profile folder on Windows (use --data with a folder there)");
        }
    }
    // One app per data folder: two of them would answer the same chats and sweep each other's containers. The lock is the system's,
    // so it goes away with the process, however it ends.
    let _single = single_instance(&data).unwrap_or_else(|| {
        // A window that was closed to the tray is brought back by the one that runs; only when there is none to ask is the person told.
        if tray::signal_running(&data) {
            std::process::exit(0);
        }
        fatal(&tr(lang, "already_running"))
    });
    let log = start_log(&data);
    let config = tenrec::server::Config { port: 0, data_dir: data.clone(), bin: claude, mcp_bin: std::env::current_exe().ok(), extract: Default::default(), propose: Default::default(), sched: Default::default() };
    let registry = match tenrec::server::start_core(config) {
        Ok(registry) => registry,
        Err(error) => fatal(&format!("could not start: {error:#}")),
    };

    let ui = AppWindow::new().unwrap_or_else(|e| fatal(&format!("could not open the window: {e}")));
    set_words(&ui, lang);
    // The look chosen in Settings: 0 dark, 1 light, 2 the system's.
    let mode = desktop_settings(&data).get("theme").and_then(|v| v.as_i64()).filter(|m| (0..=2).contains(m)).unwrap_or(0) as i32;
    ui.global::<Theme>().set_mode(mode);
    ui.set_model_name(tr(lang, "model_default").into());
    ui.set_foot_prov(tr(lang, "prov_anthropic").into());
    ui.set_new_cwd(last_folder(&data).into());
    let rows = Rc::new(VecModel::<ChatRow>::default());
    ui.set_rows(ModelRc::from(rows.clone()));
    ROWS.with(|r| *r.borrow_mut() = Some(rows));

    let zoom_pct = zoom::saved(&data);
    let zoom_data = data.clone();
    let (bus_tx, bus_rx, term_rx) = tenrec::server::local_with_terminal(registry.clone(), term::enabled());
    let app = Arc::new(App { registry: registry.clone(), lang, current: Mutex::new(Current { sid: None, transcript: Transcript::new(lang), epoch: 0, follow: None }), weak: ui.as_weak(), data, bus: bus::Bus::new(bus_tx), cwd: Mutex::new(None), project: Mutex::new(None), chat_acct: Mutex::new(None), slash_names: Mutex::new(Vec::new()), stopping: Mutex::new(Default::default()) });
    wire(&ui, &app);
    panels::wire(&ui, &app);
    team::wire(&ui, &app);
    live::wire(&ui, &app);
    sched::wire(&ui, &app);
    prov::wire(&ui, &app);
    attach::wire(&ui, &app);
    shots::wire(&ui, &app);
    files::wire(&ui, &app);
    changed::wire(&ui, &app);
    wt::wire(&ui, &app);
    term::wire(&ui, &app);
    vhdb::wire(&ui, &app);
    board::wire(&ui, &app);
    home::wire(&ui, &app);
    palette::wire(&ui, &app);
    slash::wire(&ui, &app);
    proj::wire(&ui, &app);
    import::wire(&ui, &app);
    accounts::wire(&ui, &app);
    usage::wire(&ui, &app);
    {
        let prefs = ui.global::<Prefs>();
        let d = app.data.clone();
        prefs.on_theme_chosen(move |i| remember(&d, "theme", i.into()));
        prefs.set_lang(if lang == Lang::Ko { 0 } else { 1 });
        prefs.set_py_utf8(!registry.settings().get().python_utf8_off);
        let (reg, weak) = (registry.clone(), ui.as_weak());
        prefs.on_py_utf8_set(move |on| {
            reg.settings().update(|s| s.python_utf8_off = !on);
            if let Some(ui) = weak.upgrade() {
                ui.global::<Prefs>().set_py_utf8(on);
            }
        });
        let (d, weak) = (app.data.clone(), ui.as_weak());
        prefs.on_lang_chosen(move |i| {
            let chosen = if i == 0 { Lang::Ko } else { Lang::En };
            remember(&d, "lang", chosen.code().into());
            if let Some(ui) = weak.upgrade() {
                let p = ui.global::<Prefs>();
                p.set_lang(i);
                p.set_changed(chosen != lang);
            }
        });
    }
    rt.spawn(panels::read(app.clone(), bus_rx));
    rt.spawn(term::read_frames(app.clone(), term_rx));
    // Held until the window closes.
    let _zoom = zoom::start(&ui, zoom_data, lang, zoom_pct);
    rt.spawn(sessions_loop(app.clone()));
    if let Some((w, h)) = size {
        ui.window().set_size(slint::PhysicalSize::new(w, h));
    }
    // The most recent chat is open when the window appears.
    let a = app.clone();
    rt.spawn(async move {
        if let Some(info) = a.registry.list().await.into_iter().next() {
            let sid = info.meta.sid.clone();
            let b = a.clone();
            // Not over a chat the person opened in the meantime.
            let _ = a.weak.upgrade_in_event_loop(move |_| {
                if b.current.lock().expect("current").sid.is_none() {
                    open_chat(&b, sid);
                }
            });
        }
    });

    // The tray icon: closing the window hides it and the app goes on (see `tray`).
    let tray = tray::start(
        &app.data,
        tray::Labels { open: tr(lang, "tray_open"), quit: tr(lang, "tray_quit"), tip: tr(lang, "tray_tip") },
        Box::new({
            let (weak, a) = (ui.as_weak(), app.clone());
            move |cmd| {
                let a = a.clone();
                let _ = weak.upgrade_in_event_loop(move |ui| on_tray(&ui, &a, cmd));
            }
        }),
    );
    // Closing the window: with the icon it only hides (what was typed stays); without it the app ends, and unsaved edits are asked about first.
    {
        let (a, weak) = (app.clone(), ui.as_weak());
        ui.window().on_close_requested(move || {
            if tray::present() {
                return slint::CloseRequestResponse::HideWindow;
            }
            let Some(ui) = weak.upgrade() else {
                quit_app();
                return slint::CloseRequestResponse::HideWindow;
            };
            if !files::has_unsaved(&ui) {
                quit_app();
                return slint::CloseRequestResponse::HideWindow;
            }
            let w = ui.as_weak();
            panels::ask(&ui, tr(a.lang, "fs_dirty_discard"), tr(a.lang, "fs_discard"), true, Box::new(move |ok| {
                if let (true, Some(ui)) = (ok, w.upgrade()) {
                    let _ = ui.hide();
                    quit_app();
                }
            }));
            slint::CloseRequestResponse::KeepWindowShown
        });
    }
    let _ = log;
    // With the icon the loop goes on while the window is hidden, until `quit_app`.
    let result = if tray.is_some() { ui.show().and_then(|()| slint::run_event_loop_until_quit()) } else { ui.run() };
    // Nothing is left on the screen while the rest is cleaned up: the icon goes, and the window (this loop does not hide it as `run` does).
    drop(tray);
    let _ = ui.hide();
    tracing::info!("window closed");
    live::stop();
    // Leave no claude, and nothing it started, behind (nor a shell of the terminal drawer).
    registry.kill_all();
    tenrec::server::term_ops::kill_all();
    std::thread::sleep(Duration::from_millis(300));
    if let Err(error) = result {
        eprintln!("{error}");
    }
}

/// A release build on Windows has no console: what the app reports, and a crash, go to `<data>/logs/desktop.log` (kept short:
/// it is started again when it passes 1 MB). Returns the file's path.
fn start_log(data: &std::path::Path) -> Option<PathBuf> {
    let dir = data.join("logs");
    tenrec::private::create_dir(data).ok()?;
    tenrec::private::create_dir(&dir).ok()?;
    let path = dir.join("desktop.log");
    if std::fs::metadata(&path).map(|m| m.len() > 1_000_000).unwrap_or(false) {
        let _ = std::fs::remove_file(&path);
    }
    let file = std::fs::OpenOptions::new().create(true).append(true).open(&path).ok()?;
    let file = std::sync::Arc::new(std::sync::Mutex::new(file));
    let writer = file.clone();
    let _ = tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")))
        .with_ansi(false)
        .with_writer(move || LogWriter(writer.clone()))
        .try_init();
    let crash = file;
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        use std::io::Write;
        if let Ok(mut f) = crash.lock() {
            let _ = writeln!(f, "{} PANIC {info}", tenrec::now_ms());
        }
        previous(info);
    }));
    tracing::info!("karsenia-desktop {} ({}) started ({} {})", env!("CARGO_PKG_VERSION"), env!("TENREC_GIT"), std::env::consts::OS, std::env::consts::ARCH);
    Some(path)
}

struct LogWriter(std::sync::Arc<std::sync::Mutex<std::fs::File>>);

impl std::io::Write for LogWriter {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.lock().map_err(|_| std::io::Error::other("log lock"))?.write(buf)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        self.0.lock().map_err(|_| std::io::Error::other("log lock"))?.flush()
    }
}

/// Says why the app cannot run, and ends it: in a message box on Windows (a release build has no console), on stderr elsewhere.
/// Takes the lock of this data folder: None when another app holds it. Any other trouble (no folder, no permission) is not a
/// reason to refuse: the core reports it when it starts.
fn single_instance(data: &std::path::Path) -> Option<std::fs::File> {
    use std::fs::TryLockError;
    let _ = std::fs::create_dir_all(data);
    let file = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(data.join("desktop.lock")).ok()?;
    match file.try_lock() {
        Ok(()) => Some(file),
        Err(TryLockError::WouldBlock) => None,
        Err(TryLockError::Error(_)) => Some(file),
    }
}

/// Ends the event loop (and so the app).
fn quit_app() {
    let _ = slint::quit_event_loop();
}

/// What the tray icon asks for, on the UI thread.
fn on_tray(ui: &AppWindow, app: &Arc<App>, cmd: tray::TrayCmd) {
    match cmd {
        tray::TrayCmd::Open => tray::raise(ui),
        tray::TrayCmd::EndSession => quit_app(),
        tray::TrayCmd::Quit => {
            if !files::has_unsaved(ui) {
                quit_app();
                return;
            }
            // Edits that are not saved: the window comes back and asks.
            tray::raise(ui);
            panels::ask(ui, tr(app.lang, "fs_dirty_discard"), tr(app.lang, "fs_discard"), true, Box::new(|ok| {
                if ok {
                    quit_app();
                }
            }));
        }
    }
}

fn fatal(message: &str) -> ! {
    eprintln!("{message}");
    tracing::error!("{message}");
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK};
        let wide = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
        let (text, title) = (wide(message), wide("Karsenia"));
        // SAFETY: two NUL-ended UTF-16 strings that outlive the call; no owner window.
        unsafe { MessageBoxW(std::ptr::null_mut(), text.as_ptr(), title.as_ptr(), MB_OK | MB_ICONERROR) };
    }
    std::process::exit(2);
}

fn set_words(ui: &AppWindow, lang: Lang) {
    let t = ui.global::<T>();
    t.on_tr(move |key| tr(lang, &key).into());
    let w = |k: &str| SharedString::from(tr(lang, k));
    t.set_app_sub(w("app_sub"));
    t.set_tab_chats(w("tab_chats"));
    t.set_tab_memory(w("tab_memory"));
    t.set_tab_skills(w("tab_skills"));
    t.set_tab_sched(w("tab_sched"));
    t.set_tab_files(w("tab_files"));
    t.set_sessions(w("sessions"));
    t.set_new_chat(w("new_chat"));
    t.set_folder(w("folder"));
    t.set_model(w("model"));
    t.set_create(w("create"));
    t.set_cancel(w("cancel"));
    t.set_empty(w("empty"));
    t.set_placeholder(w("placeholder"));
    t.set_send(w("send"));
    t.set_stop(w("stop"));
    t.set_hint(w("hint"));
    t.set_copy(w("copy"));
    t.set_perm_title(w("perm_title"));
    t.set_deny_reason(w("deny_reason"));
    t.set_deny(w("deny"));
    t.set_allow_once(w("allow_once"));
    t.set_allow_chat(w("allow_chat"));
    t.set_perm_suggest(w("perm_suggest"));
    t.set_perm_blocked(w("perm_blocked"));
    t.set_connected(w("connected"));
    t.set_phase_note(w("phase_note"));
    t.set_pwd(w("pwd"));
    t.set_new_intro(w("new_intro"));
    t.set_folder_ph(w("folder_ph"));
    t.set_start(w("start"));
    t.set_zoom(w("zoom"));
}

/// `<data>/desktop.json`: what the window remembers between runs. Each writer changes only its own key, under one lock,
/// because the folder is saved from a tokio task and the zoom from the UI thread.
static DESKTOP_JSON: Mutex<()> = Mutex::new(());

/// The remembered settings; empty when the file is missing, unreadable or not a JSON object.
fn desktop_settings(data: &std::path::Path) -> serde_json::Map<String, serde_json::Value> {
    match std::fs::read_to_string(data.join("desktop.json")).ok().and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok()) {
        Some(serde_json::Value::Object(map)) => map,
        _ => serde_json::Map::new(),
    }
}

/// Saves one setting and keeps the others.
fn remember(data: &std::path::Path, key: &str, value: serde_json::Value) {
    let _held = DESKTOP_JSON.lock().unwrap_or_else(|e| e.into_inner());
    let mut map = desktop_settings(data);
    map.insert(key.to_owned(), value);
    if let Err(error) = tenrec::private::write(&data.join("desktop.json"), &serde_json::Value::Object(map).to_string()) {
        tracing::warn!("desktop.json not saved: {error}");
    }
}

fn last_folder(data: &std::path::Path) -> String {
    desktop_settings(data).get("last_cwd").and_then(|v| v.as_str()).map(str::to_owned).unwrap_or_default()
}

fn remember_folder(data: &std::path::Path, cwd: &str) {
    remember(data, "last_cwd", cwd.into());
}

/// The end of a long path for the header.
fn tail_path(path: &str, max: usize) -> String {
    // A Windows path made canonical starts with `\\?\`; it is shown as the plain drive path.
    let path = path.strip_prefix(r"\\?\UNC\").map(|p| format!(r"\\{p}")).unwrap_or_else(|| path.strip_prefix(r"\\?\").unwrap_or(path).to_owned());
    let path = path.as_str();
    if path.chars().count() <= max {
        return path.to_owned();
    }
    let sep = if path.contains('\\') { '\\' } else { '/' };
    let mut parts: Vec<&str> = path.split(['\\', '/']).filter(|p| !p.is_empty()).collect();
    let mut out = parts.pop().unwrap_or("").to_owned();
    while let Some(next) = parts.last() {
        if out.chars().count() + next.chars().count() + 1 > max.saturating_sub(2) {
            break;
        }
        out = format!("{next}{sep}{out}");
        parts.pop();
    }
    format!("…{sep}{out}")
}

fn toast(ui: &AppWindow, text: String) {
    panels::toast_with(ui, text, None, 2600);
}

/// Asks, in the background, for the models of a Codex account that a chat on screen needs for its header (one ask at a time per account,
/// and not again within a minute of a failure), then reads the chats again so the header shows them.
fn ask_codex_models(app: &Arc<App>, account: &str) {
    static TRIED: std::sync::Mutex<Vec<(String, std::time::Instant)>> = std::sync::Mutex::new(Vec::new());
    {
        let mut tried = TRIED.lock().expect("tried lock");
        tried.retain(|(_, at)| at.elapsed() < std::time::Duration::from_secs(60));
        if tried.iter().any(|(id, _)| id == account) {
            return;
        }
        tried.push((account.to_owned(), std::time::Instant::now()));
    }
    let (a, account) = (app.clone(), account.to_owned());
    tokio::spawn(async move {
        if a.registry.codex_models(&account).await.is_ok() {
            // It worked: the minute's wait is not needed.
            TRIED.lock().expect("tried lock").retain(|(id, _)| *id != account);
            refresh_sessions(&a).await;
        }
    });
}

fn toast_later(weak: &slint::Weak<AppWindow>, text: String) {
    tracing::warn!("shown to the person: {text}");
    let _ = weak.upgrade_in_event_loop(move |ui| toast(&ui, text));
}

fn wire(ui: &AppWindow, app: &Arc<App>) {
    let a = app.clone();
    ui.on_open_chat(move |sid| {
        let Some(ui) = a.weak.upgrade() else { return };
        let (b, sid) = (a.clone(), sid.to_string());
        // Unsaved edits of an open file are asked about before the chat changes.
        files::guard_dirty(&ui, &a, move |_| open_chat(&b, sid));
    });

    let a = app.clone();
    // When the form last changed fields by itself: a start right after is held back, the person has not seen what was filled in.
    let filled_at = std::rc::Rc::new(std::cell::Cell::new(None::<std::time::Instant>));
    let held = filled_at.clone();
    ui.on_new_chat(move |cwd, model, index, name, prov_index, prov_name, container, worktree, perm| {
        if held.get().is_some_and(|at| unseen(at.elapsed().as_millis())) {
            held.set(None);
            toast_later(&a.weak, tr(a.lang, "nc_defaults_hold"));
            return;
        }
        let (cwd, model) = (cwd.trim().to_owned(), model.to_string());
        // The pickers' indexes are checked against the names they showed: the lists can change while they are open.
        let Ok(account) = accounts::chosen(index, &name) else {
            toast_later(&a.weak, tr(a.lang, "acct_changed_retry"));
            return;
        };
        let Ok(provider) = prov::chosen(prov_index, &prov_name) else {
            toast_later(&a.weak, tr(a.lang, "prov_changed_retry"));
            return;
        };
        // A provider chat has no account of its own, and a container needs a provider.
        let account = if provider.is_some() { None } else { account };
        // The permission mode is one of the six, by the picker's index, and fits the kind of chat (checked again when it is made).
        let Some(mode) = tenrec::claude::perm::PermMode::ALL.get(perm.max(0) as usize).copied() else {
            toast_later(&a.weak, tr(a.lang, "perm_unknown"));
            return;
        };
        // The same combinations the host refuses, said in the window's language (a worktree chat never runs in a container).
        if let Some(key) = tenrec::registry::mode_refusal(mode, provider.is_some(), container && provider.is_some() && !worktree) {
            toast_later(&a.weak, tr(a.lang, key));
            return;
        }
        let a = a.clone();
        // The new chat replaces the chat on screen: unsaved edits of an open file are asked about before it is made.
        let Some(ui) = a.weak.upgrade() else { return };
        let (a_weak, lang) = (ui.as_weak(), a.lang);
        let chat_name = ui.get_new_name().to_string();
        let make: Box<dyn FnOnce(&AppWindow)> = Box::new(move |ui: &AppWindow| { let a = a.clone(); files::guard_dirty(ui, &a.clone(), move |_| { tokio::spawn(async move {
            let model = (model != "default" && !model.is_empty()).then_some(model);
            // A worktree chat is made in a new git worktree (it cannot also run in a container).
            let made = if worktree {
                a.registry.create_isolated_mode(&cwd, model, provider.as_deref(), account.as_deref(), mode).await
            } else {
                a.registry.create_in_mode(&cwd, model, provider.as_deref(), container && provider.is_some(), account.as_deref(), mode).map(|handle| (handle, None))
            };
            match made {
                Ok((handle, notice)) => {
                    if !chat_name.trim().is_empty() {
                        let _ = handle.rename(chat_name.clone()).await;
                    }
                    if notice == Some("below_top") {
                        toast_later(&a.weak, tr(a.lang, "new_wt_below_top"));
                    }
                    remember_folder(&a.data, &cwd);
                    // What the chat was made with is what the next form for this project starts with.
                    if let Some(info) = handle.info().await {
                        a.registry.remember_defaults(&info.meta, Some(&cwd));
                    }
                    let sid = handle.sid.clone();
                    let b = a.clone();
                    let _ = a.weak.upgrade_in_event_loop(move |ui| {
                        // Edits made while the chat was being made are asked about now, just before the window switches to it.
                        let c = b.clone();
                        files::guard_dirty(&ui, &b, move |ui| {
                            ui.set_new_open(false);
                            // The new chat is what is shown, whichever panel was open before.
                            ui.set_side(0);
                            open_chat(&c, sid);
                        });
                    });
                    refresh_sessions(&a).await;
                }
                Err(message) => toast_later(&a.weak, message),
            }
        }); }); });
        // Skipping every check is asked about first, in words that say what it means; any other mode goes ahead.
        if mode == tenrec::claude::perm::PermMode::Bypass {
            let weak = a_weak.clone();
            panels::ask(&ui, tr(lang, "perm_bypass_confirm"), tr(lang, "perm_bypass_ok"), true, Box::new(move |yes| {
                if let (true, Some(ui)) = (yes, weak.upgrade()) {
                    make(&ui);
                }
            }));
        } else {
            make(&ui);
        }
    });

    // A chat that runs on Codex (the picked card names the account): no provider, container, worktree or permission mode, only the model
    // (from the program's list) and the sandbox. The names the box showed are checked against the list as it is now, and what the chat was made with is not remembered for the
    // next form of the folder (a Claude form is not filled from a Codex chat).
    let a = app.clone();
    ui.on_new_codex_chat(move |cwd, index, name, sandbox, model, network, approvals| {
        let Some(Some(account)) = accounts::codex_chosen(index, &name) else {
            toast_later(&a.weak, tr(a.lang, "acct_changed_retry"));
            return;
        };
        let Some(sandbox) = tenrec::view::new_form::sandbox_at(sandbox) else {
            toast_later(&a.weak, tr(a.lang, "sbx_unknown"));
            return;
        };
        // The model is a name from the program's list ("" is the account's default); the list can be old, and the program has the last word.
        let model = (!model.is_empty()).then(|| model.to_string());
        if model.as_deref().is_some_and(|m| !tenrec::codex::engine::valid_model(m)) {
            toast_later(&a.weak, tr(a.lang, "codex_model_bad"));
            return;
        }
        let cwd = cwd.trim().to_owned();
        let Some(ui) = a.weak.upgrade() else { return };
        let chat_name = ui.get_new_name().to_string();
        let a = a.clone();
        // Unsaved edits of an open file are asked about before the new chat replaces the chat on screen.
        files::guard_dirty(&ui, &a.clone(), move |_| {
            tokio::spawn(async move {
                match a.registry.create_codex(&cwd, &account, sandbox, model, network, if approvals { tenrec::codex::engine::Approvals::OnRequest } else { tenrec::codex::engine::Approvals::Never }) {
                    Ok(handle) => {
                        if !chat_name.trim().is_empty() {
                            let _ = handle.rename(chat_name.clone()).await;
                        }
                        remember_folder(&a.data, &cwd);
                        let sid = handle.sid.clone();
                        let b = a.clone();
                        let _ = a.weak.upgrade_in_event_loop(move |ui| {
                            let c = b.clone();
                            files::guard_dirty(&ui, &b, move |ui| {
                                ui.set_new_open(false);
                                ui.set_side(0);
                                open_chat(&c, sid);
                            });
                        });
                        refresh_sessions(&a).await;
                    }
                    Err(message) => toast_later(&a.weak, message),
                }
            });
        });
    });

    // The models of the Codex account whose card was picked in the form: only the default entry while they are asked for, the program's list
    // when it comes (kept ten minutes), only the default entry again when it cannot be had. An answer for a card that is no longer picked is dropped.
    let a = app.clone();
    ui.global::<NewForm>().on_codex_models(move |index, name| {
        let Some(Some(account)) = accounts::codex_chosen(index, &name) else { return };
        let picked = (index, name.to_string());
        let default_only = || ModelRc::from(Rc::new(VecModel::from(vec![SharedString::from(tr(a.lang, "model_default_opt"))])));
        let Some(ui) = a.weak.upgrade() else { return };
        let form = ui.global::<NewForm>();
        form.set_codex_model(0);
        form.set_codex_labels(default_only());
        form.set_codex_ids(ModelRc::from(Rc::new(VecModel::from(vec![SharedString::from("")]))));
        form.set_codex_state(1);
        let b = a.clone();
        let picked_account = account.clone();
        tokio::spawn(async move {
            let listed = b.registry.codex_models(&account).await;
            let lang = b.lang;
            let _ = b.weak.clone().upgrade_in_event_loop(move |ui| {
                // An answer for a card that is no longer the one picked (or whose account the list now names otherwise) is dropped.
                if ui.get_new_codex() != picked.0 || accounts::codex_chosen(picked.0, &picked.1) != Some(Some(picked_account)) {
                    return;
                }
                let form = ui.global::<NewForm>();
                match listed {
                    Ok(models) if !models.is_empty() => {
                        let mark = tr(lang, "nc_model_default_mark");
                        let labels: Vec<SharedString> = models.iter().map(|m| if m.default { format!("{} ({mark})", m.label).into() } else { m.label.clone().into() }).collect();
                        // The default is the box's first entry and is made with no model at all (the chat then follows the account).
                        let ids: Vec<SharedString> = models.iter().enumerate().map(|(i, m)| if i == 0 && m.default { SharedString::from("") } else { m.id.clone().into() }).collect();
                        form.set_codex_labels(ModelRc::from(Rc::new(VecModel::from(labels))));
                        form.set_codex_ids(ModelRc::from(Rc::new(VecModel::from(ids))));
                        form.set_codex_state(0);
                    }
                    _ => form.set_codex_state(2),
                }
            });
        });
    });

    // A Codex chat's model, between turns: the name the header's list stands for is kept in the chat's file and asked for from the next turn
    // (always by name: the program keeps the model it was last given, so the default is named too).
    let a = app.clone();
    ui.on_set_codex_model(move |index| {
        let Some(ui) = a.weak.upgrade() else { return };
        let ids = ui.get_chat_codex_ids();
        let Some(id) = usize::try_from(index).ok().and_then(|i| ids.row_data(i)) else { return };
        let Some(sid) = a.current.lock().expect("current").sid.clone() else { return };
        let Some(handle) = a.registry.get(&sid) else { return };
        let a = a.clone();
        tokio::spawn(async move {
            match handle.set_model(Some(id.to_string())).await {
                Ok(()) => {
                    toast_later(&a.weak, tr(a.lang, "codex_model_changed"));
                    // The effort the chat asks for stays only if the new model takes it; else the new model's own default is named.
                    if let Some(info) = handle.info().await {
                        if let (tenrec::codex::engine::Engine::Codex { effort: Some(effort), .. }, Some(account)) = (&info.meta.engine, info.meta.account.as_ref()) {
                            if let Some(list) = a.registry.codex_models_cached(&account.id) {
                                if let Some(entry) = list.iter().find(|m| m.id == id.as_str()).filter(|m| !m.efforts.is_empty() && !m.efforts.contains(effort)) {
                                    if let Some(default) = entry.default_effort.clone() {
                                        let _ = handle.set_codex_effort(Some(default)).await;
                                    }
                                }
                            }
                        }
                    }
                }
                Err(message) => toast_later(&a.weak, message),
            }
            refresh_sessions(&a).await;
        });
    });

    // A Codex chat's reasoning effort, between turns: always named (the program keeps the last one it was given, so the default is named too).
    let a = app.clone();
    ui.on_set_codex_effort(move |index| {
        let Some(ui) = a.weak.upgrade() else { return };
        let ids = ui.get_chat_effort_ids();
        let Some(effort) = usize::try_from(index).ok().and_then(|i| ids.row_data(i)) else { return };
        let Some(sid) = a.current.lock().expect("current").sid.clone() else { return };
        let Some(handle) = a.registry.get(&sid) else { return };
        let a = a.clone();
        tokio::spawn(async move {
            match handle.set_codex_effort(Some(effort.to_string())).await {
                Ok(()) => toast_later(&a.weak, tr(a.lang, "codex_effort_changed")),
                Err(message) => toast_later(&a.weak, message),
            }
            refresh_sessions(&a).await;
        });
    });

    // The open chat's model (the lead's, with team mode on): the chat's `claude` is started again with the other model (between turns only).
    let a = app.clone();
    ui.on_set_chat_model(move |name| {
        let Some(sid) = a.current.lock().expect("current").sid.clone() else { return };
        let (a, model) = (a.clone(), tenrec::registry::clean_model(&name));
        tokio::spawn(async move {
            let Some(handle) = a.registry.get(&sid) else { return };
            match handle.set_model(model).await {
                Ok(()) => toast_later(&a.weak, tr(a.lang, "model_changed")),
                Err(message) => toast_later(&a.weak, message),
            }
            refresh_sessions(&a).await;
        });
    });

    let a = app.clone();
    ui.on_set_chat_effort(move |level| {
        let Some(sid) = a.current.lock().expect("current").sid.clone() else { return };
        let (a, level) = (a.clone(), Some(level.to_string()).filter(|l| tenrec::claude::models::valid_effort(l)));
        tokio::spawn(async move {
            let Some(handle) = a.registry.get(&sid) else { return };
            match handle.set_effort(level).await {
                Ok(()) => toast_later(&a.weak, tr(a.lang, "codex_effort_changed")),
                Err(message) => toast_later(&a.weak, message),
            }
            refresh_sessions(&a).await;
        });
    });

    // The open chat's permission mode: between turns only, never to the one that skips every check (that is chosen when a chat is made),
    // and a chat made with it keeps it. This is the window's rule: the host lets such a chat out of it.
    let a = app.clone();
    ui.on_set_chat_perm(move |index| {
        use std::sync::atomic::Ordering::SeqCst;
        let Some(ui) = a.weak.upgrade() else { return };
        if ui.get_chat_perm_danger() {
            toast(&ui, tr(a.lang, "perm_bypass_fixed"));
            return;
        }
        let Some(mode) = tenrec::claude::perm::PermMode::from_switch_index(index) else {
            toast(&ui, tr(a.lang, "perm_unknown"));
            return;
        };
        let Some(sid) = a.current.lock().expect("current").sid.clone() else { return };
        PERM_TICKET.fetch_add(1, SeqCst);
        let pick = PERM_PICK.fetch_add(1, SeqCst) + 1;
        ui.set_perm_busy(true);
        let a = a.clone();
        tokio::spawn(async move {
            // The chat's own mode decides, not what the window shows: a chat made to skip every check is never switched from here.
            let done = match a.registry.get(&sid) {
                Some(handle) => match handle.info().await {
                    Some(info) if info.meta.permission_mode == tenrec::claude::perm::PermMode::Bypass => Err(tr(a.lang, "perm_bypass_fixed")),
                    Some(_) => handle.set_permission_mode(mode).await,
                    None => Err("the session is gone".to_owned()),
                },
                None => Err("the session is gone".to_owned()),
            };
            // Counted here, before the window is told and before the list is read again: that round must be allowed to set the picker.
            PERM_TICKET.fetch_add(1, SeqCst);
            let (b, shown) = (a.clone(), sid.clone());
            let _ = a.weak.upgrade_in_event_loop(move |ui| {
                if PERM_PICK.load(SeqCst) == pick && b.current.lock().expect("current").sid.as_deref() == Some(shown.as_str()) {
                    ui.set_perm_busy(false);
                }
            });
            match done {
                Ok(()) => toast_later(&a.weak, tr(a.lang, "perm_changed")),
                Err(why) => toast_later(&a.weak, fill(&tr(a.lang, "perm_change_failed"), &[("why", why)])),
            }
            refresh_sessions(&a).await;
        });
    });

    // The open chat's name and deleting it.
    let (a, weak) = (app.clone(), ui.as_weak());
    ui.on_toggle_group(move |key| {
        // Kept in the projects file when the folder has a project there (so it holds after a restart); else for this run only.
        let kept = change_project(&a, key.as_str(), |store, id, snap| Ok(store.set_collapsed(id, !snap.collapsed))).is_some_and(|r| r == Ok(true));
        if !kept {
            COLLAPSED.with(|c| {
                let mut c = c.borrow_mut();
                if !c.remove(key.as_str()) {
                    c.insert(key.to_string());
                }
            });
        }
        if let Some(ui) = weak.upgrade() {
            show_sessions(&ui, &a);
        }
    });
    let (a, weak) = (app.clone(), ui.as_weak());
    ui.on_toggle_pin(move |key| {
        change_project(&a, key.as_str(), |store, id, snap| Ok(store.set_pinned(id, !snap.pinned)));
        if let Some(ui) = weak.upgrade() {
            show_sessions(&ui, &a);
        }
    });
    let (a, weak) = (app.clone(), ui.as_weak());
    ui.on_rename_project(move |key, name| {
        // A name that is not fit is told as that; any other refusal (no such project, the file cannot be written) is "not saved".
        if tenrec::projects::clean_name(name.as_str()).is_none() {
            toast_later(&a.weak, fill(&tr(a.lang, "proj_name_bad"), &[("max", "60".to_owned())]));
        } else if !matches!(change_project(&a, key.as_str(), |store, id, _| store.rename(id, name.as_str()).map(|()| true)), Some(Ok(true))) {
            toast_later(&a.weak, tr(a.lang, "proj_not_saved"));
        }
        if let Some(ui) = weak.upgrade() {
            show_sessions(&ui, &a);
        }
    });
    let (a, weak) = (app.clone(), ui.as_weak());
    ui.on_continue_chat(move |index, name| {
        let Some(ui) = weak.upgrade() else { return };
        let Ok(target) = accounts::chosen(index, name.as_str()) else { return };
        let Some(sid) = a.current.lock().expect("current").sid.clone() else { return };
        let body = fill(&tr(a.lang, "cont_confirm"), &[("name", name.to_string())]);
        let b = a.clone();
        panels::ask(&ui, body, tr(a.lang, "cont_go"), false, Box::new(move |ok| {
            if !ok {
                return;
            }
            let (c, sid, target) = (b.clone(), sid.clone(), target.clone());
            tokio::spawn(async move {
                match c.registry.continue_as(&sid, target.as_deref()).await {
                    Ok(handle) => {
                        let new_sid = handle.sid.clone();
                        let d = c.clone();
                        let _ = c.weak.clone().upgrade_in_event_loop(move |_| open_chat(&d, new_sid));
                        refresh_sessions(&c).await;
                    }
                    Err(message) => toast_later(&c.weak, message),
                }
            });
        }));
    });
    let (a, weak) = (app.clone(), ui.as_weak());
    ui.on_switch_engine(move |index, name, perm, sandbox, network, approvals| {
        let Some(ui) = weak.upgrade() else { return };
        let Some(sid) = a.current.lock().expect("current").sid.clone() else { return };
        let to_claude = ui.get_chat_codex();
        let target = if to_claude { accounts::chosen(index, name.as_str()).ok() } else { accounts::codex_chosen(index, name.as_str()).flatten().map(Some) };
        let Some(target) = target else {
            toast_later(&a.weak, tr(a.lang, "acct_changed_retry"));
            return;
        };
        let Some(rights) = tenrec::engine_switch::SwitchRights::from_picks(!to_claude, perm, sandbox, network, approvals) else {
            toast_later(&a.weak, tr(a.lang, if to_claude { "perm_unknown" } else { "sbx_unknown" }));
            return;
        };
        let mut body = fill(&tr(a.lang, if to_claude { "sw_confirm_claude" } else { "sw_confirm_codex" }), &[("name", name.to_string()), ("rights", rights.summary(a.lang))]);
        if rights.widened() {
            body = format!("{body} {}", tr(a.lang, "sw_widened"));
        }
        let b = a.clone();
        panels::ask(&ui, body, tr(a.lang, "sw_go"), rights.widened(), Box::new(move |ok| {
            if !ok {
                return;
            }
            let (c, sid, target) = (b.clone(), sid.clone(), target.clone());
            tokio::spawn(async move {
                match c.registry.switch_engine(&sid, target.as_deref(), rights, c.lang).await {
                    Ok((handle, text)) => {
                        let new_sid = handle.sid.clone();
                        let d = c.clone();
                        let _ = c.weak.clone().upgrade_in_event_loop(move |_| {
                            // Before the chat is opened: opening takes its draft into the message box.
                            DRAFTS.with(|drafts| drafts.borrow_mut().insert(new_sid.clone(), text));
                            open_chat(&d, new_sid);
                            toast_later(&d.weak, tr(d.lang, "sw_done"));
                        });
                        refresh_sessions(&c).await;
                    }
                    Err(message) => toast_later(&c.weak, message),
                }
            });
        }));
    });
    let a = app.clone();
    ui.on_rename_chat(move |text| {
        let Some(sid) = a.current.lock().expect("current").sid.clone() else { return };
        let (a, text) = (a.clone(), text.to_string());
        tokio::spawn(async move {
            let Some(handle) = a.registry.get(&sid) else { return };
            if let Err(message) = handle.rename(text).await {
                toast_later(&a.weak, message);
            }
            refresh_sessions(&a).await;
        });
    });
    // Archive / unarchive the open chat (refused by the chat while it works or waits), and show or hide the archive in the list.
    let a = app.clone();
    ui.on_archive_chat(move |on| {
        let Some(sid) = a.current.lock().expect("current").sid.clone() else { return };
        let a = a.clone();
        tokio::spawn(async move {
            let Some(handle) = a.registry.get(&sid) else { return };
            match handle.set_archived(on).await {
                Ok(()) => refresh_sessions(&a).await,
                Err(_) => toast_later(&a.weak, tr(a.lang, "archive_refused")),
            }
        });
    });
    let a = app.clone();
    ui.on_show_archived_changed(move |on| {
        SHOW_ARCHIVED.with(|s| s.set(on));
        if let Some(ui) = a.weak.upgrade() {
            show_sessions(&ui, &a);
        }
    });
    let a = app.clone();
    ui.on_delete_chat(move || {
        let Some(ui) = a.weak.upgrade() else { return };
        let Some(sid) = a.current.lock().expect("current").sid.clone() else { return };
        let a = a.clone();
        panels::ask(&ui, tr(a.lang, "chat_delete_confirm"), tr(a.lang, "chat_delete_ok"), true, Box::new(move |yes| {
            if !yes {
                return;
            }
            let a = a.clone();
            let sid = sid.clone();
            tokio::spawn(async move {
                match a.registry.delete(&sid).await {
                    Ok(()) => {
                        let b = a.clone();
                        let _ = a.weak.upgrade_in_event_loop(move |ui| close_chat(&ui, &b, &sid));
                        refresh_sessions(&a).await;
                    }
                    Err(message) => toast_later(&a.weak, message),
                }
            });
        }));
    });

    // The folder of the new-chat form is settled: what is remembered for it fills the fields the person has not set by hand.
    let a = app.clone();
    // What the form filled in itself for the folder it last settled on: taken back when the next folder has nothing remembered for it.
    let filled = std::rc::Rc::new(std::cell::Cell::new(Fill::default()));
    let filled_here = filled.clone();
    let stamp = filled_at.clone();
    ui.global::<NewForm>().on_cwd_settled(move |cwd| {
        let Some(ui) = a.weak.upgrade() else { return };
        let cwd = cwd.trim().to_owned();
        if cwd.is_empty() {
            return;
        }
        let form = ui.global::<NewForm>();
        let touched = Touched { model: form.get_touched_model(), account: form.get_touched_acct(), permission: form.get_touched_perm(), worktree: form.get_touched_wt() };
        // The trust reported is the one of the account the form has selected.
        let selected = |ui: &AppWindow| accounts::ids().get(ui.get_new_acct().max(0) as usize).cloned();
        let account_before = ui.get_new_acct();
        let answer = a.registry.project_defaults(&cwd, selected(&ui).as_ref().map(|id| id.as_deref()));
        form.set_trusted(answer["trusted"].as_bool() == Some(true));
        let fill = prefill(&answer, &cwd, touched, &accounts::ids());
        // The fields filled in for the folder before go back to the form's start unless this folder fills them again (or the person took over).
        let start = Fill { model: Some(0), account: Some(ui.global::<Acct>().get_pre_acct()), permission: Some(0), worktree: Some(false) };
        let back = revert(&filled_here.get(), &fill, touched, &start);
        let current = Fill { model: Some(form.get_model()), account: Some(ui.get_new_acct()), permission: Some(ui.get_new_perm()), worktree: Some(ui.get_new_worktree()) };
        if differs(&fill, &current) || back != Fill::default() {
            stamp.set(Some(std::time::Instant::now()));
        }
        if let Some(i) = back.model {
            form.set_model(i);
        }
        if let Some(i) = back.account {
            ui.set_new_acct(i);
        }
        if let Some(i) = back.permission {
            ui.set_new_perm(i);
        }
        if let Some(on) = back.worktree {
            ui.set_new_worktree(on);
        }
        filled_here.set(fill);
        if let Some(i) = fill.model {
            form.set_model(i);
        }
        if let Some(i) = fill.account {
            ui.set_new_acct(i);
        }
        if let Some(i) = fill.permission {
            ui.set_new_perm(i);
        }
        if let Some(on) = fill.worktree {
            ui.set_new_worktree(on);
            // A worktree chat never runs in a container.
            if on {
                ui.set_new_container(false);
            }
        }
        form.set_used(fill.any());
        // Filling in another account asks for that account's trust.
        if ui.get_new_acct() != account_before {
            let again = a.registry.project_defaults(&cwd, selected(&ui).as_ref().map(|id| id.as_deref()));
            form.set_trusted(again["trusted"].as_bool() == Some(true));
        }
    });
    // The folders chats were lately made in, offered under the folder field when the form opens; a click fills the folder like picking it.
    let a = app.clone();
    ui.global::<NewForm>().on_refresh_recent(move || {
        let a = a.clone();
        tokio::spawn(async move {
            let folders = a.registry.recent_projects().await;
            let _ = a.weak.upgrade_in_event_loop(move |ui| {
                let rows: Vec<SharedString> = folders.into_iter().map(SharedString::from).collect();
                ui.global::<NewForm>().set_recent(ModelRc::from(Rc::new(VecModel::from(rows))));
            });
        });
    });
    let weak = ui.as_weak();
    ui.global::<NewForm>().on_pick_recent(move |folder| {
        let Some(ui) = weak.upgrade() else { return };
        ui.set_new_cwd(folder.clone());
        ui.global::<NewForm>().invoke_cwd_settled(folder);
    });
    // "Forget": the trust remembered for this folder (for the account its remembered settings name) goes; new chats ask again.
    let a = app.clone();
    ui.global::<NewForm>().on_forget_trust(move || {
        let Some(ui) = a.weak.upgrade() else { return };
        let cwd = ui.get_new_cwd().trim().to_owned();
        // Forgotten for the account the form has selected, the one whose trust it reported.
        let account = accounts::ids().get(ui.get_new_acct().max(0) as usize).cloned().flatten();
        if a.registry.forget_trust(&cwd, account.as_deref()) {
            ui.global::<NewForm>().set_trusted(false);
            toast(&ui, tr(a.lang, "nc_trust_forgotten"));
        }
    });
    // "Use defaults": the form's own starting values, and the fields stay as they are even if the folder is settled again.
    let a = app.clone();
    let reset_stamp = filled_at.clone();
    ui.global::<NewForm>().on_reset_defaults(move || {
        let Some(ui) = a.weak.upgrade() else { return };
        filled.set(Fill::default());
        reset_stamp.set(None);
        let form = ui.global::<NewForm>();
        form.set_model(0);
        ui.set_new_perm(0);
        ui.set_new_worktree(false);
        ui.set_new_acct(ui.global::<Acct>().get_pre_acct());
        form.set_touched_model(true);
        form.set_touched_acct(true);
        form.set_touched_perm(true);
        form.set_touched_wt(true);
        form.set_used(false);
    });

    // "Browse…": the system's folder picker, over the window.
    let (lang, weak) = (app.lang, ui.as_weak());
    ui.on_pick_folder(move || {
        let Some(ui) = weak.upgrade() else { return };
        let start = ui.get_new_cwd().to_string();
        pick_folder(&ui, lang, start, |ui, busy| ui.set_picking(busy), |ui, path| {
            ui.set_new_cwd(path.clone().into());
            ui.global::<NewForm>().invoke_cwd_settled(path.into());
        });
    });

    let a = app.clone();
    ui.on_send(move |text| {
        // Shell mode: the line is a command for the terminal's shell, not a message to the chat.
        if let Some(ui) = a.weak.upgrade() {
            if ui.get_shell_mode() {
                // Attachments alone are not a command.
                if text.trim().is_empty() {
                    return;
                }
                if term::run_line(&ui, &a, text.trim()) {
                    ui.set_draft(SharedString::new());
                } else {
                    toast(&ui, tr(a.lang, "shell_refused"));
                }
                return;
            }
        }
        send_text(&a, text.trim().to_owned(), true)
    });

    let a = app.clone();
    ui.on_stop(move || {
        let Some(sid) = a.current.lock().expect("current").sid.clone() else { return };
        let a = a.clone();
        tokio::spawn(async move {
            if let Some(handle) = a.registry.get(&sid) {
                if let Err(message) = handle.interrupt().await {
                    toast_later(&a.weak, message);
                }
            }
        });
    });

    // The stop of one background job of the open chat: asked only for an id the chat's last list holds, and the chat itself asks again.
    let a = app.clone();
    ui.on_stop_task(move |id| {
        let (sid, listed) = {
            let cur = a.current.lock().expect("current");
            (cur.sid.clone(), cur.transcript.head.bg_tasks.iter().any(|t| t.id == id.as_str()))
        };
        let Some(sid) = sid else { return };
        let Some(ui) = a.weak.upgrade() else { return };
        if !listed {
            toast(&ui, tr(a.lang, "bg_stale"));
            return;
        }
        let a = a.clone();
        let id = id.to_string();
        // A second click while the first is unanswered would reach the program as a second stop for a job it is already ending.
        if !a.stopping.lock().expect("stopping").insert((sid.clone(), id.clone())) {
            return;
        }
        tokio::spawn(async move {
            if let Some(handle) = a.registry.get(&sid) {
                if let Err(why) = handle.stop_task(id.clone()).await {
                    toast_later(&a.weak, fill(&tr(a.lang, "bg_stop_failed"), &[("why", why)]));
                }
            }
            a.stopping.lock().expect("stopping").remove(&(sid, id));
        });
    });

    let a = app.clone();
    ui.on_toggle(move |key| {
        a.current.lock().expect("current").transcript.toggle(&key);
        NO_FOLLOW.with(|f| f.set(true));
        push(&a);
    });

    let a = app.clone();
    ui.on_copy(move |text| copy_text(&a, text.to_string()));
    // The chat as one selectable text, and the copy of a message or of everything.
    let (a, weak) = (app.clone(), ui.as_weak());
    ui.on_text_view_set(move |on| {
        if let Some(ui) = weak.upgrade() {
            show_plain(&ui, &a, on);
        }
    });
    // The debug view: how the chat's claude was last started and what happened since.
    let (a, weak) = (app.clone(), ui.as_weak());
    ui.on_debug_view_set(move |on| {
        if let Some(ui) = weak.upgrade() {
            if on {
                ui.set_debug_api(a.registry.settings().get().debug_api);
                show_debug(&a);
            } else {
                ui.set_debug_text(SharedString::new());
            }
        }
    });
    let a = app.clone();
    ui.on_debug_refresh(move || show_debug(&a));
    let (a, weak) = (app.clone(), ui.as_weak());
    ui.on_debug_copy(move || {
        if let Some(ui) = weak.upgrade() {
            copy_text(&a, ui.get_debug_text().to_string());
        }
    });
    let (a, weak) = (app.clone(), ui.as_weak());
    ui.on_debug_api_set(move |on| {
        a.registry.settings().update(|s| s.debug_api = on);
        if let Some(ui) = weak.upgrade() {
            ui.set_debug_api(on);
        }
        show_debug(&a);
    });
    let (a, weak) = (app.clone(), ui.as_weak());
    ui.on_debug_restart(move || {
        let (a, weak) = (a.clone(), weak.clone());
        tokio::spawn(async move {
            let sid = a.current.lock().expect("current").sid.clone();
            let Some(handle) = sid.and_then(|sid| a.registry.get(&sid)) else { return };
            let message = match handle.prepare().await {
                Ok(()) => tr(a.lang, "dbg_restart_ok"),
                Err(why) => why,
            };
            let _ = weak.upgrade_in_event_loop(move |ui| toast(&ui, message));
        });
    });
    // The gateway of the open chat: switched between turns; turning it on asks first (the conversation so far goes to the gateway).
    let (a, weak) = (app.clone(), ui.as_weak());
    ui.on_gw_picked(move |index, name| {
        let Some(ui) = weak.upgrade() else { return };
        let logins = prov::login_list();
        let target: Option<String> = if index <= 0 {
            None
        } else {
            match logins.get(index as usize - 1) {
                Some((id, shown)) if shown.as_str() == name.as_str() => Some(id.clone()),
                _ => {
                    toast(&ui, tr(a.lang, "gw_stale"));
                    return;
                }
            }
        };
        let Some(sid) = a.current.lock().expect("current").sid.clone() else { return };
        let go = {
            let a = a.clone();
            move |target: Option<String>, sid: String| {
                tokio::spawn(async move {
                    let Some(handle) = a.registry.get(&sid) else { return };
                    match handle.set_provider(target).await {
                        Ok(()) => toast_later(&a.weak, tr(a.lang, "gw_changed")),
                        Err(message) => toast_later(&a.weak, message),
                    }
                    refresh_sessions(&a).await;
                });
            }
        };
        match target {
            None => go(None, sid),
            Some(id) => {
                let (b, restore) = (a.clone(), ui.get_gw_idx());
                let _ = restore;
                crate::panels::ask(&ui, tr(b.lang, "gw_confirm"), tr(b.lang, "gw_confirm_btn"), true, Box::new(move |ok| {
                    if ok {
                        go(Some(id), sid);
                    } else {
                        // Back to what the chat has: the picker is set again from the chat's own state.
                        let b2 = b.clone();
                        tokio::spawn(async move { refresh_sessions(&b2).await });
                    }
                }));
            }
        }
    });
    let (a, weak) = (app.clone(), ui.as_weak());
    ui.on_refresh_plain(move || {
        if let Some(ui) = weak.upgrade() {
            show_plain(&ui, &a, true);
        }
    });
    let a = app.clone();
    ui.on_copy_all(move || {
        let text = a.current.lock().expect("current").transcript.plain_text();
        if !text.is_empty() {
            copy_text(&a, text);
        }
    });
    let a = app.clone();
    ui.on_copy_msg(move |key| {
        let text = a.current.lock().expect("current").transcript.message_text(key.as_str());
        if let Some(text) = text {
            copy_text(&a, text);
        }
    });
    let a = app.clone();
    ui.on_link(move |url| copy_text(&a, url.to_string()));

    // A rule to remember: the request stays on the screen until the host accepts the rule (its "resolved" event closes it); a refusal
    // is told and the request waits for another answer.
    let a = app.clone();
    ui.on_grant_perm(move |request_id, grant| {
        let (request_id, grant) = (request_id.to_string(), grant.to_string());
        let sid = {
            let cur = a.current.lock().expect("current");
            let Some(sid) = cur.sid.clone() else { return };
            if !cur.transcript.pending.iter().any(|p| p["request_id"].as_str() == Some(request_id.as_str())) {
                return;
            }
            sid
        };
        let grant = if grant == "always" { tenrec::session::Grant::Always } else { tenrec::session::Grant::Session };
        let a = a.clone();
        tokio::spawn(async move {
            if let Some(handle) = a.registry.get(&sid) {
                if let Err(message) = handle.answer(request_id, true, None, grant).await {
                    toast_later(&a.weak, message);
                }
            }
        });
    });

    let a = app.clone();
    ui.on_answer_perm(move |request_id, allow, remember, reason| {
        let request_id = request_id.to_string();
        let sid = {
            let mut cur = a.current.lock().expect("current");
            let Some(sid) = cur.sid.clone() else { return };
            // The answer is for the request the dialog shows, and only while it still waits: a second click, a repeated Esc or a
            // request resolved elsewhere never answers another one the person has not seen.
            if !cur.transcript.pending.iter().any(|p| p["request_id"].as_str() == Some(request_id.as_str())) {
                return;
            }
            // Closed at once; the chat's own "resolved" event confirms it.
            cur.transcript.pending.retain(|p| p["request_id"].as_str() != Some(request_id.as_str()));
            sid
        };
        push(&a);
        let reason = reason.trim().to_owned();
        let a = a.clone();
        tokio::spawn(async move {
            if let Some(handle) = a.registry.get(&sid) {
                let message = (!allow && !reason.is_empty()).then_some(reason);
                if let Err(message) = handle.permission(request_id, allow, message, remember && allow).await {
                    toast_later(&a.weak, message);
                }
            }
        });
    });
}

/// Sends a message to the open chat. From the composer the draft is cleared and put back if the message was not sent; a message
/// the window makes itself (a team-mode command) leaves the draft alone.
fn send_text(a: &Arc<App>, text: String, from_composer: bool) {
    let Some(sid) = a.current.lock().expect("current").sid.clone() else { return };
    // The images being attached go with a message from the composer; a message the window makes itself carries none.
    let (images, held) = match a.weak.upgrade() {
        Some(ui) if from_composer => attach::take(&ui),
        _ => (Vec::new(), Vec::new()),
    };
    if text.is_empty() && images.is_empty() {
        return;
    }
    if from_composer {
        if let Some(ui) = a.weak.upgrade() {
            ui.set_draft(SharedString::new());
        }
    }
    stick_briefly();
    let a = a.clone();
    tokio::spawn(async move {
        let Some(handle) = a.registry.get(&sid) else { return };
        if let Err(message) = handle.send(text.clone(), images).await {
            // Not sent: the text and the images go back into the composer, unless something new was typed or another chat is
            // open (the draft is shared by every chat).
            let b = a.clone();
            let _ = a.weak.upgrade_in_event_loop(move |ui| {
                let here = b.current.lock().expect("current").sid.as_deref() == Some(sid.as_str());
                if from_composer && ui.get_draft().is_empty() && here {
                    ui.set_draft(text.into());
                    attach::restore(&ui, held);
                } else {
                    // The words cannot go back, but the files are not lost.
                    attach::keep(&ui, &sid, here, held);
                }
            });
            toast_later(&a.weak, message);
        }
    });
}

/// The system's folder picker, over the window. The field next to it stays editable (a pasted path, a UNC path, a desktop with no
/// picker), and a cancelled pick changes nothing. `busy` says whether a picker is open; `done` gets the chosen folder.
pub fn pick_folder(ui: &AppWindow, lang: Lang, start: String, busy: fn(&AppWindow, bool), done: fn(&AppWindow, String)) {
    // Windows's picker is modal over the window, so the button waits for it. A Linux portal can answer late or never (or show
    // its window elsewhere): there the button stays usable.
    busy(ui, cfg!(windows));
    let typed = PathBuf::from(start.trim());
    let mut dialog = rfd::AsyncFileDialog::new().set_title(tr(lang, "folder_pick_title"));
    if typed.is_dir() {
        dialog = dialog.set_directory(&typed);
    } else if let Some(home) = tenrec::platform::home_dir() {
        dialog = dialog.set_directory(home);
    }
    let handle = ui.window().window_handle();
    let picked = dialog.set_parent(&handle).pick_folder();
    let weak = ui.as_weak();
    let started = slint::spawn_local(async move {
        let picked = picked.await;
        let Some(ui) = weak.upgrade() else { return };
        busy(&ui, false);
        if let Some(folder) = picked {
            match folder.path().to_str() {
                Some(path) => done(&ui, path.to_owned()),
                None => toast(&ui, tr(lang, "folder_bad")),
            }
        }
    });
    if started.is_err() {
        busy(ui, false);
    }
}

/// Copies the Mermaid text of a dependency graph and says what it is for.
fn copy_quiet_toast(app: &Arc<App>, text: String) {
    if copy_quiet(text) {
        toast_later(&app.weak, tr(app.lang, "dep_copied"));
    }
}

fn copy_text(app: &Arc<App>, text: String) {
    if copy_quiet(text) {
        toast_later(&app.weak, tr(app.lang, "copied"));
    }
}

/// Puts text on the clipboard; true when it is there.
fn copy_quiet(text: String) -> bool {
    CLIPBOARD.with(|c| {
        let mut c = c.borrow_mut();
        if c.is_none() {
            *c = arboard::Clipboard::new().ok();
        }
        let ok = c.as_mut().is_some_and(|c| c.set_text(text).is_ok());
        if !ok {
            // Made again on the next copy.
            *c = None;
        }
        ok
    })
}

/// Opens a chat: its log is read from the start, then its live events follow.
/// The chat on screen was deleted: the window shows no chat (nothing is switched to without a click).
fn close_chat(ui: &AppWindow, app: &Arc<App>, sid: &str) {
    {
        let mut cur = app.current.lock().expect("current");
        if cur.sid.as_deref() != Some(sid) {
            return;
        }
        if let Some(task) = cur.follow.take() {
            task.abort();
        }
        cur.epoch += 1;
        cur.sid = None;
        cur.transcript = Transcript::new(app.lang);
    }
    // The chat is gone: so is what was typed for it.
    DRAFTS.with(|d| d.borrow_mut().remove(sid));
    ui.set_draft(SharedString::new());
    attach::forget(ui, sid);
    SHOWN.with(|s| s.borrow_mut().clear());
    if let Some(ui) = app.weak.upgrade() {
        shots::reset(&ui);
    }
    ROWS.with(|r| {
        if let Some(rows) = r.borrow().as_ref() {
            rows.set_vec(Vec::new());
        }
    });
    ui.set_has_chat(false);
    ui.set_bg_open(false);
    ui.set_text_view(false);
    show_plain(ui, app, false);
    ui.set_chat_title(SharedString::new());
    ui.set_chat_account(SharedString::new());
    ui.set_chat_perm(SharedString::new());
    ui.set_perm_open(false);
    ui.set_perm_busy(false);
    ui.set_chat_codex(false);
    ui.set_chat_perm_danger(false);
    ui.set_perm_idx(0);
    team::reset(ui);
    files::reset(ui);
    changed::reset(ui);
}

/// The chat follows its end for the moment after a message is sent or a chat is opened (its rows are measured as they come into view);
/// after that it follows only while the person is at the end, so scrolling up during a running turn is left alone.
fn stick_briefly() {
    STICK.with(|s| s.set(true));
    slint::Timer::single_shot(Duration::from_millis(1500), || STICK.with(|s| s.set(false)));
}

fn open_chat(app: &Arc<App>, sid: String) {
    let (epoch, left) = {
        let mut cur = app.current.lock().expect("current");
        if let Some(task) = cur.follow.take() {
            task.abort();
        }
        cur.epoch += 1;
        let left = cur.sid.replace(sid.clone());
        cur.transcript = Transcript::new(app.lang);
        (cur.epoch, left)
    };
    let left_att = left.clone();
    // The composer belongs to the chat: what was typed stays with the chat that was left, and the opened chat has its own.
    if let Some(ui) = app.weak.upgrade() {
        DRAFTS.with(|d| {
            let mut d = d.borrow_mut();
            if let Some(old) = left {
                let text = ui.get_draft().to_string();
                if text.is_empty() {
                    d.remove(&old);
                } else {
                    d.insert(old, text);
                }
            }
            ui.set_draft(d.remove(&sid).unwrap_or_default().into());
            // A restored draft is not being typed: the "/" menu stays shut until the person types.
            ui.global::<Slash>().set_open(false);
        });
    }
    SHOWN.with(|s| s.borrow_mut().clear());
    stick_briefly();
    ROWS.with(|r| {
        if let Some(rows) = r.borrow().as_ref() {
            rows.set_vec(Vec::new());
        }
    });
    if let Some(ui) = app.weak.upgrade() {
        ui.set_has_chat(true);
        ui.set_bg_open(false);
        ui.set_text_view(false);
        show_plain(&ui, app, false);
        ui.set_chat_title(SharedString::new());
        ui.set_chat_account(SharedString::new());
        ui.set_chat_perm(SharedString::new());
        ui.set_perm_open(false);
        ui.set_perm_busy(false);
        ui.set_chat_codex(false);
        ui.set_chat_perm_danger(false);
        ui.set_perm_idx(0);
        ui.set_model_name(tr(app.lang, "model_default").into());
        ui.set_deny_text(SharedString::new());
        ui.set_turn_cost(SharedString::new());
        ui.set_turn_tokens(SharedString::new());
        ui.set_ctx_level(0);
        ui.set_crumb_branch(SharedString::new());
        term::reset(&ui, app);
        // Shell mode belongs to the chat it was turned on in.
        ui.set_shell_mode(false);
        team::reset(&ui);
        // The Team page shows the new chat's team settings, contract and project guard rules.
        team::load_quiet(&ui, app);
        // The Team page may be on screen (the page itself does not change with the chat): its guard rules are the new project's.
        if ui.get_side() == 6 {
            team::gf_open(&ui, app);
        }
        attach::switch(&ui, left_att.as_deref(), &sid);
        files::reset(&ui);
        changed::reset(&ui);
        // The VHDB page is on screen: it reads the new chat's project.
        if ui.get_side() == 7 {
            vhdb::open(&ui, app);
        }
        // The Files tab is on screen: it lists the new chat's folder (the tab was not opened, so nothing else would).
        if ui.get_side() == 4 {
            files::panel_open(&ui, app);
        }
        wt::reset(&ui);
        proj::reset(&ui);
        ui.invoke_focus_composer();
    }
    let a = app.clone();
    let task = tokio::spawn(async move { follow(a, sid, epoch).await });
    app.current.lock().expect("current").follow = Some(task);
    let a = app.clone();
    tokio::spawn(async move { refresh_sessions(&a).await });
}

async fn follow(app: Arc<App>, sid: String, epoch: u64) {
    let Some(handle) = app.registry.get(&sid) else { return };
    let Some((missed, mut rx)) = handle.subscribe(0).await else { return };
    let mut last = 0;
    {
        let mut cur = app.current.lock().expect("current");
        if cur.epoch != epoch {
            return;
        }
        cur.transcript.replaying = true;
        for envelope in &missed {
            last = last.max(envelope.seq);
            cur.transcript.apply(&envelope.kind, &envelope.data, envelope.ts);
        }
        cur.transcript.replaying = false;
    }
    push(&app);
    // The window is updated at most every 33 ms, and at the latest 33 ms after a change: the deadline is set by the first change
    // and kept while more events arrive, so a continuous stream is shown as it comes.
    let mut dirty = false;
    let mut deadline: Option<tokio::time::Instant> = None;
    loop {
        if dirty && deadline.is_none() {
            deadline = Some(tokio::time::Instant::now() + Duration::from_millis(33));
        }
        let until = deadline.unwrap_or_else(|| tokio::time::Instant::now() + Duration::from_secs(3600));
        tokio::select! {
            got = rx.recv() => match got {
                Ok(envelope) => {
                    last = last.max(envelope.seq);
                    let mut cur = app.current.lock().expect("current");
                    if cur.epoch != epoch {
                        return;
                    }
                    cur.transcript.apply(&envelope.kind, &envelope.data, envelope.ts);
                    dirty = true;
                    // The core refused a message in a project whose settings need a decision (a live event, never replayed), or the
                    // decision was taken: the card follows.
                    if matches!(envelope.kind.as_str(), "project_check" | "project_cfg") {
                        let (a, data, kind) = (app.clone(), envelope.data.clone(), envelope.kind.clone());
                        let _ = app.weak.upgrade_in_event_loop(move |ui| {
                            if a.current.lock().expect("current").epoch == epoch {
                                if kind == "project_check" { proj::show(&ui, &a, &data) } else { proj::close(&ui) }
                            }
                        });
                    }
                    // What the model menu shows changed (the program said what it offers, or a pick was taken).
                    if matches!(envelope.kind.as_str(), "models" | "model" | "effort") {
                        let a = app.clone();
                        tokio::spawn(async move { refresh_sessions(&a).await });
                    }
                    // A turn ended: the file open in the editor may have been changed by it.
                    if envelope.kind == "claude" && envelope.data["type"] == "result" {
                        let a = app.clone();
                        let _ = app.weak.upgrade_in_event_loop(move |ui| {
                            if a.current.lock().expect("current").epoch == epoch {
                                files::check_disk(&ui, &a);
                                changed::check_disk(&ui, &a);
                            }
                        });
                    }
                }
                // Events were dropped for a slow reader: take them again from the log, so a permission is never missed.
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {
                    let Some((again, fresh)) = handle.subscribe(last).await else { return };
                    rx = fresh;
                    let mut cur = app.current.lock().expect("current");
                    if cur.epoch != epoch {
                        return;
                    }
                    let mut ended = false;
                    for envelope in again {
                        last = last.max(envelope.seq);
                        cur.transcript.apply(&envelope.kind, &envelope.data, envelope.ts);
                        ended |= envelope.kind == "claude" && envelope.data["type"] == "result";
                    }
                    dirty = true;
                    drop(cur);
                    if ended {
                        let a = app.clone();
                        let _ = app.weak.upgrade_in_event_loop(move |ui| {
                            if a.current.lock().expect("current").epoch == epoch {
                                files::check_disk(&ui, &a);
                                changed::check_disk(&ui, &a);
                            }
                        });
                    }
                }
                Err(_) => return,
            },
            _ = tokio::time::sleep_until(until) => {
                if dirty {
                    push(&app);
                    dirty = false;
                }
                deadline = None;
            }
        }
    }
}

/// Puts the chat as text on the text view (or takes it off): a snapshot, taken now, of the chat's text as it is copied.
/// Makes the debug text of the open chat (its events, how its claude was started, the end of the CLI's own log) and puts it on screen.
fn show_debug(app: &Arc<App>) {
    let app = app.clone();
    tokio::spawn(async move {
        let sid = app.current.lock().expect("current").sid.clone();
        let Some(sid) = sid else { return };
        let Some(handle) = app.registry.get(&sid) else { return };
        let Some((events, _)) = handle.subscribe(0).await else { return };
        let log = handle.debug_log().await;
        let info = handle.info().await;
        let head = tenrec::view::debug::DebugHead {
            sid: sid.clone(),
            state: info
                .as_ref()
                .map(|i| match i.state {
                    tenrec::session::State::Idle => "idle".to_owned(),
                    tenrec::session::State::Running => "running".to_owned(),
                    tenrec::session::State::Exited { code } => format!("exited (code {})", code.map_or("none".to_owned(), |c| c.to_string())),
                })
                .unwrap_or_default(),
            model: info.as_ref().and_then(|i| i.meta.model.clone()),
            endpoint: info.as_ref().map(|i| match (&i.meta.provider, &i.meta.account) {
                (Some(p), Some(a)) => format!("→ {} · {}", p.host, a.name),
                (Some(p), _) => format!("→ {}", p.host),
                (None, Some(a)) => a.name.clone(),
                _ => String::new(),
            }).unwrap_or_default(),
            api_log: app.registry.settings().get().debug_api,
        };
        let text = tenrec::view::debug::debug_text(&head, &events, log.as_deref(), app.lang);
        let _ = app.weak.upgrade_in_event_loop(move |ui| {
            // Only while the view is open, and for the chat it was made for.
            if ui.get_debug_view() {
                ui.set_debug_text(text.into());
                ui.set_debug_gen(ui.get_debug_gen().wrapping_add(1));
            }
        });
    });
}

fn show_plain(ui: &AppWindow, app: &Arc<App>, on: bool) {
    if !on {
        PLAIN.with(|p| p.borrow_mut().clear());
        ui.set_chat_plain(SharedString::new());
        ui.set_chat_plain_note(SharedString::new());
        ui.set_chat_plain_stale(false);
        return;
    }
    let text = app.current.lock().expect("current").transcript.plain_text();
    let (tail, left) = tenrec::view::transcript::tail_chars(&text, PLAIN_MAX_CHARS);
    ui.set_chat_plain(tail.into());
    ui.set_chat_plain_note(if left > 0 { fill(&tr(app.lang, "plain_cut"), &[("n", left.to_string())]).into() } else { SharedString::new() });
    ui.set_chat_plain_stale(false);
    ui.set_plain_gen(ui.get_plain_gen().wrapping_add(1));
    PLAIN.with(|p| *p.borrow_mut() = text);
}

/// Sends what the chat on screen looks like now to the window.
fn push(app: &Arc<App>) {
    let (rows, head, perm, title, epoch, changed) = {
        let cur = app.current.lock().expect("current");
        let perm = cur.transcript.pending.first().cloned().map(|p| (p, cur.transcript.pending.len()));
        // The files this chat changed are asked for only when that list has changed since the window last showed it.
        let gen = cur.transcript.changed_gen;
        let project = changed::project_for(cur.sid.as_deref().unwrap_or_default());
        let changed = changed::wants(gen, &project).then(|| (gen, project, cur.transcript.changes.rows(), cur.transcript.changes.extra));
        (cur.transcript.rows(), cur.transcript.head.clone(), perm, cur.transcript.first_text.clone(), cur.epoch, changed)
    };
    let lang = app.lang;
    let has_perm = perm.is_some();
    let weak = app.weak.clone();
    let a = app.clone();
    let _ = weak.upgrade_in_event_loop(move |ui| {
        if a.current.lock().expect("current").epoch != epoch {
            return;
        }
        let hold = NO_FOLLOW.with(|f| f.replace(false));
        let follow = !hold && (ui.get_at_bottom() || STICK.with(|s| s.get()) || SHOWN.with(|s| s.borrow().is_empty()));
        apply_rows(rows, &a);
        if ui.get_text_view() && !ui.get_chat_plain_stale() {
            // The text on screen is a snapshot (a drag and a scroll must not be undone): a note says when the chat has moved on.
            let now = a.current.lock().expect("current").transcript.plain_text();
            if PLAIN.with(|p| *p.borrow() != now) {
                ui.set_chat_plain_stale(true);
            }
        }
        let state = if head.state.is_empty() { "idle".to_owned() } else { head.state.clone() };
        ui.set_state(state.clone().into());
        // An idle chat that has work in the background is waiting for it (the model goes on by itself when it ends).
        let label = if state == "idle" && !head.bg_tasks.is_empty() { fill(&tr(lang, "state_bg"), &[("n", head.bg_tasks.len().to_string())]) } else { tr(lang, &state) };
        ui.set_state_label(label.into());
        // The line above the message box: only while the chat is idle (a running one shows its own work).
        let banner = if state == "idle" && !head.bg_tasks.is_empty() {
            let what = head.bg_tasks.iter().take(2).map(|t| t.label.clone()).collect::<Vec<_>>().join(" · ");
            fill(&tr(lang, "bg_banner"), &[("n", head.bg_tasks.len().to_string()), ("what", what)])
        } else if !head.bg_tasks.is_empty() && state != "exited" {
            // A running chat shows its own work; the line only says how many jobs there are, with the list and the stops behind it.
            fill(&tr(lang, "bg_title"), &[("n", head.bg_tasks.len().to_string())])
        } else {
            String::new()
        };
        // The list of jobs closes when there is no line for it any more.
        if banner.is_empty() {
            ui.set_bg_open(false);
        }
        ui.set_bg_note(banner.into());
        let can_stop = state != "exited";
        let rows: Vec<BgRow> = head
            .bg_tasks
            .iter()
            .map(|t| BgRow {
                id: t.id.clone().into(),
                label: t.label.clone().into(),
                kind: match t.kind {
                    BgKind::Bash => 0,
                    BgKind::Agent => 1,
                    BgKind::Other => 2,
                },
                can_stop: can_stop && t.stoppable(),
            })
            .collect();
        ui.set_bg_rows(ModelRc::new(VecModel::from(rows)));
        if let Some((cost, tokens)) = &head.turn {
            ui.set_turn_cost(cost.clone().unwrap_or_default().into());
            ui.set_turn_tokens(tokens.clone().unwrap_or_default().into());
        }
        // The chat's size against the model's window, when a result has named the window; the colour says how full it is.
        let level = match (head.ctx_used, head.ctx_max) {
            (Some(used), Some(max)) => tenrec::view::transcript::context_pressure(used, max).1.level(),
            _ => 0,
        };
        ui.set_ctx_level(level);
        let mut tokens = tenrec::view::transcript::context_line(head.ctx_used, head.ctx_max).or_else(|| head.turn.as_ref().and_then(|t| t.1.clone()));
        if let (Some(text), Some(pct)) = (tokens.as_mut(), head.cache_pct) {
            text.push_str(&format!(" · {} {pct}%", tr(lang, "cache_hit")));
        }
        if let Some(text) = tokens {
            ui.set_turn_tokens(text.into());
        }
        if let Some(model) = &head.model {
            ui.set_model_name(model_label(model).into());
        }
        // The header's name is the chat's own (kept in its meta, put on screen by the list refresh): not the first message's words, which
        // would show for a moment as if the name had been reset.
        let _ = title;
        let view = perm_view(perm, lang, &a.cwd.lock().expect("cwd").clone().unwrap_or_default(), &a.current.lock().expect("current").sid.clone().unwrap_or_default());
        // A new request starts with an empty reason.
        let closed = view.request_id.is_empty() && !ui.get_perm().request_id.is_empty();
        if view.request_id != ui.get_perm().request_id {
            ui.set_deny_text(SharedString::new());
        }
        ui.set_perm(view);
        if let Some((gen, project, files, extra)) = &changed {
            changed::update(&ui, &a, *gen, project, files, *extra);
        }
        team::apply(&ui, state != "running" && !has_perm, &tenrec::view::subuse::sub_line(&head.sub_use, lang));
        // The dialog took focus with it: back to the composer, so typing and the zoom keys keep working.
        if closed {
            ui.invoke_focus_composer();
        }
        // The turn is over: the list stops following the end once it has shown it.
        if state != "running" && !head.state.is_empty() {
            STICK.with(|s| s.set(false));
        }
        if follow {
            // Twice: rows of different heights are measured as they come into view, so the end moves once more.
            for ms in [16, 150, 400, 900] {
                let weak = ui.as_weak();
                slint::Timer::single_shot(Duration::from_millis(ms), move || {
                    if let Some(ui) = weak.upgrade() {
                        ui.invoke_scroll_bottom();
                    }
                });
            }
        }
    });
}

fn perm_view(perm: Option<(serde_json::Value, usize)>, lang: Lang, cwd: &str, sid: &str) -> PermView {
    let Some((p, count)) = perm else { return PermView::default() };
    // A person decides from what this card says: an invisible character (a right-to-left override, a zero-width one) is written out
    // as <U+202E>, not dropped, so that what would run is shown as it is. Secrets are not hidden here: the person has to see what they allow.
    let see = |text: &str| -> SharedString { tenrec::workbench::risk::reveal_invisible(text).into() };
    let tool = p["tool_name"].as_str().unwrap_or_default();
    // A question of a Codex program: what is shown is what would be run outside the sandbox, with a fixed warning in the window's language.
    let escape = p["sandbox_escape"] == true;
    let title_text = if escape { tr(lang, "apr_title") } else { p["display_name"].as_str().filter(|s| !s.is_empty()).unwrap_or(tool).to_owned() };
    let title = title_text.as_str();
    let suggestions = match p.get("permission_suggestions") {
        Some(serde_json::Value::Array(list)) if !list.is_empty() => serde_json::to_string_pretty(list).unwrap_or_default(),
        _ => String::new(),
    };
    // The rules a grant button applies: the host lists them (an older one sends the one rule's text).
    let grant_rules: Vec<String> = match p["grants"]["rules"].as_array() {
        Some(list) => list.iter().filter_map(|r| r.as_str().map(str::to_owned)).collect(),
        None => p["grants"]["session"].as_str().or(p["grants"]["always"].as_str()).map(|r| r.lines().map(str::to_owned).collect()).unwrap_or_default(),
    };
    let input = &p["input"];
    // What the card tells of the request comes from the request itself: a shell command, or the file a tool names.
    let command = input["command"].as_str().unwrap_or_default().to_owned();
    let file = ["file_path", "notebook_path", "path"].iter().find_map(|k| input[*k].as_str()).unwrap_or_default().to_owned();
    let writes = ["Edit", "Write", "MultiEdit", "NotebookEdit"].contains(&tool);
    PermView {
        visible: true,
        request_id: p["request_id"].as_str().unwrap_or_default().into(),
        title: see(title),
        more: if count > 1 { format!("+{} {}", count - 1, tr(lang, "perm_more")).into() } else { SharedString::new() },
        description: if escape {
            // The program's own reason is what follows the session's first line (an English warning the window replaces with its own).
            let reason = p["description"].as_str().unwrap_or_default().split_once('\n').map(|(_, why)| why).unwrap_or_default();
            see(format!("⚠ {}\n{}", tr(lang, "apr_warning"), reason).trim())
        } else {
            // Why Claude Code asks, when a hook (the guard) or a rule is the reason, goes under what the tool says it is for.
            let purpose = p["description"].as_str().unwrap_or_default();
            match p["decision_reason"].as_str().filter(|r| !r.is_empty()) {
                Some(why) if purpose.is_empty() => see(why),
                Some(why) => see(&format!("{purpose}\n{why}")),
                None => see(purpose),
            }
        },
        input: see(&serde_json::to_string_pretty(input).unwrap_or_default()),
        blocked: see(p["blocked_path"].as_str().unwrap_or_default()),
        suggestions: see(&suggestions),
        // Offered for this app's own read-only search and dependency tools only; Claude Code keeps the rule for this chat's process.
        can_remember: tool == "mcp__tenrec__search_history" || tool == tenrec::mcp::full_name(tenrec::mcp::DEPENDENCY_GRAPH),
        // The buttons say how many rules they apply; the rules themselves are listed in the window before anything is pressed.
        grant_session: if p["grants"]["session"].is_string() { format!("{} · {}", tr(lang, "perm_allow_session"), fill(&tr(lang, "perm_rule_count"), &[("n", grant_rules.len().to_string())])).into() } else { SharedString::new() },
        grant_always: if p["grants"]["always"].is_string() { format!("{} · {}", tr(lang, "perm_allow_always"), fill(&tr(lang, "perm_rule_count"), &[("n", grant_rules.len().to_string())])).into() } else { SharedString::new() },
        grant_rules: see(&grant_rules.join("\n")),
        grant_note: {
            let g = &p["grants"];
            let mut note = Vec::new();
            if g["session"].is_string() {
                note.push(tr(lang, "perm_grant_session_note"));
            }
            if g["always"].is_string() {
                note.push(tr(lang, "perm_grant_always_note"));
            }
            if g["session"].is_string() || g["always"].is_string() {
                note.push(tr(lang, if g["exact"] == true { "perm_grant_exact" } else { "perm_grant_wild" }));
            }
            if g["left_out"].as_u64().unwrap_or(0) > 0 && (g["session"].is_string() || g["always"].is_string()) {
                note.push(tr(lang, "perm_grant_left_out"));
            }
            note.join(" ").into()
        },
        tool: see(title),
        // A Codex question names the folder the program would run in; any other request is about the chat's own folder.
        cwd: if escape { see(input["cwd"].as_str().filter(|c| !c.is_empty()).unwrap_or(cwd)) } else { see(cwd) },
        warn: !command.is_empty() || writes || escape,
        escape,
        command: see(&command),
        file: see(&file),
        file_state: if writes { "modified" } else { "read" }.into(),
        sid: sid.chars().take(8).collect::<String>().into(),
    }
}

/// Escaped markdown back to its text, for a paragraph Slint's parser refuses.
fn unescape(md: &str) -> String {
    let mut out = String::with_capacity(md.len());
    let mut chars = md.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\' {
            if let Some(&next) = chars.peek() {
                if next.is_ascii_punctuation() {
                    out.push(next);
                    chars.next();
                    continue;
                }
            }
        }
        out.push(c);
    }
    out
}

/// The text of escaped inline markdown without its marks, as it reads on screen (for measuring its height).
fn plain_of(md: &str) -> String {
    let mut out = String::with_capacity(md.len());
    let mut chars = md.chars().peekable();
    let mut skip_url = false;
    while let Some(c) = chars.next() {
        if skip_url {
            if c == ')' {
                skip_url = false;
            }
            continue;
        }
        match c {
            '\\' => {
                if let Some(next) = chars.next() {
                    out.push(next);
                }
            }
            '*' | '~' | '`' | '[' => {}
            ']' if chars.peek() == Some(&'(') => {
                chars.next();
                skip_url = true;
            }
            _ => out.push(c),
        }
    }
    out
}

/// How the width of a table is shared by its columns: the widest cell of each (a wide character counts two), kept between 6 and 48 so
/// that a short column is not squeezed to nothing and a long one does not take everything. The same for every row of the table.
fn column_weights(grid: &[Vec<String>]) -> Vec<f32> {
    let columns = grid.iter().map(Vec::len).max().unwrap_or(0);
    (0..columns).map(|c| grid.iter().filter_map(|r| r.get(c)).map(|cell| cell.chars().map(tenrec::view::highlight::char_cols).sum::<usize>()).max().unwrap_or(1).clamp(6, 48) as f32).collect()
}

fn to_slint(row: &Row) -> ChatRow {
    // A row with fewer cells than the widest is given empty ones, so every row has a cell for each column.
    let columns = row.grid.iter().map(Vec::len).max().unwrap_or(0);
    let rich = if row.md.is_empty() { StyledText::default() } else { StyledText::from_markdown(&row.md).unwrap_or_else(|_| StyledText::from_plain_text(&unescape(&row.md))) };
    let (img_id, imgs) = shots::tiles(row);
    ChatRow {
        kind: row.kind.into(),
        depth: row.depth,
        key: row.key.clone().into(),
        text: row.text.clone().into(),
        rich,
        plain: plain_of(&row.md).into(),
        label: row.label.clone().into(),
        extra: row.extra.clone().into(),
        status: row.status.clone().into(),
        state: row.state.into(),
        detail: row.detail.clone().into(),
        open: row.open,
        badge: row.badge.clone().into(),
        add: row.add,
        del: row.del,
        indent: row.indent,
        img_id,
        imgs,
        diff: ModelRc::from(Rc::new(VecModel::from(row.diff.iter().map(dline).collect::<Vec<_>>()))),
        // What the copy button of an opened diff copies: the lines as a diff (a space, `+` or `-` before each), whole, so what the
        // card cuts at its edge, and the removed lines, can be read.
        copy_text: row.diff.iter().filter(|l| matches!(l.kind, ' ' | '+' | '-')).map(|l| format!("{} {}", l.kind, l.text)).collect::<Vec<_>>().join("\n").into(),
        preview: row.preview.as_str().into(),
        col_w: ModelRc::from(Rc::new(VecModel::from(column_weights(&row.grid)))),
        trows: ModelRc::from(Rc::new(VecModel::from(row.grid.iter().enumerate().map(|(i, cells)| TRow { cells: ModelRc::from(Rc::new(VecModel::from(cells.iter().map(|c| SharedString::from(c.as_str())).chain(std::iter::repeat_n(SharedString::new(), columns - cells.len())).collect::<Vec<_>>()))), head: i == 0 }).collect::<Vec<_>>()))),
    }
}

/// A line of a diff as the window draws it (a `\r` dropped, a tab four spaces): the tool cards and the changed-files panel both use it.
pub fn dline(l: &tenrec::view::transcript::DiffLine) -> DLine {
    DLine { kind: l.kind.to_string().into(), no: l.no as i32, text: l.text.replace('\r', "").replace('\t', "    ").into() }
}

/// Changes only the rows that differ from what is on screen (a stream changes the last few).
fn apply_rows(new: Vec<Row>, app: &Arc<App>) {
    ROWS.with(|r| {
        let rows = r.borrow();
        let Some(model) = rows.as_ref() else { return };
        SHOWN.with(|s| {
            let mut shown = s.borrow_mut();
            let same = shown.iter().zip(new.iter()).take_while(|(a, b)| a == b).count();
            let common = shown.len().min(new.len());
            // Only the rows that differ, by place: a run of steps that is open changes its first row at each event, and what follows it
            // (rows that did not change) is not drawn again.
            for (i, row) in new.iter().enumerate().take(common).skip(same) {
                if shown[i] != *row {
                    model.set_row_data(i, to_slint(row));
                }
            }
            if new.len() > shown.len() {
                for row in &new[shown.len()..] {
                    model.push(to_slint(row));
                }
            } else {
                for i in (new.len()..shown.len()).rev() {
                    model.remove(i);
                }
            }
            *shown = new;
        });
    });
    SHOWN.with(|s| shots::sync(&s.borrow(), app));
}

/// The thumbnails of a message were decoded: its rows are drawn again (the rows themselves did not change, so the diff would not).
fn refresh_rows_of(id: u32) {
    ROWS.with(|r| {
        let rows = r.borrow();
        let Some(model) = rows.as_ref() else { return };
        SHOWN.with(|s| {
            for (i, row) in s.borrow().iter().enumerate() {
                if row.images.as_ref().is_some_and(|x| x.id == id) {
                    model.set_row_data(i, to_slint(row));
                }
            }
        });
    });
}

/// The chat list, every 1.5 s and whenever the app says something changed.
async fn sessions_loop(app: Arc<App>) {
    let mut events = app.registry.events.subscribe();
    loop {
        refresh_sessions(&app).await;
        // The board is asked for only while its page is on screen.
        board::tick(&app);
        home::tick(&app);
        tokio::select! {
            _ = events.recv() => {}
            _ = tokio::time::sleep(Duration::from_millis(1500)) => {}
        }
    }
}

/// One chat of the list: the row, what the open chat's header shows (when it is the open one) and what the account badges need.
type Listed = (SessionItem, Option<(String, String, String, String)>, Mark);

thread_local! {
    /// The model menu the window shows now: it is rebuilt only when it changes, so an open menu is not redrawn under the pointer.
    static CHAT_MENU: std::cell::RefCell<Option<tenrec::claude::models::Menu>> = const { std::cell::RefCell::new(None) };
}

fn show_model_menu(ui: &AppWindow, lang: Lang, menu: Option<&tenrec::claude::models::Menu>) {
    let Some(menu) = menu else { return };
    let name = |label: &str| if label.is_empty() { tr(lang, "model_default_opt") } else { label.to_owned() };
    let level = |word: &str| {
        let key = format!("effort_{word}");
        let text = tr(lang, &key);
        if text == key { word.to_owned() } else { text }
    };
    let rows = |older: bool| ModelRc::from(Rc::new(VecModel::from(menu.rows.iter().filter(|r| r.more == older).map(|r| {
        let label = if r.value == "default" && !r.label.is_empty() { format!("{} ({})", tr(lang, "model_default_opt"), r.label) } else { name(&r.label) };
        PickRow { id: r.value.as_str().into(), label: label.into(), checked: r.checked }
    }).collect::<Vec<_>>())));
    ui.set_model_label(name(&menu.label).into());
    ui.set_model_rows(rows(false));
    ui.set_model_older(rows(true));
    let chosen = menu.effort.clone().unwrap_or_default();
    let levels: Vec<PickRow> = if menu.efforts.is_empty() {
        Vec::new()
    } else {
        std::iter::once(String::new()).chain(menu.efforts.iter().cloned()).map(|w| PickRow { label: if w.is_empty() { tr(lang, "effort_default") } else { level(&w) }.into(), checked: w == chosen, id: w.into() }).collect()
    };
    ui.set_effort_rows(ModelRc::from(Rc::new(VecModel::from(levels))));
    let shown = if chosen.is_empty() { tr(lang, "effort_default") } else { level(&chosen) };
    ui.set_effort_head(format!("{}: {shown}", tr(lang, "effort_short")).into());
}

async fn refresh_sessions(app: &Arc<App>) {
    // Read before the host is asked: a pick of the permission mode that starts or ends meanwhile makes this round's mode stale.
    let perm_ticket = PERM_TICKET.load(std::sync::atomic::Ordering::SeqCst);
    let list = app.registry.list().await;
    let folders: Vec<PathBuf> = {
        let mut dirs: Vec<PathBuf> = list.iter().map(|i| i.meta.project_dir()).collect();
        dirs.sort();
        dirs.dedup();
        dirs
    };
    sync_projects(&app.registry, &folders);
    let current = app.current.lock().expect("current").sid.clone();
    let watched: Vec<tenrec::view::notify::Chat> = list
        .iter()
        .map(|i| tenrec::view::notify::Chat {
            sid: i.meta.sid.clone(),
            pending: i.pending as u32,
            phase: tenrec::view::notify::Phase::of(&i.state),
        })
        .collect();
    notify::check(&app.data, app.lang, &watched, current.as_deref());
    let budgets = app.registry.settings().get();
    notify::check_budget(&app.data, app.lang, &app.registry.costs().snapshot(), budgets.budget_daily_usd, budgets.budget_monthly_usd);
    let active = list.iter().find(|i| current.as_deref() == Some(i.meta.sid.as_str()));
    *app.cwd.lock().expect("cwd") = active.map(|i| i.meta.cwd.to_string_lossy().into_owned());
    // The changed-files panel makes its paths relative to this chat's folder, and only once it is known for the chat on screen.
    let cwd_now = app.cwd.lock().expect("cwd").clone();
    if changed::set_project(current.as_deref().filter(|_| active.is_some()), cwd_now.as_deref()) {
        let a = app.clone();
        let _ = app.weak.upgrade_in_event_loop(move |ui| changed::refresh(&ui, &a));
    }
    *app.project.lock().expect("project") = active.map(|i| i.meta.project_key());
    *app.slash_names.lock().expect("slash names") = active.map(|i| i.meta.slash_commands.clone()).unwrap_or_default();
    let chat_acct = active.and_then(|i| i.meta.account.as_ref().map(|a| a.id.clone()));
    // The gateway picker: whether this chat may switch (it belongs to an account, has no container, and its provider is none or one that uses
    // an account's login), and its current provider.
    let chat_gw: Option<(bool, Option<String>)> = active.map(|i| (!i.meta.container && !i.meta.engine.is_codex() && i.meta.provider.as_ref().is_none_or(|p| p.login) && !i.meta.worktree.as_ref().is_some_and(|w| w.removed), i.meta.provider.as_ref().map(|p| p.id.clone())));
    // The open chat's permission mode when it is not the default: shown in the header, so a chat that never asks is never a surprise.
    let chat_menu = active.map(|i| app.registry.claude_menu(&i.meta));
    let chat_perm = active.map(|i| i.meta.permission_mode).filter(|m| !m.is_default());
    // The picker in the header: the mode as an index into the switchable ones, and whether it may be changed now.
    let chat_mode = active.map(|i| i.meta.permission_mode);
    let perm_open = active.is_some_and(|i| i.pending == 0 && !i.meta.worktree.as_ref().is_some_and(|w| w.removed));
    let chat_archived = active.is_some_and(|i| i.meta.archived);
    // A chat that runs on Codex: the header's badge says so and with which sandbox.
    let chat_engine = active.and_then(|i| match &i.meta.engine {
        tenrec::codex::engine::Engine::Codex { sandbox, network, .. } => {
            let sandbox = tr(app.lang, if *sandbox == tenrec::codex::engine::Sandbox::ReadOnly { "sbx_s_read_only" } else { "sbx_s_workspace_write" });
            Some(if *network { format!("Codex · {sandbox} · {}", tr(app.lang, "net_s_on")) } else { format!("Codex · {sandbox}") })
        }
        tenrec::codex::engine::Engine::Claude => None,
    });
    // A Codex chat's model list for the header: the program's list for the chat's account as it was kept (nothing is started here), the chat's
    // own model in it (a model that is not listed is added, so the box shows the truth). Without a kept list one is asked for in the
    // background, and not again for a minute after a failure.
    let codex_models: (Vec<String>, Vec<String>, i32) = active
        .and_then(|i| match (&i.meta.engine, i.meta.account.as_ref()) {
            (tenrec::codex::engine::Engine::Codex { model, .. }, Some(account)) => Some((model.clone(), account.id.clone())),
            _ => None,
        })
        .map(|(model, account)| match app.registry.codex_models_cached(&account) {
            Some(list) if !list.is_empty() => {
                let mark = tr(app.lang, "nc_model_default_mark");
                let mut labels: Vec<String> = list.iter().map(|m| if m.default { format!("{} ({mark})", m.label) } else { m.label.clone() }).collect();
                let mut ids: Vec<String> = list.iter().map(|m| m.id.clone()).collect();
                let at = match &model {
                    None => list.iter().position(|m| m.default).unwrap_or(0),
                    Some(name) => ids.iter().position(|id| id == name).unwrap_or_else(|| {
                        labels.push(name.clone());
                        ids.push(name.clone());
                        ids.len() - 1
                    }),
                };
                (labels, ids, at as i32)
            }
            _ => {
                ask_codex_models(app, &account);
                (Vec::new(), Vec::new(), 0)
            }
        })
        .unwrap_or_default();
    // The same chat's reasoning efforts: the ones its model takes (the program's list), the chat's own selected, or the model's default.
    let codex_efforts: (Vec<String>, Vec<String>, i32) = active
        .and_then(|i| match (&i.meta.engine, i.meta.account.as_ref()) {
            (tenrec::codex::engine::Engine::Codex { model, effort, .. }, Some(account)) => Some((model.clone(), effort.clone(), account.id.clone())),
            _ => None,
        })
        .and_then(|(model, effort, account)| {
            let list = app.registry.codex_models_cached(&account)?;
            let entry = match &model {
                Some(name) => list.iter().find(|m| &m.id == name),
                None => list.iter().find(|m| m.default),
            }?;
            if entry.efforts.is_empty() {
                return None;
            }
            let mark = tr(app.lang, "nc_model_default_mark");
            let labels: Vec<String> = entry.efforts.iter().map(|e| if entry.default_effort.as_deref() == Some(e.as_str()) { format!("{e} ({mark})") } else { e.clone() }).collect();
            let at = effort.as_ref().or(entry.default_effort.as_ref()).and_then(|e| entry.efforts.iter().position(|x| x == e)).unwrap_or(0);
            Some((labels, entry.efforts.clone(), at as i32))
        })
        .unwrap_or_default();
    // The account's name for the header chip ("" for the default account: nothing to tell apart).
    let chat_acct_name = active
        .and_then(|i| i.meta.account.as_ref().map(|a| a.name.clone()))
        .map(|name| if name.chars().count() > 14 { format!("{}…", name.chars().take(13).collect::<String>()) } else { name })
        .unwrap_or_default();
    *app.chat_acct.lock().expect("chat account") = chat_acct.clone();
    let mut chats: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for info in &list {
        *chats.entry(info.meta.account.as_ref().map(|a| a.id.clone()).unwrap_or_default()).or_default() += 1;
    }
    let wt_info: wt::Info = active.and_then(|i| i.meta.worktree.as_ref().map(|w| (w.branch.clone(), w.base_branch.clone(), w.repo.display().to_string(), w.removed)));
    // The branch and the working folders come from small files in `.git`: read here, off the window's thread.
    let cwd_now = active.map(|i| i.meta.cwd.clone());
    let (branch, wt_rows) = match cwd_now {
        Some(cwd) => tokio::task::spawn_blocking(move || (tenrec::view::git::head_branch(&cwd).unwrap_or_default(), tenrec::view::git::list_worktrees(&cwd))).await.unwrap_or_default(),
        None => (String::new(), Vec::new()),
    };
    let followed = current.clone();
    let read_for = current.clone();
    let b = app.clone();
    let now = tenrec::now_ms();
    let lang = app.lang;
    let items: Vec<Listed> = list
        .into_iter()
        .map(|info| {
            let m = &info.meta;
            let state = serde_json::to_value(&info.state).ok().and_then(|v| v["state"].as_str().map(str::to_owned)).unwrap_or_else(|| "idle".into());
            // A chat in a worktree is listed under the project the worktree was made from.
            let home_dir = m.project_dir();
            let group = home_dir.display().to_string();
            let folder = home_dir.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_else(|| group.clone());
            let mut tags = Vec::new();
            if let Some(p) = &m.provider {
                tags.push(format!("→ {}", p.host));
            }
            if let Some(a) = &m.account {
                tags.push(a.name.clone());
            }
            if !m.permission_mode.is_default() {
                tags.push(format!("{}: {}", tr(lang, "perm_tag"), m.permission_mode.name()));
            }
            let active = current.as_deref() == Some(m.sid.as_str());
            let title = if m.title.is_empty() { tr(lang, "untitled") } else { m.title.clone() };
            let head = active.then(|| {
                let prov = match (&m.provider, &m.account) {
                    (Some(p), Some(a)) if p.login => format!("→ {} · {}", p.host, a.name),
                    (Some(p), _) => format!("→ {}", p.host),
                    (None, Some(a)) => a.name.clone(),
                    _ => tr(lang, "prov_anthropic"),
                };
                (title.clone(), m.cwd.display().to_string(), m.model.clone().unwrap_or_default(), prov)
            });
            let mark = Mark { account: m.account.as_ref().map(|a| a.id.clone()), running: state == "running", pending: info.pending, archived: m.archived, shared: m.engine.is_codex() };
            let item = SessionItem { sid: m.sid.clone().into(), folder: folder.into(), title: title.into(), when: ago(m.created, now, lang).into(), state: state.into(), active, tags: tags.join(" · ").into(), pending: info.pending as i32, head: false, group: group.into(), open: false, count: 0, wt: m.worktree.is_some(), sub: SharedString::new(), pinned: false };
            (item, head, mark)
        })
        .collect();
    let _ = app.weak.upgrade_in_event_loop(move |ui| {
        // Stored before anything follows the open chat's account: the list shown is filtered from this.
        let (items, marks): (Vec<_>, Vec<_>) = items.into_iter().map(|(item, head, mark)| ((item, head), mark)).unzip();
        ALL.with(|all| *all.borrow_mut() = items.iter().map(|(item, _)| item.clone()).zip(marks).collect());
        accounts::set_chats(&ui, &b, chats);
        wt::set_chat(&ui, &b, wt_info);
        // What was read belongs to the chat that was on screen then: another one since means the next round sets them.
        if b.current.lock().expect("current").sid == read_for {
            // The badge, the Bypass flag and the picker are one thing of one chat: a round read for another chat sets none of them (a stale
            // round must not clear the flag that keeps the picker off a chat made to skip every check).
            let perm_text = chat_perm.map(|m| format!("{}: {}", tr(lang, "perm_tag"), m.name())).unwrap_or_default();
            if ui.get_chat_perm() != perm_text.as_str() {
                ui.set_chat_perm(perm_text.into());
            }
            ui.set_chat_perm_danger(chat_perm == Some(tenrec::claude::perm::PermMode::Bypass));
            ui.set_perm_open(perm_open);
            ui.set_chat_codex(chat_engine.is_some());
            ui.set_chat_engine(chat_engine.clone().unwrap_or_default().into());
            ui.set_chat_codex_labels(ModelRc::from(Rc::new(VecModel::from(codex_models.0.iter().map(|l| SharedString::from(l.as_str())).collect::<Vec<_>>()))));
            ui.set_chat_codex_ids(ModelRc::from(Rc::new(VecModel::from(codex_models.1.iter().map(|l| SharedString::from(l.as_str())).collect::<Vec<_>>()))));
            ui.set_chat_codex_idx(codex_models.2);
            ui.set_chat_effort_labels(ModelRc::from(Rc::new(VecModel::from(codex_efforts.0.iter().map(|l| SharedString::from(l.as_str())).collect::<Vec<_>>()))));
            ui.set_chat_effort_ids(ModelRc::from(Rc::new(VecModel::from(codex_efforts.1.iter().map(|l| SharedString::from(l.as_str())).collect::<Vec<_>>()))));
            ui.set_chat_effort_idx(codex_efforts.2);
            // The pick the person is making is not undone by a round that began before it ended.
            if !ui.get_perm_busy() && PERM_TICKET.load(std::sync::atomic::Ordering::SeqCst) == perm_ticket {
                let index = chat_mode.and_then(|m| m.switch_index()).unwrap_or(0) as i32;
                if ui.get_perm_idx() != index {
                    ui.set_perm_idx(index);
                }
            }
            wt::set_list(&ui, &b, &wt_rows);
            if ui.get_crumb_branch() != branch.as_str() {
                ui.set_crumb_branch(branch.into());
            }
        }
        if CHAT_MENU.with(|m| *m.borrow() != chat_menu) {
            show_model_menu(&ui, lang, chat_menu.as_ref());
            CHAT_MENU.with(|m| *m.borrow_mut() = chat_menu);
        }
        // The gateway picker: none, then each provider that uses an account's login.
        let logins = prov::login_list();
        let (may, current_gw) = chat_gw.clone().unwrap_or((false, None));
        let names: Vec<String> = std::iter::once(tr(lang, "gw_none")).chain(logins.iter().map(|(_, name)| name.clone())).collect();
        let index = current_gw.as_ref().and_then(|id| logins.iter().position(|(one, _)| one == id)).map_or(0, |i| i + 1);
        ui.set_gw_shown(may && !logins.is_empty());
        // Team mode applies to a chat of an account (not one tied to a gateway or in a container): the header's team chip is for those.
        ui.global::<Team>().set_nt_applies(may);
        if GW_NAMES.with(|n| *n.borrow() != names) {
            ui.set_gw_names(ModelRc::from(Rc::new(VecModel::from(names.iter().map(|n| n.as_str().into()).collect::<Vec<SharedString>>()))));
            GW_NAMES.with(|n| *n.borrow_mut() = names);
        }
        if ui.get_gw_idx() != index as i32 {
            ui.set_gw_idx(index as i32);
        }
        if ui.get_chat_account() != chat_acct_name.as_str() {
            ui.set_chat_account(chat_acct_name.into());
        }
        ui.set_chat_archived(chat_archived);
        // The panels follow a newly opened chat's account, if that chat is still the one on screen.
        if let Some(sid) = followed.filter(|sid| b.current.lock().expect("current").sid.as_deref() == Some(sid.as_str())) {
            accounts::follow_chat(&ui, &b, &sid, chat_acct);
        }
        for (_, head) in items {
            if let Some((title, cwd, model, prov)) = head {
                ui.set_chat_title(title.into());
                ui.set_pwd_path(tail_path(&cwd, 40).into());
                ui.set_pwd_full(cwd.clone().into());
                // workspace / project: the folder's own name and the one above it.
                let trimmed = cwd.trim_end_matches(['/', '\\']);
                let mut parts = trimmed.rsplit(['/', '\\']).filter(|p| !p.is_empty());
                ui.set_crumb_proj(parts.next().unwrap_or_default().into());
                ui.set_crumb_ws(parts.next().unwrap_or_default().into());
                if !model.is_empty() && ui.get_model_name() == SharedString::from(tr(lang, "model_default")) {
                    ui.set_model_name(model_label(&model).into());
                }
                ui.set_foot_prov(prov.into());
            }
        }
        show_sessions(&ui, &b);
    });
}

/// What the projects file says of a project folder of the chat list (see `projects`): kept for the list to read on the window's thread.
#[derive(Clone)]
pub(crate) struct Snap {
    pub(crate) name: String,
    pub(crate) pinned: bool,
    collapsed: bool,
    pub(crate) archived: bool,
}

pub(crate) fn project_snap(key: &str) -> Option<Snap> {
    PROJ_SNAP.lock().unwrap_or_else(|p| p.into_inner()).get(key).cloned()
}

/// The chats of the project the list groups under `key`, under the account shown, newest first with the archived ones last.
pub(crate) fn project_chats(app: &App, key: &str) -> Vec<String> {
    let view = accounts::ctx(app);
    let known_accounts = accounts::known();
    let known = Known { accounts: known_accounts.as_deref() };
    let mut chats: Vec<(bool, String)> = ALL.with(|all| all.borrow().iter().filter(|(item, m)| item.group.as_str() == key && in_context(m, &view, known)).map(|(item, m)| (!listed(m, false, false), item.sid.to_string())).collect());
    chats.sort_by_key(|c| c.0);
    chats.into_iter().map(|c| c.1).collect()
}

/// The project of each folder of the chat list (the folder as the chats' `group`), and what the file says of it now. A folder without an
/// entry (the file cannot be written) is listed as before: the folder's name, and closed or not as this run remembers.
static PROJ_IDS: Mutex<std::collections::BTreeMap<String, tenrec::projects::ProjectId>> = Mutex::new(std::collections::BTreeMap::new());
static PROJ_SNAP: Mutex<std::collections::BTreeMap<String, Snap>> = Mutex::new(std::collections::BTreeMap::new());

/// Looks up the project of each folder not seen yet (making it when the file has none) and takes the current name, pin and fold of all.
fn sync_projects(registry: &Registry, folders: &[PathBuf]) {
    let store = registry.projects();
    let mut ids = PROJ_IDS.lock().unwrap_or_else(|p| p.into_inner());
    for dir in folders {
        let key = dir.display().to_string();
        if !ids.contains_key(&key) {
            if let Some(id) = store.ensure(dir) {
                ids.insert(key, id);
            }
        }
    }
    snap_projects(store, &ids);
}

fn snap_projects(store: &tenrec::projects::ProjectStore, ids: &std::collections::BTreeMap<String, tenrec::projects::ProjectId>) {
    let all = store.list();
    let snaps = ids.iter().filter_map(|(key, id)| all.iter().find(|p| &p.id == id).map(|p| (key.clone(), Snap { name: p.name.clone(), pinned: p.pinned, collapsed: p.collapsed, archived: p.archived }))).collect();
    *PROJ_SNAP.lock().unwrap_or_else(|p| p.into_inner()) = snaps;
}

/// Changes the project of `key` in the file and reads the lists again. None when it has no project in the file (the caller keeps its own way).
fn change_project(app: &App, key: &str, change: impl FnOnce(&tenrec::projects::ProjectStore, &tenrec::projects::ProjectId, &Snap) -> Result<bool, String>) -> Option<Result<bool, String>> {
    let ids = PROJ_IDS.lock().unwrap_or_else(|p| p.into_inner());
    let id = ids.get(key)?.clone();
    let snap = PROJ_SNAP.lock().unwrap_or_else(|p| p.into_inner()).get(key)?.clone();
    let done = change(app.registry.projects(), &id, &snap);
    snap_projects(app.registry.projects(), &ids);
    Some(done)
}

/// The chats as the list shows them: a row per project folder (in the order of its newest chat) with its chats under it unless it is closed.
fn grouped(chats: &[SessionItem]) -> Vec<SessionItem> {
    let mut order: Vec<String> = Vec::new();
    for c in chats {
        if !order.iter().any(|g| g.as_str() == c.group.as_str()) {
            order.push(c.group.to_string());
        }
    }
    // A pinned project goes first; the others keep the order of their newest chat.
    let snaps = PROJ_SNAP.lock().unwrap_or_else(|p| p.into_inner()).clone();
    order.sort_by_key(|k| !snaps.get(k).is_some_and(|s| s.pinned));
    let mut out = Vec::new();
    for key in order {
        let members: Vec<&SessionItem> = chats.iter().filter(|c| c.group.as_str() == key).collect();
        let snap = snaps.get(&key);
        // An archived project is out of the list, unless the archived chats are shown or one of its chats is open, works or waits.
        if snap.is_some_and(|s| s.archived) && !SHOW_ARCHIVED.with(std::cell::Cell::get) && !members.iter().any(|m| m.active || m.pending > 0 || m.state == "running") {
            continue;
        }
        let open = match snap {
            Some(s) => !s.collapsed,
            None => !COLLAPSED.with(|c| c.borrow().contains(&key)),
        };
        let parent = std::path::Path::new(&key).parent().map(|p| tail_path(&p.display().to_string(), 28)).unwrap_or_default();
        out.push(SessionItem {
            sid: SharedString::new(),
            folder: snap.map_or_else(|| members[0].folder.clone(), |s| s.name.clone().into()),
            title: SharedString::new(),
            when: SharedString::new(),
            state: SharedString::new(),
            active: false,
            tags: SharedString::new(),
            // What waits under a closed folder shows on its row.
            pending: if open { 0 } else { members.iter().map(|m| m.pending).sum() },
            head: true,
            group: key.clone().into(),
            open,
            count: members.len() as i32,
            wt: false,
            sub: parent.into(),
            pinned: snap.is_some_and(|s| s.pinned),
        });
        if open {
            out.extend(members.into_iter().cloned());
        }
    }
    out
}

/// The chat list on screen: the chats under the account shown (see `in_context`), from the last list the host sent. Called when that
/// list came and when the account shown changed, so a switch needs no round trip. It never switches the account itself.
pub(crate) fn show_sessions(ui: &AppWindow, app: &App) {
    let view = accounts::ctx(app);
    let known_accounts = accounts::known();
    let known = Known { accounts: known_accounts.as_deref() };
    let chats: Vec<SessionItem> = ALL.with(|all| all.borrow().iter().filter(|(item, m)| in_context(m, &view, known) && listed(m, SHOW_ARCHIVED.with(std::cell::Cell::get), item.active)).map(|(item, _)| item.clone()).collect());
    let list = grouped(&chats);
    ui.set_no_chats(chats.is_empty() && known_accounts.as_ref().is_some_and(|k| !k.is_empty()));
    if !ui.get_sessions().iter().eq(list.iter().cloned()) {
        ui.set_sessions(ModelRc::from(Rc::new(VecModel::from(list))));
    }
    accounts::set_labels(ui, app);
}

/// What waits or runs under the accounts that are not shown.
pub(crate) fn attention_now(view: &View, known: Known) -> std::collections::HashMap<View, (usize, usize)> {
    ALL.with(|all| {
        let marks: Vec<Mark> = all.borrow().iter().map(|(_, m)| m.clone()).collect();
        attention(&marks, view, known)
    })
}

#[allow(dead_code)]
fn words(lang: Lang, key: &str, n: usize) -> String {
    fill(&tr(lang, key), &[("n", n.to_string())])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chat(sid: &str, group: &str, wt: bool) -> SessionItem {
        SessionItem { sid: sid.into(), folder: "proj".into(), title: sid.into(), when: SharedString::new(), state: "idle".into(), active: false, tags: SharedString::new(), pending: 1, head: false, group: group.into(), open: false, count: 0, wt, sub: SharedString::new(), pinned: false }
    }

    #[test]
    fn the_permission_card_writes_invisible_characters_out_and_keeps_the_rest_as_it_is() {
        let request = serde_json::json!({
            "request_id": "r1", "tool_name": "Bash", "input": {"command": "cat notes\u{202E}txt.sh"}, "description": "reads\u{200B} it",
            "blocked_path": "/tmp/a\u{E0041}b",
        });
        let view = perm_view(Some((request, 1)), Lang::En, "/proj", "abcdef123456");
        assert_eq!(view.command.as_str(), "cat notes<U+202E>txt.sh");
        assert_eq!(view.description.as_str(), "reads<U+200B> it");
        assert_eq!(view.blocked.as_str(), "/tmp/a<U+E0041>b");
        assert!(view.input.as_str().contains("<U+202E>"), "the pretty input shows it too: {}", view.input);
        assert_eq!(view.title.as_str(), "Bash");
        assert_eq!(view.cwd.as_str(), "/proj");
    }

    #[test]
    fn a_tables_columns_are_weighted_by_their_widest_cell_wide_characters_count_two_and_a_ragged_table_is_covered() {
        let grid = vec![vec!["a".to_owned(), "한글한글한글".to_owned(), "x".repeat(100)], vec!["long cell in the first column".to_owned()]];
        let weights = column_weights(&grid);
        assert_eq!(weights, [29.0, 12.0, 48.0], "the widest cell of each column, a wide character twice, kept between 6 and 48");
        assert_eq!(column_weights(&[]), Vec::<f32>::new());
        assert_eq!(column_weights(&[vec!["".to_owned()]]), [6.0]);
    }

    #[test]
    fn a_project_in_the_file_gives_its_name_its_fold_and_a_pinned_one_goes_first() {
        let chats = vec![chat("a", "/w/newest", false), chat("b", "/w/pinned", false)];
        PROJ_SNAP.lock().unwrap().insert("/w/pinned".into(), Snap { name: "Shop".into(), pinned: true, collapsed: false, archived: false });
        PROJ_SNAP.lock().unwrap().insert("/w/newest".into(), Snap { name: "Blog".into(), pinned: false, collapsed: true, archived: false });
        let rows = grouped(&chats);
        let heads: Vec<(String, bool, bool)> = rows.iter().filter(|r| r.head).map(|r| (r.folder.to_string(), r.pinned, r.open)).collect();
        assert_eq!(heads, vec![("Shop".to_owned(), true, true), ("Blog".to_owned(), false, false)], "pinned first, the name from the file, the fold from the file");
        assert_eq!(rows.iter().filter(|r| !r.head).map(|r| r.sid.to_string()).collect::<Vec<_>>(), ["b"], "the closed project lists none");
        let mut snaps = PROJ_SNAP.lock().unwrap();
        snaps.remove("/w/pinned");
        snaps.remove("/w/newest");
    }

    #[test]
    fn an_archived_project_is_left_out_unless_its_chat_is_open() {
        let mut chats = vec![chat("a", "/w/put-away", false)];
        PROJ_SNAP.lock().unwrap().insert("/w/put-away".into(), Snap { name: "Old".into(), pinned: false, collapsed: false, archived: true });
        assert_eq!(grouped(&chats).len(), 2, "one that waits stays");
        chats[0].pending = 0;
        assert!(grouped(&chats).is_empty());
        chats[0].active = true;
        assert_eq!(grouped(&chats).len(), 2);
        PROJ_SNAP.lock().unwrap().remove("/w/put-away");
    }

    #[test]
    fn chats_of_one_folder_sit_under_one_row_that_can_be_closed() {
        let chats = vec![chat("a", "/w/proj", false), chat("b", "/w/other", false), chat("c", "/w/proj", true)];
        let rows = grouped(&chats);
        let kinds: Vec<(bool, String)> = rows.iter().map(|r| (r.head, r.sid.to_string())).collect();
        assert_eq!(kinds, vec![(true, String::new()), (false, "a".into()), (false, "c".into()), (true, String::new()), (false, "b".into())]);
        assert_eq!((rows[0].count, rows[0].open, rows[0].pending), (2, true, 0));
        assert!(rows[2].wt, "a worktree chat keeps its flag");
        COLLAPSED.with(|c| c.borrow_mut().insert("/w/proj".into()));
        let rows = grouped(&chats);
        assert_eq!(rows.len(), 3, "a closed folder lists no chats");
        assert!(!rows[0].open && rows[0].pending == 2, "what waits under it shows on its row");
        COLLAPSED.with(|c| c.borrow_mut().clear());
    }
}
