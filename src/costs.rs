//! What the chats cost, by day and by account or provider: the sums the cost card and the budgets read. A cost is the program's own
//! estimate (`total_cost_usd`, from a price table it carries; for a subscription it is the price the same use would have at the API's,
//! not a bill), so every number here is called an estimate where it is shown.
//!
//! In a long-lived `claude` (our way of running it) the `total_cost_usd` of each result is the running total of the process so far, plus
//! what was restored when it resumed a session; a restart or a `/clear` begins again. So a turn's cost is the difference from the
//! result before (`turn_cost`), and what is kept is only these differences, as numbers: no text of a chat is stored.
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::sync::broadcast;

use crate::projects::{ProjectId, ProjectStore};

/// Days kept (the oldest go first), keys in a day, and the largest sum a key may hold in a day.
const MAX_DAYS: usize = 100;
const MAX_KEYS: usize = 96;
const MAX_VALUE: f64 = 1_000_000.0;

/// What one result of a chat says about the turn.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Step {
    /// Nothing to count, and the baseline stays (no number, an out-of-range one, or the zeroed result of a crash).
    Skip,
    /// The turn cost `delta`; the baseline is now `total`.
    Count { delta: f64, total: f64 },
}

fn sane(value: f64) -> bool {
    value.is_finite() && (0.0..=MAX_VALUE).contains(&value)
}

/// The cost of one turn from a result and the baseline (the running total of the result before; None for a chat that came from a
/// session whose earlier spend we never saw: its first result sets the baseline and counts nothing).
pub fn turn_cost(base: Option<f64>, raw: &Value) -> Step {
    let Some(total) = raw.get("total_cost_usd").and_then(Value::as_f64).filter(|t| sane(*t)) else { return Step::Skip };
    // A crash may end with every number zeroed: that is no turn, and it must not be taken as a restart.
    if raw.get("is_error").and_then(Value::as_bool) == Some(true) && total == 0.0 {
        return Step::Skip;
    }
    let delta = match base {
        None => 0.0,
        Some(b) if total >= b => total - b,
        // A restarted process (or a `/clear`) counts from its own beginning.
        Some(_) => total,
    };
    Step::Count { delta, total }
}

/// `YYYY-MM-DD`.
pub fn valid_day(day: &str) -> bool {
    let b = day.as_bytes();
    b.len() == 10 && b[4] == b'-' && b[7] == b'-' && b.iter().enumerate().all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit())
}

