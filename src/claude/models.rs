//! The models `claude` says it offers (its answer to the `initialize` control request), kept in memory and in the data folder,
//! and the model menu both windows draw from them. Nothing here is hardcoded per version: a newer CLI lists newer models.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CliModel {
    pub value: String,
    pub resolved: Option<String>,
    pub display: String,
    pub description: String,
    pub overflow: bool,
    pub efforts: Vec<String>,
}

/// What is offered when the program has not said (none was started yet, or it is too old to tell).
const ALIASES: [&str; 7] = ["default", "sonnet", "opus", "haiku", "fable", "sonnet[1m]", "opus[1m]"];

pub fn valid_effort(word: &str) -> bool {
    !word.is_empty() && word.len() <= 16 && word.bytes().all(|b| b.is_ascii_lowercase())
}

fn short(value: &Value, max: usize) -> String {
    value.as_str().unwrap_or_default().chars().filter(|c| !c.is_control()).take(max).collect()
}

/// The `models` of an `initialize` answer; None when there is none to use.
pub fn models_of(answer: &Value) -> Option<Vec<CliModel>> {
    let list: Vec<CliModel> = answer["models"]
        .as_array()?
        .iter()
        .take(64)
        .filter_map(|m| {
            let word = m["value"].as_str()?;
            let value = if word == "default" { word.to_owned() } else { crate::registry::clean_model(word)? };
            let display = Some(short(&m["displayName"], 60)).filter(|s| !s.is_empty()).unwrap_or_else(|| value.clone());
            let efforts = m["supportedEffortLevels"].as_array().map(|a| a.iter().filter_map(Value::as_str).filter(|w| valid_effort(w)).take(8).map(str::to_owned).collect()).unwrap_or_default();
            Some(CliModel { resolved: m["resolvedModel"].as_str().and_then(crate::registry::clean_model), display, description: short(&m["description"], 120), overflow: m["overflow"].as_bool().unwrap_or(false), efforts, value })
        })
        .collect();
    (!list.is_empty()).then_some(list)
}

/// An account chat's list is also the one shown to that account's chats whose program has not answered yet (accounts may be
/// offered different models). The key is the data folder and the account (None: the default one).
#[derive(Default)]
struct Cache {
    account: HashMap<(PathBuf, Option<String>), Vec<CliModel>>,
    chats: HashMap<(PathBuf, String), Vec<CliModel>>,
}

fn cache() -> &'static Mutex<Cache> {
    static CACHE: OnceLock<Mutex<Cache>> = OnceLock::new();
    CACHE.get_or_init(Default::default)
}

fn path(dir: &Path, account: Option<&str>) -> PathBuf {
    dir.join(account.map_or_else(|| "claude_models.json".to_owned(), |id| format!("claude_models-{id}.json")))
}

/// `shared`: the chat runs as an account (not against a provider's own models).
pub fn remember(dir: &Path, account: Option<&str>, sid: &str, shared: bool, list: Vec<CliModel>) {
    let mut cache = cache().lock().expect("models");
    cache.chats.insert((dir.to_owned(), sid.to_owned()), list.clone());
    let key = (dir.to_owned(), account.map(str::to_owned));
    if shared && cache.account.get(&key) != Some(&list) {
        if let Ok(text) = serde_json::to_string(&list) {
            let _ = crate::private::write(&path(dir, account), &text);
        }
        cache.account.insert(key, list);
    }
}

