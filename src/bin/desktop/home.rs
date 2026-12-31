//! The project home page's glue: which project it shows, its chats (the board's rows, kept to the project; asked for only while the
//! page is on screen) and its settings. Memory and files are the window's own pages: they follow the open chat, so going there from
//! here opens the project's newest chat first when the open one belongs elsewhere.
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use slint::{ComponentHandle, ModelRc, SharedString, VecModel};
use tenrec::board::Row;
use tenrec::local_rules::{self, Kind, Listing};
use tenrec::claude::perm::PermMode;
use tenrec::project_defaults::Entry;
use tenrec::projects::ProjectId;
use tenrec::view::i18n::{fill, tr};
use tenrec::view::project_home::{cost_lines, folder_busy, lines, move_lines, rule_lines, sort_from_index, sort_names, worktree_folders, Filter};

use crate::{Acct, App, AppWindow, BoardLine, Home, RuleGroup, RuleRow, TrustRow};

static VISIBLE: AtomicBool = AtomicBool::new(false);
static BUSY: AtomicBool = AtomicBool::new(false);
static LAST: AtomicU64 = AtomicU64::new(0);
static ROWS: Mutex<Vec<Row>> = Mutex::new(Vec::new());
/// The move the card shows: the project and the folder chosen for it.
static MOVE: Mutex<Option<(ProjectId, String)>> = Mutex::new(None);
/// A move is being done (the button does nothing meanwhile).
static MOVING: AtomicBool = AtomicBool::new(false);
/// The rule lists the card shows, in its order: the folder, what was read there, and whether the app may remove from it.
static RULES: Mutex<Vec<(PathBuf, Listing, bool)>> = Mutex::new(Vec::new());
const EVERY_MS: u64 = 1000;

/// Marks the request as over, whatever ends it.
struct Ask;

impl Drop for Ask {
    fn drop(&mut self) {
        BUSY.store(false, Ordering::Release);
    }
}

fn names(list: Vec<String>) -> ModelRc<SharedString> {
    ModelRc::from(Rc::new(VecModel::from(list.into_iter().map(SharedString::from).collect::<Vec<_>>())))
}

