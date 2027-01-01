//! The projects the app knows: a name put on a folder, kept in `<data>/projects.json` (`0600`). Until now a project was only worked out from
//! a chat's folder (`Meta::project_dir`); this file gives it an id that stays when the folder is moved, a name, and room for what is
//! scattered over other files today.
//!
//! The file is made once, from what already exists; no other file is changed or removed by that (the chats' `*.meta.json`,
//! `project_defaults.json` and `project_trust.json` stay as they are). The sidebar takes names, pins and folds from it, and the new-chat
//! form's defaults are kept here as well as in their old file.
use crate::project_defaults::Entry;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// The newest layout this build writes. A file of a newer layout is read, never written: writing it back would drop what this build does
/// not know.
const VERSION: u32 = 1;
const NAME_MAX: usize = 60;

/// A short id (8 hex digits) that stays when the project's folder changes.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct ProjectId(pub String);

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Project {
    pub id: ProjectId,
    /// The name shown (1 to 60 characters); the folder's name until the person changes it.
    pub name: String,
    /// The folder, as `normalize_root` writes it.
    pub root: PathBuf,
    /// Folders this project had before it was moved: they only find what was filed under the old text.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub former_roots: Vec<PathBuf>,
    pub created: u64,
    pub last_used: u64,
    #[serde(default)]
    pub pinned: bool,
    #[serde(default)]
    pub archived: bool,
    #[serde(default)]
    pub collapsed: bool,
    /// What the new-chat form starts with here (also in `project_defaults.json`, see `project_defaults::newer`).
    #[serde(default, deserialize_with = "lenient", skip_serializing_if = "Option::is_none")]
    pub defaults: Option<Entry>,
}

/// A `defaults` that does not read is dropped alone: failing the whole file over it would set the names and pins aside.
fn lenient<'de, D: serde::Deserializer<'de>>(from: D) -> Result<Option<Entry>, D::Error> {
    Ok(serde_json::from_value(serde_json::Value::deserialize(from)?).ok())
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct File {
    #[serde(default)]
    v: u32,
    #[serde(default)]
    projects: Vec<Project>,
}

/// What a chat tells about its project when the file is made.
#[derive(Debug, Clone)]
pub struct Seen {
    pub dir: PathBuf,
    pub created: u64,
    pub last_used: u64,
}

/// How the file was found when the store was opened.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Opened {
    Missing,
    Loaded,
    /// It could not be read as this file and was moved to `projects.json.broken`.
    SetAside,
    /// It is there but cannot be read now (a permission or disk error): nothing is written over it.
    Unreadable,
}

struct State {
    projects: Vec<Project>,
    writable: bool,
    opened: Opened,
}

pub struct ProjectStore {
    path: PathBuf,
    state: Mutex<State>,
}

/// The text a project's folder is kept under: absolute, canonical when the folder is there (as `project_defaults::key_of` does), without
/// the `\\?\` Windows puts before a drive path, and without a closing separator. None for a path that is empty or not absolute.
pub fn normalize_root(path: &Path) -> Option<String> {
    if !path.is_absolute() {
        return None;
    }
    let text = crate::project_defaults::key_of(path).or_else(|| path.to_str().map(|s| crate::platform::strip_verbatim(s).to_owned()))?;
    Some(trim_separators(&text))
}

fn trim_separators(text: &str) -> String {
    let trimmed = text.trim_end_matches(['/', '\\']);
    // A folder that is only separators ("/") or a drive ("C:\") keeps its last one.
    if trimmed.is_empty() || trimmed.ends_with(':') {
        return text.to_owned();
    }
    trimmed.to_owned()
}

/// Two folders are one project when this is the same (Windows does not tell `C:\A` from `c:\a`).
pub(crate) fn same_key(text: &str) -> String {
    if cfg!(windows) {
        text.to_lowercase()
    } else {
        text.to_owned()
    }
}