pub fn for_chat(dir: &Path, account: Option<&str>, sid: &str, shared: bool) -> Option<Vec<CliModel>> {
    let mut cache = cache().lock().expect("models");
    if let Some(list) = cache.chats.get(&(dir.to_owned(), sid.to_owned())) {
        return Some(list.clone());
    }
    if !shared {
        return None;
    }
    let key = (dir.to_owned(), account.map(str::to_owned));
    if !cache.account.contains_key(&key) {
        let list: Vec<CliModel> = serde_json::from_str(&std::fs::read_to_string(path(dir, account)).ok()?).ok()?;
        cache.account.insert(key.clone(), list);
    }
    cache.account.get(&key).cloned()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Row {
    pub value: String,
    /// Empty only for the default entry when its model's name is not known.
    pub label: String,
    pub desc: String,
    pub checked: bool,
    pub more: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Menu {
    /// The chosen model's name; empty when it is the default and that has no known name.
    pub label: String,
    pub rows: Vec<Row>,
    /// The effort levels of the chosen model (empty: it has none, or the program did not say).
    pub efforts: Vec<String>,
    pub effort: Option<String>,
}

/// `current` is the chat's model (None: the default), `effort` the chat's own effort (None: the program's).
pub fn menu(list: Option<&[CliModel]>, current: Option<&str>, effort: Option<&str>) -> Menu {
    let wanted = current.unwrap_or("default");
    let mut rows: Vec<Row> = match list {
        Some(list) => {
            let named = |resolved: Option<&str>| list.iter().find(|m| m.value != "default" && resolved.is_some() && m.resolved.as_deref() == resolved).map(|m| m.display.clone());
            let mut rows: Vec<Row> = list.iter().filter(|m| m.value != "default").map(|m| Row { value: m.value.clone(), label: m.display.clone(), desc: m.description.clone(), checked: false, more: m.overflow }).collect();
            let default = list.iter().find(|m| m.value == "default").and_then(|m| named(m.resolved.as_deref())).unwrap_or_default();
            rows.insert(0, Row { value: "default".into(), label: default, desc: String::new(), checked: false, more: false });
            rows
        }
        None => ALIASES.iter().map(|a| Row { value: (*a).into(), label: if *a == "default" { String::new() } else { (*a).into() }, desc: String::new(), checked: false, more: false }).collect(),
    };
    // The chat's model as an entry of the list, else as the full id one of the entries stands for.
    let at = rows.iter().position(|r| r.value == wanted).or_else(|| {
        let value = list?.iter().find(|m| m.value != "default" && m.resolved.as_deref() == Some(wanted))?.value.clone();
        rows.iter().position(|r| r.value == value)
    });
    let at = at.unwrap_or_else(|| {
        rows.push(Row { value: wanted.into(), label: wanted.into(), desc: String::new(), checked: false, more: false });
        rows.len() - 1
    });
    rows[at].checked = true;
    let label = rows[at].label.clone();
    let efforts = list.and_then(|list| list.iter().find(|m| m.value == rows[at].value)).map(|m| m.efforts.clone()).unwrap_or_default();
    Menu { label, rows, efforts, effort: effort.map(str::to_owned) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn list() -> Vec<CliModel> {
        models_of(&json!({"models": [
            {"value": "default", "resolvedModel": "claude-opus-5-6", "displayName": "Default (recommended)", "supportedEffortLevels": ["low", "high"]},
            {"value": "opus", "resolvedModel": "claude-opus-5-6", "displayName": "Opus 5.6", "supportedEffortLevels": ["low", "high"]},
            {"value": "sonnet", "resolvedModel": "claude-sonnet-5-6", "displayName": "Sonnet 5.6"},
            {"value": "claude-opus-5", "resolvedModel": "claude-opus-5", "displayName": "Opus 5", "overflow": true},
            {"value": "bad name;", "displayName": "x"},
            {"displayName": "no value"}
        ]}))
        .expect("models")
    }

    #[test]
    fn a_list_is_read_and_junk_is_left_out() {
        assert_eq!(list().iter().map(|m| m.value.as_str()).collect::<Vec<_>>(), ["default", "opus", "sonnet", "claude-opus-5"]);
        for none in [json!({}), json!({"models": []}), json!({"models": "no"})] {
            assert_eq!(models_of(&none), None);
        }
    }

    #[test]
    fn the_menu_names_the_default_and_checks_the_chats_model() {
        let list = list();
        let plain = menu(Some(&list), None, None);
        assert_eq!((plain.label.as_str(), plain.rows[0].checked, plain.efforts.len()), ("Opus 5.6", true, 2));
        assert_eq!(plain.rows.iter().filter(|r| r.more).count(), 1);
        for current in ["sonnet", "claude-sonnet-5-6"] {
            let menu = menu(Some(&list), Some(current), Some("low"));
            assert_eq!((menu.label.as_str(), menu.efforts.len()), ("Sonnet 5.6", 0), "{current}");
        }
        let unknown = menu(Some(&list), Some("mine"), None);
        assert_eq!((unknown.label.as_str(), unknown.rows.last().map(|r| r.checked)), ("mine", Some(true)));
    }

    #[test]
    fn each_account_has_its_own_list() {
        let dir = tempfile::tempdir().expect("dir");
        remember(dir.path(), Some("a1"), "s1", true, list());
        assert!(for_chat(dir.path(), Some("a1"), "s2", true).is_some());
        assert_eq!(for_chat(dir.path(), Some("b2"), "s3", true), None);
        assert_eq!(for_chat(dir.path(), None, "s4", true), None);
    }

    #[test]
    fn without_a_list_the_aliases_are_offered() {
        let menu = menu(None, Some("opus"), None);
        assert_eq!((menu.rows.len(), menu.label.as_str(), menu.efforts.len()), (ALIASES.len(), "opus", 0));
    }
}