pub fn wire(ui: &AppWindow, app: &Arc<App>) {
    let home = ui.global::<Home>();
    home.set_filters(names(Filter::names(app.lang)));
    home.set_sorts(names(sort_names(app.lang)));
    home.set_def_perms(names(PermMode::SWITCHABLE.iter().map(|m| tr(app.lang, &format!("perm_m_{}", m.name()))).collect()));
    let a = app.clone();
    home.on_visible(move |on| {
        VISIBLE.store(on, Ordering::Release);
        if on {
            LAST.store(0, Ordering::Relaxed);
            tick(&a);
        }
    });
    let (weak, a) = (ui.as_weak(), app.clone());
    ui.on_open_project(move |key| {
        if let Some(ui) = weak.upgrade() {
            open(&ui, &a, key.as_str());
        }
    });
    let (weak, a) = (ui.as_weak(), app.clone());
    home.on_view_changed(move || {
        if let Some(ui) = weak.upgrade() {
            render(&ui, &a);
        }
    });
    let weak = ui.as_weak();
    home.on_new_chat(move || {
        if let Some(ui) = weak.upgrade() {
            let key = ui.global::<Home>().get_key();
            ui.set_new_acct(ui.global::<Acct>().get_pre_acct());
            ui.set_new_prov(0);
            ui.global::<crate::Imp>().set_open(false);
            ui.set_new_cwd(key);
            ui.set_new_open(true);
        }
    });
    let (weak, a) = (ui.as_weak(), app.clone());
    home.on_go(move |side| {
        if let Some(ui) = weak.upgrade() {
            go(&ui, &a, side);
        }
    });
    let (weak, a) = (ui.as_weak(), app.clone());
    home.on_rename(move |name| {
        let Some(ui) = weak.upgrade() else { return };
        let key = ui.global::<Home>().get_key();
        if tenrec::projects::clean_name(name.as_str()).is_none() {
            crate::toast(&ui, fill(&tr(a.lang, "proj_name_bad"), &[("max", "60".to_owned())]));
        } else if !matches!(crate::change_project(&a, key.as_str(), |store, id, _| store.rename(id, name.as_str()).map(|()| true)), Some(Ok(true))) {
            crate::toast(&ui, tr(a.lang, "proj_not_saved"));
        }
        refresh(&ui, &a);
    });
    let (weak, a) = (ui.as_weak(), app.clone());
    home.on_toggle_pin(move || {
        let Some(ui) = weak.upgrade() else { return };
        let key = ui.global::<Home>().get_key();
        if !matches!(crate::change_project(&a, key.as_str(), |store, id, snap| Ok(store.set_pinned(id, !snap.pinned))), Some(Ok(true))) {
            crate::toast(&ui, tr(a.lang, "proj_not_saved"));
        }
        refresh(&ui, &a);
    });
    let (weak, a) = (ui.as_weak(), app.clone());
    home.on_toggle_archive(move || {
        let Some(ui) = weak.upgrade() else { return };
        let key = ui.global::<Home>().get_key();
        if !matches!(crate::change_project(&a, key.as_str(), |store, id, snap| Ok(store.set_archived(id, !snap.archived))), Some(Ok(true))) {
            crate::toast(&ui, tr(a.lang, "proj_not_saved"));
        }
        refresh(&ui, &a);
    });
    let (weak, a) = (ui.as_weak(), app.clone());
    home.on_save_defaults(move || {
        let Some(ui) = weak.upgrade() else { return };
        let home = ui.global::<Home>();
        let key = home.get_key();
        let model = home.get_def_model().trim().to_owned();
        let model = (!model.is_empty()).then_some(model);
        let bad = model.as_deref().is_some_and(|m| tenrec::registry::clean_model(m).is_none());
        let permission = usize::try_from(home.get_def_perm()).ok().and_then(|i| PermMode::SWITCHABLE.get(i)).map(|m| m.name().to_owned());
        let entry = Entry { model, account: None, permission, worktree: home.get_def_worktree(), used: 0 };
        let saved = !bad && a.registry.set_project_defaults(key.as_str(), entry);
        crate::toast(&ui, tr(a.lang, if saved { "home_saved" } else { "home_cannot_save" }));
    });
    let weak = ui.as_weak();
    let lang = app.lang;
    home.on_move_pick(move || {
        if let Some(ui) = weak.upgrade() {
            let start = ui.global::<Home>().get_key().to_string();
            crate::pick_folder(&ui, lang, start, |_, _| {}, move_picked);
        }
    });
    let weak = ui.as_weak();
    home.on_move_cancel(move || {
        if let Some(ui) = weak.upgrade() {
            forget_move(&ui);
        }
    });
    let (weak, a) = (ui.as_weak(), app.clone());
    home.on_move_chosen(move |path| {
        if let Some(ui) = weak.upgrade() {
            preview(&ui, &a, path.to_string());
        }
    });
    let (weak, a) = (ui.as_weak(), app.clone());
    home.on_move_apply(move || {
        if let Some(ui) = weak.upgrade() {
            apply(&ui, &a);
        }
    });
    let (weak, a) = (ui.as_weak(), app.clone());
    home.on_forget(move |account| {
        let Some(ui) = weak.upgrade() else { return };
        let key = ui.global::<Home>().get_key();
        let account = (!account.is_empty()).then(|| account.as_str());
        if !a.registry.forget_trust(key.as_str(), account) {
            crate::toast(&ui, tr(a.lang, "home_cannot_save"));
        }
        show_trust(&ui, &a);
    });
    let (weak, a) = (ui.as_weak(), app.clone());
    home.on_rules_refresh(move || {
        if let Some(ui) = weak.upgrade() {
            show_rules(&ui, &a);
        }
    });
    let a = app.clone();
    home.on_rule_remove(move |group, index| remove_rule(&a, group, index));
}