/// A name a person may give: 1 to 60 characters once control characters and the space around are gone.
pub fn clean_name(raw: &str) -> Option<String> {
    let cleaned: String = raw.chars().filter(|c| !c.is_control()).collect();
    let trimmed = cleaned.trim();
    (!trimmed.is_empty() && trimmed.chars().count() <= NAME_MAX).then(|| trimmed.to_owned())
}

/// The name a new project gets: its folder's name, else the whole path (`/`, `C:\`), cut to the length a name may have.
fn default_name(root: &Path) -> String {
    let from = root.file_name().and_then(|n| n.to_str()).map(str::to_owned).unwrap_or_else(|| root.to_string_lossy().into_owned());
    let cleaned: String = from.chars().filter(|c| !c.is_control()).collect();
    let name: String = cleaned.trim().chars().take(NAME_MAX).collect();
    if name.is_empty() {
        "project".to_owned()
    } else {
        name
    }
}

fn fresh_id(taken: &[Project]) -> ProjectId {
    loop {
        let id = ProjectId(crate::random_hex(4));
        if !taken.iter().any(|p| p.id == id) {
            return id;
        }
    }
}

impl ProjectStore {
    pub fn open(path: PathBuf) -> Self {
        crate::private::remove_stale_tmp(&path, crate::private::STALE_TMP_AGE);
        let (projects, writable, opened) = match std::fs::read(&path) {
            Ok(bytes) => match serde_json::from_slice::<File>(&bytes) {
                Ok(file) => (file.projects, file.v <= VERSION, Opened::Loaded),
                Err(_) => {
                    let _ = std::fs::rename(&path, path.with_extension("json.broken"));
                    (Vec::new(), true, Opened::SetAside)
                }
            },
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => (Vec::new(), true, Opened::Missing),
            Err(_) => (Vec::new(), false, Opened::Unreadable),
        };
        Self { path, state: Mutex::new(State { projects, writable, opened }) }
    }

