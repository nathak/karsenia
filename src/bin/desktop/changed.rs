//! The files Claude changed in the open chat, on the chat's right (the list is `view::changed`; this file shows it and reads the file
//! picked). A file is read only when a person clicks it, through the host's `fs_read` with the path made relative to the project: the host
//! judges the path, the size, the text and the guard marks as it does for the Files tab, and its refusals are shown as it words them. The
//! panel keeps its own request numbers, so it never takes an answer meant for the Files tab (and the Files tab never one meant for it).
//! A file's text goes to the screen only: not to a toast, a log or the debug view.
use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use serde_json::{json, Value};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};
use tenrec::view::changed::{outside_key, rel_in, tree, ChangeKind, ChangedFile, HunkSource, Leaf};
use tenrec::view::highlight::{char_cols, display_lines};
use tenrec::view::i18n::{fill, tr};

use crate::{App, AppWindow, Changed, ChgNode, DLine, HlLine, HlTok};

/// The most lines of a file without a viewer (or too long to colour) that are drawn.
const MAX_PLAIN_LINES: usize = 5000;

/// The list last shown: its number and the project folder its paths were made relative to. The window asks for the rows only when either
/// changed (u64::MAX: ask).
static LAST: Mutex<(u64, String)> = Mutex::new((u64::MAX, String::new()));

/// The chat the project folder below belongs to, and the folder. The folder is only used for that chat: while the window is between two
/// chats the paths are not made relative to a folder that is the other chat's.
static PROJECT: Mutex<(String, String)> = Mutex::new((String::new(), String::new()));

/// The project folder of the chat `sid` as the window last learned it, or "" when it has not learned it for that chat yet.
pub fn project_for(sid: &str) -> String {
    PROJECT.lock().map(|p| if !sid.is_empty() && p.0 == sid { p.1.clone() } else { String::new() }).unwrap_or_default()
}

/// The window learned the chat on screen and its project folder. True when that is new, so the list has to be made again.
pub fn set_project(sid: Option<&str>, cwd: Option<&str>) -> bool {
    let now = (sid.unwrap_or_default().to_owned(), cwd.unwrap_or_default().to_owned());
    let Ok(mut p) = PROJECT.lock() else { return false };
    let changed = *p != now;
    *p = now;
    changed
}

#[derive(Default)]
struct State {
    /// The changed files as the window makes them (two spellings of one file are one entry; the one changed last first).
    entries: Vec<Entry>,
    /// What a click on each row of the tree does.
    actions: Vec<Action>,
    /// The folders folded, by the key of their row (see `view::changed::Node::key`); kept until the chat changes.
    collapsed: HashSet<String>,
    /// The row picked (its key; "" for none), the file picked when it can be read (its path in the project, else ""), and the edits of its row
    /// when it was last shown.
    sel_key: String,
    sel: String,
    sel_edits: u32,
    /// The version of the text on screen, and the numbers of the read and of the disk check in flight (0: none).
    base: String,
    req: u64,
    check_req: u64,
    /// The read in flight is a re-read of the file already shown.
    refreshing: bool,
}

/// One changed file as the window shows it.
struct Entry {
    /// Its path in the project ("" when it cannot be opened) and why not.
    rel: String,
    why: String,
    shown: String,
    edits: u32,
    add: u32,
    del: u32,
    new: bool,
    /// The paths the tool wrote for this file (one, or more when two spellings were joined), each with whether it is the tool's exact path:
    /// what its changes are looked up by.
    spellings: Vec<(String, bool)>,
}

impl Entry {
    /// What the row of the tree is told apart by (see `view::changed::Node::key`).
    fn key(&self) -> String {
        if self.rel.is_empty() {
            outside_key(&self.shown, self.spellings.first().is_some_and(|(_, exact)| *exact))
        } else {
            self.rel.clone()
        }
    }
}