/// The project folder's two settings files, then the local one of each worktree chat of the project (Claude Code writes there for it).
fn show_rules(ui: &AppWindow, app: &Arc<App>) {
    let home = ui.global::<Home>();
    let key = home.get_key().to_string();
    let root = PathBuf::from(&key);
    let mut shown = vec![(tr(app.lang, "home_rules_local"), root.clone(), local_rules::read(&root, local_rules::LOCAL), true)];
    let shared = local_rules::read(&root, local_rules::SHARED);
    if !shared.rules.is_empty() || shared.problem.is_some() {
        shown.push((tr(app.lang, "home_rules_shared"), root.clone(), shared, false));
    }
    let chats = crate::project_chats(app, &key);
    let rows = ROWS.lock().unwrap_or_else(|p| p.into_inner()).clone();
    for (name, folder) in worktree_folders(&rows, |r| chats.iter().any(|c| c == &r.sid)) {
        let listing = local_rules::read(Path::new(folder), local_rules::LOCAL);
        if !listing.rules.is_empty() || listing.problem.is_some() {
            let title = fill(&tr(app.lang, "home_rules_wt"), &[("name", name.to_owned()), ("path", folder.to_owned())]);
            shown.push((title, PathBuf::from(folder), listing, true));
        }
    }
    let groups: Vec<RuleGroup> = shown
        .iter()
        .map(|(title, _, listing, own)| {
            let rows: Vec<RuleRow> = rule_lines(listing, *own, app.lang).into_iter().map(|l| RuleRow { text: l.text.into(), kind: l.kind.into(), mark: l.mark.into(), removable: l.removable, index: i32::try_from(l.index).unwrap_or(-1) }).collect();
            RuleGroup { title: title.as_str().into(), note: listing.problem.map_or_else(String::new, |p| tr(app.lang, p.key())).into(), rows: ModelRc::from(Rc::new(VecModel::from(rows))) }
        })
        .collect();
    *RULES.lock().unwrap_or_else(|p| p.into_inner()) = shown.into_iter().map(|(_, root, listing, own)| (root, listing, own)).collect();
    home.set_ask_group(-1);
    home.set_ask_index(-1);
    home.set_rules(ModelRc::from(Rc::new(VecModel::from(groups))));
}

fn remove_rule(app: &Arc<App>, group: i32, index: i32) {
    let picked = usize::try_from(group).ok().zip(usize::try_from(index).ok()).and_then(|(g, i)| {
        let rules = RULES.lock().unwrap_or_else(|p| p.into_inner());
        let (root, listing, own) = rules.get(g)?;
        let rule = listing.rules.iter().find(|r| r.kind == Kind::Allow && r.index == i).filter(|_| *own)?;
        Some((root.clone(), listing.seen.clone()?, i, rule.text.clone()?))
    });
    let Some((root, seen, index, rule)) = picked else { return };
    let a = app.clone();
    tokio::spawn(async move {
        // Claude Code writes this file while it works and shares no lock with us: the chats are looked at now, not a moment ago.
        let chats = a.registry.board(false).await;
        let said = if folder_busy(&chats, &root.to_string_lossy()) {
            tr(a.lang, "rules_err_busy")
        } else {
            match local_rules::remove_allow(&root, &seen, index, &rule) {
                Ok(done) if done.trust_may_change => format!("{} {}", tr(a.lang, "home_rule_removed"), tr(a.lang, "home_rule_removed_trust")),
                Ok(_) => tr(a.lang, "home_rule_removed"),
                Err(why) => tr(a.lang, why.key()),
            }
        };
        let b = a.clone();
        let _ = a.weak.upgrade_in_event_loop(move |ui| {
            crate::toast(&ui, said);
            show_rules(&ui, &b);
        });
    });
}

