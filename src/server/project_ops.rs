//! Projects for the web page: which project each listed chat is in, the project rows, and the three changes a page may ask for
//! (rename, pin, fold). Only `projects.json` is touched, and never deleted; a change is told to every page as a `projects` event.
use serde::Serialize;
use serde_json::{json, Value};
use tokio::sync::mpsc::UnboundedSender;

use super::{plain, AppState};
use crate::projects::{ProjectId, ProjectStore};
use crate::session::Info;

#[derive(Serialize)]
pub(crate) struct Row {
    id: String,
    name: String,
    root: String,
    pinned: bool,
    collapsed: bool,
}

/// The projects as a page needs them (not the archived ones), pinned first and then the most recently used.
pub(crate) fn rows(store: &ProjectStore) -> Vec<Row> {
    store.list().into_iter().filter(|p| !p.archived).map(|p| Row { id: p.id.0, name: p.name, root: p.root.display().to_string(), pinned: p.pinned, collapsed: p.collapsed }).collect()
}

/// Adds `"project": <id>` to every chat of the list (`sessions` is the JSON of `infos`, in the same order). A chat whose folder cannot be
/// made a project (the file cannot be written) gets no field, and the page groups it by its folder.
pub(crate) fn tag(store: &ProjectStore, sessions: &mut Value, infos: &[Info]) {
    let Some(list) = sessions.as_array_mut() else { return };
    let mut seen: std::collections::HashMap<std::path::PathBuf, Option<ProjectId>> = std::collections::HashMap::new();
    for (item, info) in list.iter_mut().zip(infos) {
        let dir = info.meta.project_dir();
        let id = seen.entry(dir.clone()).or_insert_with(|| store.ensure(&dir)).clone();
        let Some(map) = item.as_object_mut() else { continue };
        match id {
            Some(id) => map.insert("project".into(), json!(id.0)),
            None => map.remove("project"),
        };
    }
}

/// The list a page is given when it connects and when it asks: every chat with its project, and the project rows.
pub(crate) async fn hello(state: &AppState) -> String {
    let infos = state.registry.list().await;
    let mut sessions = serde_json::to_value(&infos).unwrap_or(Value::Null);
    tag(state.registry.projects(), &mut sessions, &infos);
    plain("hello", None, json!({"sessions": sessions, "terminal": state.terminal, "projects": rows(state.registry.projects())}))
}

fn told(state: &AppState) {
    let _ = state.registry.events.send(json!({"v": 1, "kind": "projects", "data": {"projects": rows(state.registry.projects())}}));
}

/// `project_rename` {project, name}, `project_pin` {project, pinned}, `project_collapse` {project, collapsed}. A refusal is an `error`.
pub(crate) fn handle(state: &AppState, name: &str, op: &Value, out: &UnboundedSender<String>) {
    let fail = |message: &str| {
        let _ = out.send(plain("error", None, json!({"message": message})));
    };
    let store = state.registry.projects();
    let id = match op["project"].as_str() {
        Some(id) if id.len() == 8 && id.bytes().all(|b| b.is_ascii_hexdigit()) => ProjectId(id.to_owned()),
        _ => return fail("no such project"),
    };
    let flag = |key: &str| op[key].as_bool().ok_or_else(|| format!("{key} must be true or false"));
    let change: Result<(), String> = match name {
        "project_rename" => match op["name"].as_str() {
            Some(new) if store.list().iter().any(|p| p.id == id) => store.rename(&id, new),
            Some(_) => Err("no such project".into()),
            None => Err("name must be text".into()),
        },
        "project_pin" | "project_collapse" => flag(if name == "project_pin" { "pinned" } else { "collapsed" }).and_then(|value| {
            if !store.list().iter().any(|p| p.id == id) {
                return Err("no such project".into());
            }
            let saved = if name == "project_pin" { store.set_pinned(&id, value) } else { store.set_collapsed(&id, value) };
            if saved { Ok(()) } else { Err("the projects file cannot be written".into()) }
        }),
        _ => Err("unknown project operation".into()),
    };
    match change {
        Ok(()) => told(state),
        Err(message) => fail(&message),
    }
}