enum Action {
    /// Fold or unfold the folder with this key.
    Toggle(String),
    /// Pick the file (an index into `State::entries`).
    Pick(usize),
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

/// True when the window should ask the chat for its list of changed files now (the list, or the folder its paths are made relative to,
/// changed since it was last shown).
pub fn wants(gen: u64, project: &str) -> bool {
    LAST.lock().map(|l| l.0 != gen || l.1 != project).unwrap_or(true)
}

fn split(shown: &str) -> (String, String) {
    let norm = shown.replace('\\', "/");
    match norm.rsplit_once('/') {
        Some((dir, name)) => (name.to_owned(), dir.to_owned()),
        None => (norm, String::new()),
    }
}

/// The entries for the chat's list: paths made relative to the project, two spellings of one file joined (the one changed last first), and
/// the reason for each that cannot be opened.
fn build(project: &str, files: &[ChangedFile], lang: tenrec::view::i18n::Lang) -> Vec<Entry> {
    let mut entries: Vec<Entry> = Vec::new();
    for f in files {
        // A path the window changed to show it (control characters taken out, cut short) is not the path the tool wrote: it is not read.
        let resolved = if f.exact { rel_in(project, &f.shown) } else { Err("chg_bad_path") };
        if let Ok(rel) = &resolved {
            if let Some(entry) = entries.iter_mut().find(|e| e.rel == *rel) {
                entry.add += f.add;
                entry.del += f.del;
                entry.edits += f.edits;
                entry.new |= f.kind == ChangeKind::New;
                entry.spellings.push((f.shown.clone(), f.exact));
                continue;
            }
        }
        let (rel, why) = match resolved {
            Ok(rel) => (rel, String::new()),
            Err(key) => (String::new(), tr(lang, key)),
        };
        entries.push(Entry { rel, why, shown: f.shown.clone(), edits: f.edits, add: f.add, del: f.del, new: f.kind == ChangeKind::New, spellings: vec![(f.shown.clone(), f.exact)] });
    }
    entries
}

/// Makes the rows of the tree from the entries and the folded folders, and the table of what a click on each does.
fn render(ui: &AppWindow, lang: tenrec::view::i18n::Lang) {
    let c = ui.global::<Changed>();
    let (nodes, actions) = STATE.with(|s| {
        let s = s.borrow();
        let leaves: Vec<Leaf> = s.entries.iter().enumerate().map(|(i, e)| Leaf { rel: (!e.rel.is_empty()).then(|| e.rel.clone()), shown: e.shown.clone(), exact: e.spellings.first().is_some_and(|(_, exact)| *exact), add: e.add, del: e.del, latest: i == 0 }).collect();
        let mut nodes: Vec<ChgNode> = Vec::new();
        let mut actions: Vec<Action> = Vec::new();
        for n in tree(&leaves, &s.collapsed) {
            let (name, sub, kind, edits_label, secret, openable, latest) = match n.leaf.and_then(|i| s.entries.get(i)) {
                Some(e) => {
                    let (name, dir) = split(&e.shown);
                    let secret = tenrec::server::project_fs::is_secret_name(&name);
                    let edits_label = if e.edits > 1 { fill(&tr(lang, "chg_edits"), &[("n", e.edits.to_string())]) } else { String::new() };
                    (n.name.clone(), if e.rel.is_empty() { dir } else { String::new() }, if e.new { "new" } else { "edit" }, edits_label, secret, !e.rel.is_empty(), n.leaf == Some(0))
                }
                None => (if n.group { tr(lang, "chg_outside_group") } else { n.name.clone() }, String::new(), "", String::new(), false, false, false),
            };
            let files_label = if n.dir { fill(&tr(lang, "chg_files"), &[("n", n.files.to_string())]) } else { String::new() };
            nodes.push(ChgNode { depth: i32::from(n.depth), dir: n.dir, group: n.group, open: n.open, name: name.into(), sub: sub.into(), key: n.key.clone().into(), openable, kind: kind.into(), add: n.add as i32, del: n.del as i32, files_label: files_label.into(), edits_label: edits_label.into(), secret, latest });
            actions.push(if n.dir { Action::Toggle(n.key.clone()) } else { n.leaf.map_or(Action::Toggle(n.key.clone()), Action::Pick) });
        }
        (nodes, actions)
    });
    STATE.with(|s| s.borrow_mut().actions = actions);
    c.set_nodes(ModelRc::from(Rc::new(VecModel::from(nodes))));
}

/// The chat's list of changed files was made again (`gen` is the list's number): the window shows it, and the file picked is read again
/// when its row changed.
pub fn update(ui: &AppWindow, app: &Arc<App>, gen: u64, project: &str, files: &[ChangedFile], extra: u32) {
    // Another folder (the chat's was learned late, or changed): what is on screen was read from the old one.
    let moved = LAST.lock().map(|l| l.0 != u64::MAX && l.1 != project).unwrap_or(false);
    if let Ok(mut l) = LAST.lock() {
        *l = (gen, project.to_owned());
    }
    if moved {
        close_file(ui);
    }
    let lang = app.lang;
    let entries = build(project, files, lang);
    let c = ui.global::<Changed>();
    c.set_count(i32::try_from(entries.len()).unwrap_or(i32::MAX));
    c.set_toggle_label(fill(&tr(lang, "chg_toggle"), &[("n", entries.len().to_string())]).into());
    c.set_extra(i32::try_from(extra).unwrap_or(i32::MAX));
    c.set_extra_label(fill(&tr(lang, "chg_more"), &[("n", extra.to_string())]).into());
    // The row picked changed again (or went): its changes are made again and, when it can be read, the file is read again; or it is closed.
    let (sel_key, sel_edits, now) = STATE.with(|s| {
        let mut s = s.borrow_mut();
        let sel_key = s.sel_key.clone();
        let now = entries.iter().find(|e| !sel_key.is_empty() && e.key() == sel_key).map(|e| e.edits);
        s.entries = entries;
        (sel_key, s.sel_edits, now)
    });
    render(ui, lang);
    if !sel_key.is_empty() {
        match now {
            None => close_file(ui),
            Some(edits) if edits != sel_edits => {
                STATE.with(|s| s.borrow_mut().sel_edits = edits);
                load_diff(ui, app);
                if STATE.with(|s| !s.borrow().sel.is_empty()) {
                    read(ui, app, true);
                }
            }
            Some(_) => {}
        }
    }
}

/// The changes this chat made to the row picked, as the lines of a diff: a heading for each change, the lines removed and added (with line
/// numbers when the result had hunks). The chat's own record is read under its lock, which is let go before anything is drawn.
fn load_diff(ui: &AppWindow, app: &Arc<App>) {
    let lang = app.lang;
    let c = ui.global::<Changed>();
    let spellings = STATE.with(|s| {
        let s = s.borrow();
        s.entries.iter().find(|e| !s.sel_key.is_empty() && e.key() == s.sel_key).map(|e| e.spellings.clone())
    });
    let Some(spellings) = spellings else { return };
    let refs: Vec<(&str, bool)> = spellings.iter().map(|(p, x)| (p.as_str(), *x)).collect();
    let (hunks, dropped) = {
        let cur = app.current.lock().expect("current");
        cur.transcript.changes.hunks(&refs)
    };
    let mut lines: Vec<DLine> = Vec::new();
    if dropped > 0 {
        lines.push(DLine { kind: "#".into(), no: 0, text: fill(&tr(lang, "chg_dropped"), &[("n", dropped.to_string())]).into() });
    }
    for (n, h) in hunks.iter().enumerate() {
        let mut head = fill(&tr(lang, "chg_hunk_head"), &[("tool", h.tool.clone()), ("n", (n + 1 + dropped as usize).to_string())]);
        if h.source == HunkSource::Input {
            head.push_str(" · ");
            head.push_str(&tr(lang, if h.tool == "Write" { "chg_write_whole" } else { "chg_from_input" }));
        }
        lines.push(DLine { kind: "#".into(), no: 0, text: head.into() });
        lines.extend(h.lines.iter().map(|l| {
            let mut line = crate::dline(l);
            if l.kind == '…' {
                // A note that lines were cut: how many, in words (the number is not a line number here).
                line = DLine { kind: "…".into(), no: 0, text: fill(&tr(lang, "chg_cut_lines"), &[("n", l.no.to_string())]).into() };
            }
            line
        }));
    }
    c.set_diff_note(if lines.is_empty() { tr(lang, "chg_no_hunks").into() } else { SharedString::new() });
    c.set_diff(ModelRc::from(Rc::new(VecModel::from(lines))));
}

fn clear_view(c: &Changed) {
    c.set_kind(SharedString::new());
    c.set_hl(ModelRc::default());
    c.set_hl_cols(0);
    c.set_md(ModelRc::default());
}

fn close_file(ui: &AppWindow) {
    let c = ui.global::<Changed>();
    c.set_sel(SharedString::new());
    c.set_sel_key(SharedString::new());
    c.set_diff(ModelRc::default());
    c.set_diff_note(SharedString::new());
    c.set_sel_name(SharedString::new());
    c.set_note(SharedString::new());
    c.set_loading(false);
    clear_view(&c);
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.sel.clear();
        s.sel_key.clear();
        s.base.clear();
        s.req = 0;
        s.check_req = 0;
        s.refreshing = false;
    });
}