fn move_picked(ui: &AppWindow, path: String) {
    ui.global::<Home>().invoke_move_chosen(path.into());
}

fn forget_move(ui: &AppWindow) {
    *MOVE.lock().unwrap_or_else(|p| p.into_inner()) = None;
    ui.global::<Home>().set_move_lines(names(Vec::new()));
}

fn preview(ui: &AppWindow, app: &Arc<App>, to: String) {
    let key = ui.global::<Home>().get_key();
    forget_move(ui);
    let Some(id) = app.registry.projects().resolve(std::path::Path::new(key.as_str())) else {
        crate::toast(ui, tr(app.lang, "proj_not_saved"));
        return;
    };
    let a = app.clone();
    tokio::spawn(async move {
        let answer = a.registry.move_preview(&id, &to).await;
        let b = a.clone();
        let _ = a.weak.upgrade_in_event_loop(move |ui| {
            // Another project's page may be open by now.
            if ui.global::<Home>().get_key() != key {
                return;
            }
            match answer {
                Ok((plan, _)) => {
                    let home = ui.global::<Home>();
                    home.set_move_ready(plan.can_apply());
                    home.set_move_lines(names(move_lines(&plan, b.lang)));
                    *MOVE.lock().unwrap_or_else(|p| p.into_inner()) = Some((id, plan.to));
                }
                Err(why) => crate::toast(&ui, why),
            }
        });
    });
}

fn apply(ui: &AppWindow, app: &Arc<App>) {
    let Some((id, to)) = MOVE.lock().unwrap_or_else(|p| p.into_inner()).clone() else { return };
    if MOVING.swap(true, Ordering::AcqRel) {
        return;
    }
    ui.global::<Home>().set_move_ready(false);
    let key = ui.global::<Home>().get_key();
    let a = app.clone();
    tokio::spawn(async move {
        let answer = a.registry.move_root(&id, &to).await;
        MOVING.store(false, Ordering::Release);
        let b = a.clone();
        let _ = a.weak.upgrade_in_event_loop(move |ui| match answer {
            Ok(report) => {
                let said = match report.failed.first() {
                    Some((what, why)) => fill(&tr(b.lang, "move_failed"), &[("n", report.failed.len().to_string()), ("why", format!("{what}: {why}"))]),
                    None => fill(&tr(b.lang, "move_done"), &[("n", report.moved.to_string())]),
                };
                crate::toast(&ui, said);
                if ui.global::<Home>().get_key() == key {
                    open(&ui, &b, &to);
                    if let Some(project) = b.registry.projects().get(&id) {
                        let home = ui.global::<Home>();
                        home.set_name(project.name.as_str().into());
                        home.set_name_edit(project.name.into());
                    }
                }
            }
            Err(why) => crate::toast(&ui, why),
        });
    });
}

/// Shows the home of the project the chat list groups under `key`.
fn open(ui: &AppWindow, app: &Arc<App>, key: &str) {
    let home = ui.global::<Home>();
    home.set_key(key.into());
    home.set_path(key.into());
    forget_move(ui);
    home.set_tab(0);
    home.set_filter(0);
    let answer = app.registry.project_defaults(key, None);
    home.set_def_model(answer["model"].as_str().unwrap_or_default().into());
    let mode = answer["permission"].as_str().and_then(PermMode::parse).and_then(PermMode::switch_index).unwrap_or(0);
    home.set_def_perm(i32::try_from(mode).unwrap_or(0));
    home.set_def_worktree(answer["worktree"].as_bool() == Some(true));
    show_trust(ui, app);
    show_rules(ui, app);
    show_project(ui);
    home.set_name_edit(home.get_name());
    ui.set_new_open(false);
    ui.set_side(9);
    render(ui, app);
}