/// "": the default account; an account's id; `p:` and a provider's id.
pub fn valid_key(key: &str) -> bool {
    key.is_empty()
        || crate::accounts::valid_id(key)
        || key.strip_prefix("p:").is_some_and(|id| (1..=40).contains(&id.len()) && id.bytes().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_' || c == b'-'))
}

/// By day, then by key.
pub type Days = BTreeMap<String, BTreeMap<String, f64>>;

#[derive(Serialize, Deserialize, Default)]
struct File {
    v: u32,
    days: Days,
}

/// Drops what is not valid, and the days past the newest `MAX_DAYS`.
fn clean(days: Days) -> Days {
    clean_with(days, valid_key, MAX_KEYS)
}

fn clean_with(days: Days, valid: fn(&str) -> bool, max_keys: usize) -> Days {
    let mut days: Days = days
        .into_iter()
        .filter(|(day, _)| valid_day(day))
        .map(|(day, keys)| (day, keys.into_iter().filter(|(k, v)| valid(k) && sane(*v)).take(max_keys).collect::<BTreeMap<_, _>>()))
        .collect();
    while days.len() > MAX_DAYS {
        let oldest = days.keys().next().cloned().unwrap_or_default();
        days.remove(&oldest);
    }
    days
}

pub struct CostStore {
    path: PathBuf,
    days: Mutex<Days>,
    events: broadcast::Sender<Value>,
}

impl CostStore {
    /// Reads `path`; a file that is missing or not understood starts an empty store (its content is never logged).
    pub fn open(path: &Path, events: broadcast::Sender<Value>) -> Self {
        let days = match std::fs::read_to_string(path) {
            Ok(text) => match serde_json::from_str::<File>(&text) {
                Ok(file) => clean(file.days),
                Err(_) => {
                    tracing::warn!("costs.json is not understood and is started again");
                    Days::new()
                }
            },
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Days::new(),
            Err(error) => {
                tracing::warn!("costs.json could not be read: {}", error.kind());
                Days::new()
            }
        };
        Self { path: path.to_owned(), days: Mutex::new(days), events }
    }

    /// Adds `delta` to `key` on `day`. False (nothing changed) for a delta that is zero or not sane, a key or day that is not valid, a
    /// sum that would pass the limit, or a day that has no room for another key. Tells the pages when it changed something.
    pub fn add(&self, key: &str, day: &str, delta: f64) -> bool {
        if delta <= 0.0 || !sane(delta) || !valid_key(key) || !valid_day(day) {
            return false;
        }
        {
            // The file is written while the map is held, so two chats cannot save their snapshots in the wrong order.
            let mut days = self.days.lock().unwrap_or_else(|p| p.into_inner());
            let keys = days.entry(day.to_owned()).or_default();
            if !keys.contains_key(key) && keys.len() >= MAX_KEYS {
                return false;
            }
            let sum = keys.get(key).copied().unwrap_or(0.0) + delta;
            if !sane(sum) {
                return false;
            }
            keys.insert(key.to_owned(), sum);
            *days = clean(std::mem::take(&mut *days));
            // A clock far in the past puts the day beyond the newest `MAX_DAYS`: it is cut at once, and nothing was counted.
            if !days.get(day).is_some_and(|keys| keys.contains_key(key)) {
                return false;
            }
            self.save(&days);
        }
        let _ = self.events.send(json!({"v": 1, "kind": "cost_changed", "data": {}}));
        true
    }

    /// Replaces the file whole (written beside it, then renamed over it).
    fn save(&self, days: &Days) {
        let Ok(text) = serde_json::to_string(&File { v: 1, days: days.clone() }) else { return };
        let tmp = self.path.with_extension("json.tmp");
        let written = crate::private::write(&tmp, &text).and_then(|()| std::fs::rename(&tmp, &self.path));
        if let Err(error) = written {
            tracing::warn!("costs.json was not saved: {error}");
        }
    }

    pub fn snapshot(&self) -> Days {
        self.days.lock().unwrap_or_else(|p| p.into_inner()).clone()
    }

    /// An account that was removed: its sums go.
    pub fn forget(&self, key: &str) {
        let changed = {
            let mut days = self.days.lock().unwrap_or_else(|p| p.into_inner());
            let mut changed = false;
            for keys in days.values_mut() {
                changed |= keys.remove(key).is_some();
            }
            if changed {
                self.save(&days);
            }
            changed
        };
        if changed {
            let _ = self.events.send(json!({"v": 1, "kind": "cost_changed", "data": {}}));
        }
    }
}

/// Keys in a day of the per-project file.
const MAX_PROJECT_KEYS: usize = 256;

/// `<project id>/<account id, or nothing for the default account>`.
pub fn project_key(project: &ProjectId, account: Option<&str>) -> String {
    format!("{}/{}", project.0, account.unwrap_or_default())
}

fn valid_project_key(key: &str) -> bool {
    key.split_once('/').is_some_and(|(project, account)| (1..=32).contains(&project.len()) && project.bytes().all(|c| c.is_ascii_alphanumeric()) && (account.is_empty() || crate::accounts::valid_id(account)))
}

#[derive(Serialize, Deserialize)]
struct ProjectFile {
    v: u32,
    /// The day counting by project began: what was spent before is in no project.
    since: String,
    days: Days,
}

/// What the chats of each project cost, by day. A file of its own: older versions rewrite `costs.json` and would drop it, and it is
/// no part of the budgets.
pub struct ProjectCosts {
    path: PathBuf,
    projects: Arc<ProjectStore>,
    state: Mutex<(String, Days)>,
}

impl ProjectCosts {
    pub fn open(path: &Path, projects: Arc<ProjectStore>) -> Self {
        let read = std::fs::read_to_string(path);
        let file = read.as_ref().ok().and_then(|text| serde_json::from_str::<ProjectFile>(text).ok()).filter(|f| valid_day(&f.since));
        // A file that could not be read is left as it is; one that is missing or not understood is started now.
        let start = file.is_none() && read.map_or_else(|e| e.kind() == std::io::ErrorKind::NotFound, |_| true);
        let state = file.map_or_else(|| (local_day(), Days::new()), |f| (f.since, clean_with(f.days, valid_project_key, MAX_PROJECT_KEYS)));
        let costs = Self { path: path.to_owned(), projects, state: Mutex::new(state) };
        if start {
            costs.save(&costs.state.lock().unwrap_or_else(|p| p.into_inner()));
        }
        costs
    }

    /// Adds a turn's cost to the project of the chat's folder (else the one the chat was made in). False when nothing was counted.
    pub fn add(&self, dir: &Path, made_in: Option<&ProjectId>, account: Option<&str>, day: &str, delta: f64) -> bool {
        let Some(project) = self.projects.resolve(dir).or_else(|| made_in.cloned()) else { return false };
        let key = project_key(&project, account);
        if delta <= 0.0 || !sane(delta) || !valid_project_key(&key) || !valid_day(day) {
            return false;
        }
        let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        let keys = state.1.entry(day.to_owned()).or_default();
        let sum = keys.get(&key).copied().unwrap_or(0.0) + delta;
        if !sane(sum) || (!keys.contains_key(&key) && keys.len() >= MAX_PROJECT_KEYS) {
            return false;
        }
        keys.insert(key, sum);
        state.1 = clean_with(std::mem::take(&mut state.1), valid_project_key, MAX_PROJECT_KEYS);
        self.save(&state);
        true
    }

    /// The day counting began, and the sums.
    pub fn snapshot(&self) -> (String, Days) {
        self.state.lock().unwrap_or_else(|p| p.into_inner()).clone()
    }

    /// An account that was removed: its sums go.
    pub fn forget_account(&self, account: &str) {
        let end = format!("/{account}");
        let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        let mut changed = false;
        for keys in state.1.values_mut() {
            let before = keys.len();
            keys.retain(|key, _| !key.ends_with(&end));
            changed |= keys.len() != before;
        }
        if changed {
            self.save(&state);
        }
    }

    fn save(&self, state: &(String, Days)) {
        let Ok(text) = serde_json::to_string(&ProjectFile { v: 1, since: state.0.clone(), days: state.1.clone() }) else { return };
        let tmp = self.path.with_extension("json.tmp");
        let written = crate::private::write(&tmp, &text).and_then(|()| std::fs::rename(&tmp, &self.path));
        if let Err(error) = written {
            tracing::warn!("project_costs.json was not saved: {error}");
        }
    }
}

/// Today's date where the person is (the zone of this computer).
pub fn local_day() -> String {
    chrono::Local::now().format("%Y-%m-%d").to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn result(total: f64) -> Value {
        json!({"type": "result", "subtype": "success", "is_error": false, "total_cost_usd": total})
    }

    #[test]
    fn a_turn_costs_the_difference_from_the_result_before() {
        assert_eq!(turn_cost(Some(0.0), &result(0.1)), Step::Count { delta: 0.1, total: 0.1 });
        match turn_cost(Some(0.1), &result(0.3)) {
            Step::Count { delta, total } => assert!((delta - 0.2).abs() < 1e-9 && total == 0.3),
            other => panic!("{other:?}"),
        }
        // The same total again is a turn that cost nothing (and the baseline is the same).
        assert_eq!(turn_cost(Some(0.3), &result(0.3)), Step::Count { delta: 0.0, total: 0.3 });
        // A restarted process or a `/clear` begins again: the total is the turn.
        assert_eq!(turn_cost(Some(0.9), &result(0.2)), Step::Count { delta: 0.2, total: 0.2 });
        // A chat from a session we never saw: the first result sets the baseline and counts nothing.
        assert_eq!(turn_cost(None, &result(5.0)), Step::Count { delta: 0.0, total: 5.0 });
    }

    #[test]
    fn what_is_not_a_cost_or_is_a_crashs_zeroes_is_skipped() {
        for bad in [json!({"type": "result"}), json!({"total_cost_usd": "1"}), json!({"total_cost_usd": -1.0}), json!({"total_cost_usd": 1e9}), json!({"total_cost_usd": null})] {
            assert_eq!(turn_cost(Some(1.0), &bad), Step::Skip, "{bad}");
        }
        // The result of a crash with zeroed numbers is no restart: the baseline stays.
        assert_eq!(turn_cost(Some(1.0), &json!({"is_error": true, "total_cost_usd": 0.0})), Step::Skip);
        // An error result with a real cost counts like any other.
        assert!(matches!(turn_cost(Some(1.0), &json!({"is_error": true, "total_cost_usd": 1.5})), Step::Count { .. }));
    }

    fn store(dir: &Path) -> CostStore {
        let (tx, _rx) = broadcast::channel(8);
        CostStore::open(&dir.join("costs.json"), tx)
    }

    #[test]
    fn sums_are_kept_by_day_and_key_validated_and_survive_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let s = store(dir.path());
        assert!(s.add("", "2026-11-21", 0.25));
        assert!(s.add("", "2026-11-21", 0.25));
        assert!(s.add("p:air", "2026-11-21", 1.0));
        assert!(s.add("", "2026-11-22", 2.0));
        for (key, day, delta) in [("", "2026-11-21", 0.0), ("", "2026-11-21", -1.0), ("", "2026-11-21", f64::NAN), ("../x", "2026-11-21", 1.0), ("p:Bad Id", "2026-11-21", 1.0), ("", "21-11-2026", 1.0), ("", "2026-11-21", 2e6)] {
            assert!(!s.add(key, day, delta), "{key:?} {day:?} {delta}");
        }
        let snap = s.snapshot();
        assert_eq!(snap["2026-11-21"][""], 0.5);
        assert_eq!(snap["2026-11-21"]["p:air"], 1.0);
        assert_eq!(snap["2026-11-22"][""], 2.0);
        // Reopened: the same, and the file is private.
        let again = store(dir.path());
        assert_eq!(again.snapshot(), snap);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(dir.path().join("costs.json")).unwrap().permissions().mode() & 0o777, 0o600);
        }
    }

    #[test]
    fn only_the_newest_hundred_days_and_a_bounded_number_of_keys_are_kept() {
        let dir = tempfile::tempdir().unwrap();
        let s = store(dir.path());
        for i in 0..101u32 {
            assert!(s.add("", &format!("2026-{:02}-{:02}", i / 28 % 12 + 1, i % 28 + 1), 0.01));
        }
        let snap = s.snapshot();
        assert!(snap.len() <= MAX_DAYS, "{}", snap.len());
        for i in 0..MAX_KEYS {
            assert!(s.add(&format!("p:k{i}"), "2027-01-01", 0.01), "{i}");
        }
        assert!(!s.add("p:one-too-many", "2027-01-01", 0.01));
    }

    #[test]
    fn a_file_that_is_wrong_starts_empty_and_forged_entries_are_dropped_when_it_is_read() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("costs.json"), "not json").unwrap();
        assert!(store(dir.path()).snapshot().is_empty());
        std::fs::write(dir.path().join("costs.json"), r#"{"v":1,"days":{"2026-11-21":{"":1.5,"../x":3,"p:ok":-2,"p:fine":1e12},"yesterday":{"":9}}}"#).unwrap();
        let snap = store(dir.path()).snapshot();
        assert_eq!(snap.len(), 1);
        assert_eq!(snap["2026-11-21"].len(), 1);
        assert_eq!(snap["2026-11-21"][""], 1.5);
    }

    #[test]
    fn a_removed_account_loses_its_sums_and_many_threads_lose_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let s = std::sync::Arc::new(store(dir.path()));
        let handles: Vec<_> = (0..8)
            .map(|_| {
                let s = s.clone();
                std::thread::spawn(move || {
                    for _ in 0..25 {
                        assert!(s.add("", "2026-11-21", 0.5));
                    }
                })
            })
            .collect();
        for h in handles {
            h.join().unwrap();
        }
        assert_eq!(s.snapshot()["2026-11-21"][""], 100.0);
        assert_eq!(store(dir.path()).snapshot()["2026-11-21"][""], 100.0, "the file is whole");
        s.add("0123456789abcdef", "2026-11-21", 1.0);
        s.forget("0123456789abcdef");
        assert!(!s.snapshot()["2026-11-21"].contains_key("0123456789abcdef"));
    }

    #[test]
    fn a_projects_sums_are_kept_apart_follow_a_moved_folder_and_go_with_the_account() {
        let dir = tempfile::tempdir().unwrap();
        let base = crate::platform::canon(dir.path()).unwrap();
        let (old, new) = (base.join("old"), base.join("new"));
        std::fs::create_dir(&old).unwrap();
        let projects = Arc::new(ProjectStore::open(dir.path().join("projects.json")));
        let id = projects.ensure(&old).unwrap();
        let path = dir.path().join("project_costs.json");
        let costs = ProjectCosts::open(&path, projects.clone());
        let since = costs.snapshot().0;
        assert!(path.is_file() && valid_day(&since), "counting begins when the file is first made");
        let work = "0123456789abcdef";
        assert!(costs.add(&old, None, None, "2026-11-21", 1.0));
        assert!(costs.add(&old, None, Some(work), "2026-11-21", 2.0));
        assert!(!costs.add(&base.join("unknown"), None, None, "2026-11-21", 1.0), "a folder that is no project");
        for bad in [0.0, -1.0, f64::NAN] {
            assert!(!costs.add(&old, None, None, "2026-11-21", bad));
        }
        std::fs::rename(&old, &new).unwrap();
        projects.move_root(&id, &new).unwrap();
        assert!(costs.add(&new, None, None, "2026-11-21", 0.5));
        assert!(costs.add(&old, None, None, "2026-11-21", 0.25), "a chat still filed at the old path");
        // A folder the file does not know goes to the project the chat was made in.
        assert!(costs.add(&base.join("unknown"), Some(&id), None, "2026-11-21", 0.25));
        let again = ProjectCosts::open(&path, projects);
        let (kept_since, days) = again.snapshot();
        assert_eq!(kept_since, since);
        assert_eq!(days["2026-11-21"][&project_key(&id, None)], 2.0);
        assert_eq!(days["2026-11-21"][&project_key(&id, Some(work))], 2.0);
        again.forget_account(work);
        assert_eq!(again.snapshot().1["2026-11-21"].len(), 1);
    }

    #[test]
    fn a_wrong_project_file_is_started_again_and_forged_keys_are_dropped() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("project_costs.json");
        let projects = Arc::new(ProjectStore::open(dir.path().join("projects.json")));
        std::fs::write(&path, "not json").unwrap();
        assert!(ProjectCosts::open(&path, projects.clone()).snapshot().1.is_empty());
        std::fs::write(&path, r#"{"v":1,"since":"2026-11-01","days":{"2026-11-21":{"abcd0001/":1.5,"abcd0001":2,"../x/":3,"abcd0001/nope":4}}}"#).unwrap();
        let (since, days) = ProjectCosts::open(&path, projects).snapshot();
        assert_eq!((since.as_str(), days["2026-11-21"].len()), ("2026-11-01", 1));
    }

    #[test]
    fn the_local_day_is_a_valid_day() {
        assert!(valid_day(&local_day()));
    }
}