/// The chat on screen changed (or was closed): nothing of the old one stays.
pub fn reset(ui: &AppWindow) {
    close_file(ui);
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.entries.clear();
        s.actions.clear();
        s.collapsed.clear();
    });
    if let Ok(mut l) = LAST.lock() {
        *l = (u64::MAX, String::new());
    }
    let c = ui.global::<Changed>();
    c.set_nodes(ModelRc::default());
    c.set_count(0);
    c.set_extra(0);
    c.set_full(false);
}

fn current_sid(app: &App) -> Option<String> {
    app.current.lock().expect("current").sid.clone()
}

/// Asks the host for the file picked (`refreshing`: it is on screen already, and stays while it is read again).
fn read(ui: &AppWindow, app: &Arc<App>, refreshing: bool) {
    let Some(sid) = current_sid(app) else { return };
    let sel = STATE.with(|s| s.borrow().sel.clone());
    if sel.is_empty() {
        return;
    }
    let c = ui.global::<Changed>();
    // A change of the row while the first read is still on its way is not a re-read of what is on screen (nothing is yet).
    let refreshing = refreshing && !c.get_loading();
    if !refreshing {
        c.set_loading(true);
        c.set_note(SharedString::new());
        clear_view(&c);
    }
    let req = app.bus.send(json!({"op": "fs_read", "sid": sid, "path": sel}));
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.req = req;
        s.refreshing = refreshing;
    });
}