fn show_project(ui: &AppWindow) {
    let home = ui.global::<Home>();
    let key = home.get_key();
    let snap = crate::project_snap(key.as_str());
    let folder = std::path::Path::new(key.as_str()).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| key.to_string());
    home.set_name(snap.as_ref().map_or(folder, |s| s.name.clone()).into());
    home.set_pinned(snap.as_ref().is_some_and(|s| s.pinned));
    home.set_archived(snap.as_ref().is_some_and(|s| s.archived));
}

fn refresh(ui: &AppWindow, app: &Arc<App>) {
    show_project(ui);
    crate::show_sessions(ui, app);
}

fn show_trust(ui: &AppWindow, app: &App) {
    let key = ui.global::<Home>().get_key();
    let shown = ui.global::<Acct>().get_names();
    let rows: Vec<TrustRow> = crate::accounts::ids()
        .iter()
        .enumerate()
        .filter(|(_, id)| app.registry.trusted(key.as_str(), id.as_deref()))
        .map(|(i, id)| TrustRow { account: id.as_deref().unwrap_or_default().into(), name: slint::Model::row_data(&shown, i).unwrap_or_else(|| tr(app.lang, "acct_default").into()) })
        .collect();
    ui.global::<Home>().set_trust(ModelRc::from(Rc::new(VecModel::from(rows))));
}

fn go(ui: &AppWindow, app: &Arc<App>, side: i32) {
    let key = ui.global::<Home>().get_key();
    let chats = crate::project_chats(app, key.as_str());
    if side == 8 {
        crate::board::only(ui, app, Some((key.to_string(), ui.global::<Home>().get_name().to_string())));
    } else {
        let current = app.current.lock().expect("current").sid.clone();
        if !current.as_deref().is_some_and(|sid| chats.iter().any(|c| c == sid)) {
            let Some(newest) = chats.first().cloned() else {
                crate::toast(ui, tr(app.lang, "home_empty"));
                return;
            };
            crate::open_chat(app, newest);
        }
        // The memory page reads this before the chat list's next round would set it.
        *app.project.lock().expect("project") = Some(key.to_string());
    }
    ui.set_side(side);
}

/// Called by the chat list's loop on every round.
pub fn tick(app: &Arc<App>) {
    if !VISIBLE.load(Ordering::Acquire) {
        return;
    }
    let now = tenrec::now_ms();
    if now.saturating_sub(LAST.load(Ordering::Relaxed)) < EVERY_MS || BUSY.swap(true, Ordering::AcqRel) {
        return;
    }
    LAST.store(now, Ordering::Relaxed);
    let a = app.clone();
    tokio::spawn(async move {
        let _ask = Ask;
        let rows = a.registry.board(false).await;
        *ROWS.lock().unwrap_or_else(|p| p.into_inner()) = rows;
        let b = a.clone();
        let _ = a.weak.upgrade_in_event_loop(move |ui| render(&ui, &b));
    });
}

fn render(ui: &AppWindow, app: &Arc<App>) {
    // A new chat, the chat list or another window's change may have altered the project meanwhile.
    show_project(ui);
    let home = ui.global::<Home>();
    let (cost, since) = match app.registry.projects().resolve(std::path::Path::new(home.get_key().as_str())) {
        Some(id) => {
            let (since, days) = app.registry.project_costs().snapshot();
            cost_lines(&since, &days, &id, crate::accounts::ctx(app).as_deref(), &tenrec::costs::local_day(), app.lang)
        }
        None => Default::default(),
    };
    home.set_cost_line(cost.into());
    home.set_cost_since(since.into());
    let chats = crate::project_chats(app, home.get_key().as_str());
    let rows = ROWS.lock().unwrap_or_else(|p| p.into_inner()).clone();
    let shown: Vec<BoardLine> = lines(&rows, |r| chats.iter().any(|c| c == &r.sid), Filter::from_index(home.get_filter()), sort_from_index(home.get_sort()), tenrec::now_ms(), app.lang).into_iter().map(crate::board::to_slint).collect();
    home.set_lines(ModelRc::from(Rc::new(VecModel::from(shown))));
}