    pub fn opened(&self) -> Opened {
        self.lock().opened
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn save(&self, state: &State) -> bool {
        if !state.writable {
            return false;
        }
        let file = File { v: VERSION, projects: state.projects.clone() };
        serde_json::to_string_pretty(&file).ok().is_some_and(|text| crate::private::write_atomic(&self.path, &text).is_ok())
    }

    /// Makes the file from what exists, only when there was none (or one that was set aside): the folders of the chats and of the new-chat
    /// form's remembered projects, each once, in a fixed order. Returns whether it wrote. Safe to call on every start.
    pub fn seed_if_new(&self, chats: &[Seen], remembered: &[(String, u64)]) -> bool {
        let mut state = self.lock();
        if !matches!(state.opened, Opened::Missing | Opened::SetAside) || !state.projects.is_empty() || !state.writable {
            return false;
        }
        struct Agg {
            root: String,
            created: u64,
            last_used: u64,
        }
        let mut found: BTreeMap<String, Agg> = BTreeMap::new();
        let mut add = |dir: &Path, created: u64, last_used: u64| {
            let Some(root) = normalize_root(dir) else { return };
            let agg = found.entry(same_key(&root)).or_insert(Agg { root, created, last_used });
            agg.created = agg.created.min(created);
            agg.last_used = agg.last_used.max(last_used);
        };
        for chat in chats {
            add(&chat.dir, chat.created, chat.last_used.max(chat.created));
        }
        // A folder the form remembers but no chat has any more is a project only while the folder is there: a deleted one is not brought back.
        for (key, used) in remembered {
            let dir = Path::new(key);
            if dir.is_dir() {
                add(dir, *used, *used);
            }
        }
        let mut aggs: Vec<Agg> = found.into_values().collect();
        aggs.sort_by(|a, b| b.last_used.cmp(&a.last_used).then_with(|| a.root.cmp(&b.root)));
        let mut projects: Vec<Project> = Vec::with_capacity(aggs.len());
        for agg in aggs {
            let root = PathBuf::from(&agg.root);
            let id = fresh_id(&projects);
            projects.push(Project { id, name: default_name(&root), root, former_roots: Vec::new(), created: agg.created, last_used: agg.last_used, pinned: false, archived: false, collapsed: false, defaults: None });
        }
        state.projects = projects;
        self.save(&state)
    }

    /// The project whose folder is `dir` now, or was before and is gone (the same text, as `normalize_root` makes it). A folder made
    /// again where a moved project used to be is another project: it must not get that one's settings or notes.
    pub fn resolve(&self, dir: &Path) -> Option<ProjectId> {
        let key = same_key(&normalize_root(dir)?);
        let state = self.lock();
        let hit = |p: &PathBuf| p.to_str().is_some_and(|t| same_key(&trim_separators(t)) == key);
        let before = || state.projects.iter().find(|p| p.former_roots.iter().any(hit)).filter(|_| !dir.is_dir());
        state.projects.iter().find(|p| hit(&p.root)).or_else(before).map(|p| p.id.clone())
    }

    /// The project of `dir`, made when there is none. None for a folder that cannot be a project (not absolute) or when the file may not be
    /// written (the project is then not made: nothing half-done is kept in memory either).
    pub fn ensure(&self, dir: &Path) -> Option<ProjectId> {
        if let Some(id) = self.resolve(dir) {
            return Some(id);
        }
        let root = PathBuf::from(normalize_root(dir)?);
        let mut state = self.lock();
        // Checked again under the lock: another caller may have made it in between.
        let key = same_key(&root.to_string_lossy());
        if let Some(p) = state.projects.iter().find(|p| same_key(&p.root.to_string_lossy()) == key) {
            return Some(p.id.clone());
        }
        let now = crate::now_ms();
        let id = fresh_id(&state.projects);
        state.projects.push(Project { id: id.clone(), name: default_name(&root), root, former_roots: Vec::new(), created: now, last_used: now, pinned: false, archived: false, collapsed: false, defaults: None });
        if self.save(&state) {
            Some(id)
        } else {
            state.projects.pop();
            None
        }
    }

    /// The new-chat defaults of the project of `dir`, when it has one that holds them.
    pub fn defaults_of(&self, dir: &Path) -> Option<Entry> {
        let id = self.resolve(dir)?;
        self.lock().projects.iter().find(|p| p.id == id).and_then(|p| p.defaults.clone())
    }

    /// The person moved the project's folder to `to`: that is its folder now and the old one is remembered. Ok(false) when it already is.
    pub fn move_root(&self, id: &ProjectId, to: &Path) -> Result<bool, String> {
        let to = PathBuf::from(normalize_root(to).ok_or("not a folder path")?);
        let key = same_key(&to.to_string_lossy());
        let same = |p: &PathBuf| same_key(&trim_separators(&p.to_string_lossy())) == key;
        let current = self.get(id).ok_or("no such project")?;
        if self.lock().projects.iter().any(|p| &p.id != id && same(&p.root)) {
            return Err("another project is already in that folder".into());
        }
        if same(&current.root) {
            return Ok(false);
        }
        let saved = self.update(id, |p| {
            let old = std::mem::replace(&mut p.root, to.clone());
            p.former_roots.retain(|f| !same(f) && f != &old);
            p.former_roots.push(old);
        });
        if saved { Ok(true) } else { Err("the projects file could not be written".into()) }
    }

    pub fn set_defaults(&self, id: &ProjectId, entry: Entry) -> bool {
        self.update(id, |p| p.defaults = Some(entry))
    }

    /// Changes one project and writes the file; false (and nothing changed) when there is no such project or the file may not be written.
    fn update(&self, id: &ProjectId, change: impl FnOnce(&mut Project)) -> bool {
        let mut state = self.lock();
        let Some(index) = state.projects.iter().position(|p| &p.id == id) else { return false };
        let old = state.projects[index].clone();
        change(&mut state.projects[index]);
        if state.projects[index] == old {
            return true;
        }
        if self.save(&state) {
            true
        } else {
            state.projects[index] = old;
            false
        }
    }

    pub fn get(&self, id: &ProjectId) -> Option<Project> {
        self.lock().projects.iter().find(|p| &p.id == id).cloned()
    }

    /// An archived project is left out of the lists until a chat is made in it again.
    pub fn set_archived(&self, id: &ProjectId, archived: bool) -> bool {
        self.update(id, |p| p.archived = archived)
    }

    pub fn set_collapsed(&self, id: &ProjectId, collapsed: bool) -> bool {
        self.update(id, |p| p.collapsed = collapsed)
    }

    pub fn set_pinned(&self, id: &ProjectId, pinned: bool) -> bool {
        self.update(id, |p| p.pinned = pinned)
    }

    pub fn rename(&self, id: &ProjectId, name: &str) -> Result<(), String> {
        let name = clean_name(name).ok_or_else(|| format!("a project's name is 1 to {NAME_MAX} characters"))?;
        let mut state = self.lock();
        let Some(index) = state.projects.iter().position(|p| &p.id == id) else { return Err("no such project".into()) };
        let old = std::mem::replace(&mut state.projects[index].name, name);
        if self.save(&state) {
            Ok(())
        } else {
            state.projects[index].name = old;
            Err("the projects file cannot be written".into())
        }
    }

    /// Pinned ones first, then the most recently used.
    pub fn list(&self) -> Vec<Project> {
        let mut all = self.lock().projects.clone();
        all.sort_by(|a, b| b.pinned.cmp(&a.pinned).then(b.last_used.cmp(&a.last_used)).then_with(|| a.root.cmp(&b.root)));
        all
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seen(dir: &Path, created: u64, last_used: u64) -> Seen {
        Seen { dir: dir.to_path_buf(), created, last_used }
    }

    fn folders(base: &Path, names: &[&str]) -> Vec<PathBuf> {
        names
            .iter()
            .map(|n| {
                let p = base.join(n);
                std::fs::create_dir_all(&p).unwrap();
                crate::platform::canon(&p).unwrap()
            })
            .collect()
    }

    #[test]
    fn defaults_are_kept_with_the_project_and_an_old_or_newer_file_is_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        let f = folders(dir.path(), &["a", "old"]);
        let path = dir.path().join("projects.json");
        let store = ProjectStore::open(path.clone());
        let id = store.ensure(&f[0]).unwrap();
        assert_eq!(store.defaults_of(&f[0]), None);
        let entry = Entry { model: Some("haiku".into()), used: 5, ..Default::default() };
        assert!(store.set_defaults(&id, entry.clone()));
        assert_eq!(ProjectStore::open(path.clone()).defaults_of(&f[0]), Some(entry.clone()));

        let mut file: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        file["projects"][0]["former_roots"] = serde_json::json!([f[1]]);
        std::fs::write(&path, file.to_string()).unwrap();
        std::fs::remove_dir(&f[1]).unwrap();
        assert_eq!(ProjectStore::open(path.clone()).defaults_of(&f[1]), Some(entry), "found by the folder it had before");

        file["projects"][0]["defaults"] = serde_json::json!({"worktree": "yes"});
        std::fs::write(&path, file.to_string()).unwrap();
        let odd = ProjectStore::open(path.clone());
        assert_eq!((odd.opened(), odd.list().len(), odd.defaults_of(&f[0])), (Opened::Loaded, 1, None));

        file["v"] = serde_json::json!(99);
        std::fs::write(&path, file.to_string()).unwrap();
        let newer = ProjectStore::open(path.clone());
        assert!(!newer.set_defaults(&id, Entry::default()));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), file.to_string());
    }

    #[test]
    fn a_folder_is_one_project_however_it_is_written_and_a_chat_without_a_usable_folder_is_skipped() {
        let dir = tempfile::tempdir().unwrap();
        let f = folders(dir.path(), &["a", "b"]);
        let store = ProjectStore::open(dir.path().join("projects.json"));
        assert_eq!(store.opened(), Opened::Missing);
        let slash = PathBuf::from(format!("{}/", f[0].display()));
        let gone = dir.path().join("gone");
        let chats = [seen(&f[0], 10, 20), seen(&slash, 5, 15), seen(&f[1], 7, 7), seen(Path::new("relative/x"), 1, 1), seen(Path::new(""), 1, 1), seen(&gone, 3, 3)];
        assert!(store.seed_if_new(&chats, &[]));
        let list = store.list();
        assert_eq!(list.len(), 3, "a, b and the folder that is gone (kept as written): {list:?}");
        let a = list.iter().find(|p| p.root == f[0]).unwrap();
        assert_eq!((a.created, a.last_used, a.name.as_str()), (5, 20, "a"), "the oldest creation, the latest use, the folder's name");
        assert!(list.iter().any(|p| p.root == gone), "a chat's folder that is not there any more is still its project");
        assert_eq!(list[0].root, f[0], "most recently used first");
    }

    #[test]
    fn remembered_folders_join_only_while_they_exist_and_the_file_is_private() {
        let dir = tempfile::tempdir().unwrap();
        let f = folders(dir.path(), &["kept"]);
        let store = ProjectStore::open(dir.path().join("projects.json"));
        let gone = dir.path().join("deleted").display().to_string();
        assert!(store.seed_if_new(&[], &[(f[0].display().to_string(), 9), (gone, 99)]));
        let list = store.list();
        assert_eq!(list.len(), 1);
        assert_eq!((list[0].root.clone(), list[0].last_used), (f[0].clone(), 9));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(dir.path().join("projects.json")).unwrap().permissions().mode() & 0o777, 0o600);
        }
    }

    #[test]
    fn a_second_start_keeps_the_ids_and_does_not_take_in_what_came_after() {
        let dir = tempfile::tempdir().unwrap();
        let f = folders(dir.path(), &["a", "late"]);
        let path = dir.path().join("projects.json");
        let first = ProjectStore::open(path.clone());
        first.seed_if_new(&[seen(&f[0], 1, 2)], &[]);
        let before = first.list();
        let again = ProjectStore::open(path);
        assert_eq!(again.opened(), Opened::Loaded);
        assert!(!again.seed_if_new(&[seen(&f[1], 3, 4)], &[]), "a file that is there is not made again");
        assert_eq!(again.list(), before);
        assert!(again.resolve(&f[1]).is_none(), "a chat made after the file was made is linked by a later stage");
        let late = again.ensure(&f[1]).unwrap();
        assert_eq!(again.ensure(&f[1]), Some(late), "ensure is idempotent");
        assert_eq!(again.list().len(), 2);
    }

    #[test]
    fn a_file_that_is_not_this_file_is_set_aside_and_one_that_cannot_be_read_or_is_newer_is_never_written() {
        let dir = tempfile::tempdir().unwrap();
        let f = folders(dir.path(), &["a"]);
        let path = dir.path().join("projects.json");
        std::fs::write(&path, "not json").unwrap();
        let store = ProjectStore::open(path.clone());
        assert_eq!(store.opened(), Opened::SetAside);
        assert_eq!(std::fs::read(path.with_extension("json.broken")).unwrap(), b"not json");
        assert!(store.seed_if_new(&[seen(&f[0], 1, 1)], &[]));
        // A file of a newer layout is read, and never written back.
        let newer = r#"{"v":2,"projects":[{"id":"0000abcd","name":"N","root":"/n","created":1,"last_used":1,"future":true}]}"#;
        std::fs::write(&path, newer).unwrap();
        let store = ProjectStore::open(path.clone());
        assert_eq!(store.list().len(), 1);
        assert!(store.ensure(&f[0]).is_none(), "not written: the file is a newer build's");
        assert!(store.rename(&ProjectId("0000abcd".into()), "x").is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), newer);
        // A path that is a folder cannot be read as a file: nothing is written over it.
        let dir2 = tempfile::tempdir().unwrap();
        let odd = dir2.path().join("projects.json");
        std::fs::create_dir(&odd).unwrap();
        let store = ProjectStore::open(odd.clone());
        assert_eq!(store.opened(), Opened::Unreadable);
        assert!(!store.seed_if_new(&[seen(&f[0], 1, 1)], &[]));
        assert!(odd.is_dir());
    }

    #[test]
    fn a_moved_project_is_found_by_its_old_folder_and_names_are_checked() {
        let dir = tempfile::tempdir().unwrap();
        let f = folders(dir.path(), &["old", "new"]);
        let path = dir.path().join("projects.json");
        let json = serde_json::json!({"v": 1, "projects": [{"id": "aaaa0001", "name": "P", "root": f[1], "former_roots": [f[0]], "created": 1, "last_used": 2}]});
        std::fs::write(&path, json.to_string()).unwrap();
        let store = ProjectStore::open(path);
        let id = ProjectId("aaaa0001".into());
        assert_eq!(store.resolve(&f[0]), None, "a folder that is there again is not the one that moved");
        std::fs::remove_dir(&f[0]).unwrap();
        assert_eq!(store.resolve(&f[0]), Some(id.clone()));
        assert_eq!(store.resolve(&f[1]), Some(id.clone()));
        for bad in ["", "   ", "\n\t", &"x".repeat(61)] {
            assert!(store.rename(&id, bad).is_err(), "{bad:?}");
        }
        store.rename(&id, &"y".repeat(60)).unwrap();
        store.rename(&id, "  My shop \u{7} ").unwrap();
        assert_eq!(store.list()[0].name, "My shop");
        assert!(store.rename(&ProjectId("none".into()), "x").is_err());
    }

    #[test]
    fn collapsing_and_pinning_are_kept_in_the_file_and_a_refused_write_changes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let f = folders(dir.path(), &["a", "b"]);
        let path = dir.path().join("projects.json");
        let store = ProjectStore::open(path.clone());
        let (a, b) = (store.ensure(&f[0]).unwrap(), store.ensure(&f[1]).unwrap());
        assert!(store.set_collapsed(&a, true) && store.set_pinned(&b, true));
        let again = ProjectStore::open(path.clone());
        let list = again.list();
        assert_eq!(list[0].id, b, "the pinned one is first");
        assert!(list.iter().find(|p| p.id == a).unwrap().collapsed && !list.iter().find(|p| p.id == b).unwrap().collapsed);
        assert!(!again.set_pinned(&ProjectId("nope".into()), true));
        // A file of a newer layout is not written, so nothing is changed in memory either.
        std::fs::write(&path, r#"{"v":2,"projects":[{"id":"0000abcd","name":"N","root":"/n","created":1,"last_used":1}]}"#).unwrap();
        let newer = ProjectStore::open(path);
        assert!(!newer.set_pinned(&ProjectId("0000abcd".into()), true));
        assert!(!newer.list()[0].pinned);
    }

    #[test]
    fn the_list_has_pinned_first_and_a_folder_with_no_name_is_named_by_its_path() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("projects.json");
        let json = serde_json::json!({"v": 1, "projects": [
            {"id": "00000001", "name": "old", "root": "/a", "created": 1, "last_used": 1, "pinned": true},
            {"id": "00000002", "name": "new", "root": "/b", "created": 1, "last_used": 9}]});
        std::fs::write(&path, json.to_string()).unwrap();
        let names: Vec<String> = ProjectStore::open(path).list().into_iter().map(|p| p.name).collect();
        assert_eq!(names, ["old", "new"]);
        assert_eq!(default_name(Path::new("/")), "/");
        #[cfg(unix)]
        assert_eq!(normalize_root(Path::new("/")).as_deref(), Some("/"));
        assert_eq!(trim_separators("/a/b//"), "/a/b");
        assert_eq!(trim_separators(r"C:\"), r"C:\");
        assert!(normalize_root(Path::new("")).is_none());
    }
}