fn pick(ui: &AppWindow, app: &Arc<App>, index: i32) {
    let action = usize::try_from(index).ok().and_then(|i| STATE.with(|s| match s.borrow().actions.get(i)? {
        Action::Toggle(key) => Some((Some(key.clone()), None)),
        Action::Pick(entry) => Some((None, Some(*entry))),
    }));
    let c = ui.global::<Changed>();
    let entry = match action {
        None => return,
        Some((Some(key), _)) => {
            // A folder: folded or unfolded; nothing is read.
            STATE.with(|s| {
                let mut s = s.borrow_mut();
                if !s.collapsed.remove(&key) {
                    s.collapsed.insert(key);
                }
            });
            render(ui, app.lang);
            return;
        }
        Some((None, entry)) => entry.and_then(|i| STATE.with(|s| s.borrow().entries.get(i).map(|e| (e.rel.clone(), e.why.clone(), e.shown.clone(), e.key(), e.edits)))),
    };
    let Some((rel, why, shown, key, edits)) = entry else { return };
    close_file(ui);
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.sel_key = key.clone();
        s.sel = rel.clone();
        s.sel_edits = edits;
    });
    c.set_sel_key(key.into());
    c.set_sel(rel.clone().into());
    c.set_sel_name(if rel.is_empty() { shown } else { rel.clone() }.into());
    load_diff(ui, app);
    if rel.is_empty() {
        // A file that cannot be opened here: nothing is asked of the host; its changes are shown, and the reason is told for its content.
        c.set_note(why.into());
        return;
    }
    read(ui, app, false);
}

/// A turn ended: the file picked may have been changed by something other than a tool call of this chat (a command it ran).
pub fn check_disk(_ui: &AppWindow, app: &Arc<App>) {
    let Some(sid) = current_sid(app) else { return };
    let go = STATE.with(|s| {
        let s = s.borrow();
        (!s.sel.is_empty() && s.req == 0 && s.check_req == 0 && !s.base.is_empty()).then(|| s.sel.clone())
    });
    let Some(path) = go else { return };
    let req = app.bus.send(json!({"op": "fs_check", "sid": sid, "path": path}));
    STATE.with(|s| s.borrow_mut().check_req = req);
}

fn plain_lines(text: &str) -> (Vec<HlLine>, i32, usize) {
    let lines = display_lines(text);
    let total = lines.len();
    let mut widest = 0;
    let out = lines
        .into_iter()
        .take(MAX_PLAIN_LINES)
        .enumerate()
        .map(|(i, line)| {
            widest = widest.max(line.chars().map(char_cols).sum::<usize>());
            let line = line.trim_end().to_owned();
            let toks: Vec<HlTok> = if line.is_empty() { Vec::new() } else { vec![HlTok { text: line.into(), kind: 0 }] };
            HlLine { n: i as i32 + 1, toks: ModelRc::from(Rc::new(VecModel::from(toks))) }
        })
        .collect();
    (out, widest as i32, total)
}

/// An answer of the host to a read or a disk check of this panel. True when it was one (the Files tab must not see it).
pub fn on_reply(ui: &AppWindow, app: &Arc<App>, kind: &str, data: &Value) -> bool {
    let Some(asked) = data["req"].as_u64() else { return false };
    let (read_req, check_req) = STATE.with(|s| (s.borrow().req, s.borrow().check_req));
    if asked == check_req && asked != 0 {
        on_check(ui, app, kind, data);
        return true;
    }
    if asked != read_req || asked == 0 {
        return false;
    }
    let lang = app.lang;
    let c = ui.global::<Changed>();
    let (sel, refreshing) = STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.req = 0;
        (s.sel.clone(), std::mem::take(&mut s.refreshing))
    });
    // The answer is for the file that is picked now.
    if sel.is_empty() || data["path"].as_str().is_some_and(|p| p != sel) && kind != "fs_error" {
        return true;
    }
    c.set_loading(false);
    match kind {
        "fs_text" => {
            let text = data["text"].as_str().unwrap_or_default();
            let path = data["path"].as_str().unwrap_or(&sel);
            STATE.with(|s| s.borrow_mut().base = data["version"].as_str().unwrap_or_default().to_owned());
            let drawn = crate::files::view_models(path, text, lang).filter(|v| v.drawn);
            match drawn {
                Some(v) => {
                    c.set_hl(ModelRc::from(Rc::new(VecModel::from(v.hl))));
                    c.set_hl_cols(v.cols);
                    c.set_md(ModelRc::from(Rc::new(VecModel::from(v.md))));
                    c.set_kind(v.kind.into());
                    c.set_note(SharedString::new());
                }
                None => {
                    let (lines, cols, total) = plain_lines(text);
                    c.set_hl(ModelRc::from(Rc::new(VecModel::from(lines))));
                    c.set_hl_cols(cols);
                    c.set_md(ModelRc::default());
                    c.set_kind("code".into());
                    c.set_note(if total > MAX_PLAIN_LINES { fill(&tr(lang, "chg_cut"), &[("n", MAX_PLAIN_LINES.to_string())]).into() } else { SharedString::new() });
                }
            }
            if refreshing {
                crate::toast(ui, tr(lang, "chg_reloaded"));
            }
        }
        "fs_error" => {
            clear_view(&c);
            // The sentence is the host's own (it holds no file text); a deleted, missing, binary or too large file all come this way.
            let message: String = data["message"].as_str().unwrap_or_default().chars().filter(|ch| !ch.is_control()).take(160).collect();
            c.set_note(message.into());
        }
        _ => {}
    }
    true
}

fn on_check(ui: &AppWindow, app: &Arc<App>, kind: &str, data: &Value) {
    let (sel, base) = STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.check_req = 0;
        (s.sel.clone(), s.base.clone())
    });
    if sel.is_empty() || data["path"].as_str() != Some(sel.as_str()) || kind == "fs_error" {
        return;
    }
    if data["version"].as_str().is_some_and(|v| v != base) {
        read(ui, app, true);
    }
}

/// The window learned the folder of the chat on screen after the chat itself was shown: the list is made again from what the chat holds
/// now (read here, on the window's own thread, so it cannot be overtaken by an older snapshot of a full `push`).
pub fn refresh(ui: &AppWindow, app: &Arc<App>) {
    let (sid, gen, files, extra) = {
        let cur = app.current.lock().expect("current");
        (cur.sid.clone().unwrap_or_default(), cur.transcript.changed_gen, cur.transcript.changes.rows(), cur.transcript.changes.extra)
    };
    let project = project_for(&sid);
    if wants(gen, &project) {
        update(ui, app, gen, &project, &files, extra);
    }
}

pub fn wire(ui: &AppWindow, app: &Arc<App>) {
    let c = ui.global::<Changed>();
    let (a, weak) = (app.clone(), ui.as_weak());
    c.on_pick(move |i| {
        if let Some(ui) = weak.upgrade() {
            pick(&ui, &a, i);
        }
    });
    let weak = ui.as_weak();
    c.on_close_file(move || {
        if let Some(ui) = weak.upgrade() {
            close_file(&ui);
        }
    });
    let (a, weak) = (app.clone(), ui.as_weak());
    c.on_reload(move || {
        if let Some(ui) = weak.upgrade() {
            read(&ui, &a, false);
        }
    });
    let a = app.clone();
    c.on_copy(move |text| crate::copy_text(&a, text.to_string()));
    let a = app.clone();
    c.on_link(move |url| crate::copy_text(&a, url.to_string()));
}
