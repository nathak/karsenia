//! What a person chose to trust in a project's own configuration (see `project_check`) for new chats of the same project, not only for the
//! chat the question was asked in. Only a decision made with "remember for this project" is recorded, only the hashes of the exact risky parts
//! that were shown, and a chat in the project never starts on a recorded one unless the files as they are now still give the same hashes (the
//! stored entry only lets the question be skipped; it is never read as what the files say). A declined question is never recorded.
//!
//! Filed per account (a configuration that sends the account's credentials somewhere is a risk to that account), in `<data>/project_trust.json`
//! (`0600`, no secrets: hashes and folder paths), at most 200 projects.
//!
//! Each trust is filed twice: under the folder (`projects`, what 0.1.9 to 0.1.11 read) and under the project id (`by_project`). Those
//! versions know nothing of `by_project` and drop it whenever they write the file, so a trust forgotten there stays forgotten here. Keep it
//! that way: what only a newer version knows of a trust goes in a field an older one drops.
use crate::project_check::Scan;
use crate::projects::ProjectId;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Mutex;

pub const MAX_PROJECTS: usize = 200;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    /// `Scan::hash` of what was trusted.
    #[serde(default)]
    pub hash: String,
    /// `Scan::strong` of the same; an entry without it never lets a question be skipped.
    #[serde(default)]
    pub strong: Option<String>,
    /// When it was last written (ms), to drop the project used longest ago.
    #[serde(default)]
    pub used: u64,
}

/// The same under a project id. The hashes cover the configuration files, not what they run from the folder, so it only counts there.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
struct Placed {
    #[serde(default)]
    hash: String,
    #[serde(default)]
    strong: Option<String>,
    #[serde(default)]
    used: u64,
    #[serde(default)]
    root: String,
}

/// Where a chat's trust is filed: its account (None: the default one), its project's id when it has one, and its project folder as
/// `project_defaults::key_of` writes it.
#[derive(Debug, Clone)]
pub struct Place {
    pub account: Option<String>,
    pub project: Option<ProjectId>,
    pub folder: String,
}

impl Place {
    fn id_key(&self) -> Option<String> {
        let id = &self.project.as_ref()?.0;
        (id.len() == 8 && id.bytes().all(|b| b.is_ascii_hexdigit())).then(|| key(self.account.as_deref(), id))
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct File {
    #[serde(default)]
    v: u32,
    #[serde(default)]
    projects: BTreeMap<String, Entry>,
    #[serde(default, deserialize_with = "lenient", skip_serializing_if = "BTreeMap::is_empty")]
    by_project: BTreeMap<String, Placed>,
}

/// A `by_project` that does not read is dropped alone: the folder entries must not be set aside with it.
fn lenient<'de, D: serde::Deserializer<'de>>(from: D) -> Result<BTreeMap<String, Placed>, D::Error> {
    Ok(serde_json::from_value(serde_json::Value::deserialize(from)?).unwrap_or_default())
}

/// Whether the id entry filed under `id_key` belongs to this account and folder.
fn is_at(id_key: &str, placed: &Placed, account: Option<&str>, folder: &str) -> bool {
    placed.root == folder && id_key.rsplit_once('\n').is_some_and(|(a, _)| a == account.unwrap_or(""))
}

fn drop_oldest(file: &mut File) {
    loop {
        // Counted by account and folder, however many places name one.
        let mut used: BTreeMap<String, u64> = file.projects.iter().map(|(k, e)| (k.clone(), e.used)).collect();
        for (k, e) in &file.by_project {
            let Some((account, _)) = k.rsplit_once('\n') else { continue };
            let last = used.entry(key(Some(account), &e.root)).or_default();
            *last = (*last).max(e.used);
        }
        if used.len() <= MAX_PROJECTS {
            return;
        }
        let Some((oldest, _)) = used.into_iter().min_by_key(|(_, at)| *at) else { return };
        file.projects.remove(&oldest);
        file.by_project.retain(|k, e| !k.rsplit_once('\n').is_some_and(|(a, _)| key(Some(a), &e.root) == oldest));
    }
}

/// The text a folder or a project id is filed under for an account (None: the default account): accounts are never mixed.
fn key(account: Option<&str>, project: &str) -> String {
    format!("{}\n{}", account.unwrap_or(""), project)
}

/// Whether a decision about this scan may be remembered for the project. Not when a configuration file is a link (what the hash covers is not
/// what the program reads), too big to be read (its "hash" is a size and a time, easy to forge) or not valid (the person was shown no
/// content). Danger is allowed: a person who chose to remember it was asked in stronger words.
pub fn remember_allowed(scan: &Scan) -> bool {
    scan.needs_decision() && !scan.findings.iter().any(|f| matches!(f.key, "link" | "too_big" | "malformed"))
}

pub struct TrustStore {
    path: PathBuf,
    lock: Mutex<()>,
}

impl TrustStore {
    /// A file that cannot be read is kept as `.broken` and the store starts empty.
    pub fn open(path: PathBuf) -> Self {
        let store = Self { path, lock: Mutex::new(()) };
        let _ = store.read_or_set_aside();
        store
    }

    /// The file as it is: Some(empty) when there is none or it is not this file (that one is first moved to `.broken`, so what is written
    /// next never destroys it); None when it exists but cannot be read now (nothing is written over it then).
    fn read_or_set_aside(&self) -> Option<File> {
        match std::fs::read(&self.path) {
            Ok(bytes) => match serde_json::from_slice::<File>(&bytes) {
                Ok(file) => Some(file),
                Err(_) => {
                    let _ = std::fs::rename(&self.path, self.path.with_extension("json.broken"));
                    Some(File::default())
                }
            },
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Some(File::default()),
            Err(_) => None,
        }
    }

    fn load(&self) -> File {
        std::fs::read(&self.path).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default()
    }

    /// Whether a new chat at `place` may skip the question: something was recorded for its folder or for its project in that folder, and the
    /// files as they are now (`scan`, made at the start of this chat) give the same hashes, and a decision about them may be remembered.
    pub fn trusts(&self, place: &Place, scan: &Scan) -> bool {
        if !remember_allowed(scan) {
            return false;
        }
        let same = |hash: &str, strong: Option<&str>| !hash.is_empty() && hash == scan.hash && strong == Some(scan.strong.as_str());
        let _guard = self.lock.lock().unwrap_or_else(|p| p.into_inner());
        let file = self.load();
        file.projects.get(&key(place.account.as_deref(), &place.folder)).is_some_and(|e| same(&e.hash, e.strong.as_deref()))
            || place.id_key().and_then(|k| file.by_project.get(&k)).is_some_and(|e| e.root == place.folder && same(&e.hash, e.strong.as_deref()))
    }

    /// Records what was trusted there (nothing for a scan that may not be remembered).
    pub fn record(&self, place: &Place, scan: &Scan) -> bool {
        self.record_at(place, scan, crate::now_ms())
    }

    fn record_at(&self, place: &Place, scan: &Scan, used: u64) -> bool {
        if !remember_allowed(scan) {
            return false;
        }
        let _guard = self.lock.lock().unwrap_or_else(|p| p.into_inner());
        let Some(mut file) = self.read_or_set_aside() else { return false };
        file.v = 1;
        let (account, strong) = (place.account.as_deref(), Some(scan.strong.clone()));
        file.projects.insert(key(account, &place.folder), Entry { hash: scan.hash.clone(), strong: strong.clone(), used });
        // An id the folder had before would still hold what was trusted then.
        file.by_project.retain(|k, e| !is_at(k, e, account, &place.folder));
        if let Some(k) = place.id_key() {
            file.by_project.insert(k, Placed { hash: scan.hash.clone(), strong, used, root: place.folder.clone() });
        }
        drop_oldest(&mut file);
        self.write(&file)
    }

    fn write(&self, file: &File) -> bool {
        serde_json::to_string_pretty(file).is_ok_and(|text| crate::private::write_atomic(&self.path, &text).is_ok())
    }

    /// Forgets what was trusted for the folder, under every id too: new chats ask again (chats already made keep what they were told).
    pub fn forget(&self, account: Option<&str>, folder: &str) -> bool {
        let _guard = self.lock.lock().unwrap_or_else(|p| p.into_inner());
        let Some(mut file) = self.read_or_set_aside() else { return false };
        let had = file.projects.remove(&key(account, folder)).is_some();
        let ids = file.by_project.len();
        file.by_project.retain(|k, e| !is_at(k, e, account, folder));
        // True only when there was a trust and the file without it was written: otherwise the trust is still in force.
        (had || file.by_project.len() != ids) && self.write(&file)
    }

    /// Whether the folder has a recorded trust (for the form to say so; not a decision to skip anything).
    pub fn has(&self, account: Option<&str>, folder: &str) -> bool {
        let _guard = self.lock.lock().unwrap_or_else(|p| p.into_inner());
        let file = self.load();
        file.projects.contains_key(&key(account, folder)) || file.by_project.iter().any(|(k, e)| is_at(k, e, account, folder))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project_check::{Finding, Severity};

    fn scan(key: &'static str, severity: Severity, material: &str) -> Scan {
        Scan { findings: vec![Finding { severity, file: ".claude/settings.json", key, text: String::new() }], hash: crate::worktree::fnv(material.as_bytes()), strong: crate::sha256::hex(material.as_bytes()) }
    }

    fn at(folder: &str) -> Place {
        Place { account: None, project: None, folder: folder.into() }
    }

    impl Place {
        fn with(mut self, id: &str) -> Self {
            self.project = Some(ProjectId(id.into()));
            self
        }
    }

    /// The file as 0.1.9 to 0.1.11 read and write it.
    #[derive(Serialize, Deserialize)]
    struct OldFile {
        v: u32,
        projects: BTreeMap<String, Entry>,
    }

    fn old_rewrite(path: &std::path::Path, change: impl FnOnce(&mut OldFile)) {
        let mut old: OldFile = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        change(&mut old);
        std::fs::write(path, serde_json::to_string(&old).unwrap()).unwrap();
    }

    #[test]
    fn a_trust_forgotten_by_an_older_version_stays_forgotten_and_one_it_keeps_holds() {
        let (dir, store) = store();
        let path = dir.path().join("project_trust.json");
        let s = scan("hooks", Severity::Danger, "x");
        let (a, b) = (at("/a").with("0000000a"), at("/b").with("0000000b"));
        store.record(&a, &s);
        store.record(&b, &s);
        old_rewrite(&path, |old| {
            assert!(old.projects.remove("\n/a").is_some(), "filed where the older version looks");
        });
        assert!(!store.trusts(&a, &s) && !store.has(None, "/a"));
        assert!(store.trusts(&b, &s));
    }

    #[test]
    fn a_project_id_counts_only_in_the_folder_and_account_it_was_recorded_for() {
        let (dir, store) = store();
        let path = dir.path().join("project_trust.json");
        let s = scan("hooks", Severity::Danger, "x");
        store.record(&at("/a").with("0000000a"), &s);
        assert!(!store.trusts(&at("/elsewhere").with("0000000a"), &s));
        assert!(!store.trusts(&Place { account: Some("w".into()), ..at("/a").with("0000000a") }, &s));
        // Only the id entry is left: it holds in its folder, and forgetting the folder removes it.
        let mut file: File = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        file.projects.clear();
        std::fs::write(&path, serde_json::to_string(&file).unwrap()).unwrap();
        assert!(store.trusts(&at("/a").with("0000000a"), &s) && store.has(None, "/a"));
        assert!(!store.trusts(&at("/a"), &s) && !store.trusts(&at("/a").with("0000000b"), &s));
        assert!(!store.forget(Some("w"), "/a"));
        assert!(store.forget(None, "/a") && !store.trusts(&at("/a").with("0000000a"), &s));
    }

    #[test]
    fn an_id_the_folder_had_before_goes_with_the_next_record_or_forget() {
        let (_dir, store) = store();
        let (one, two) = (scan("hooks", Severity::Danger, "one"), scan("hooks", Severity::Danger, "two"));
        store.record(&at("/a").with("0000000a"), &one);
        store.record(&at("/a").with("0000000b"), &two);
        assert!(!store.trusts(&at("/a").with("0000000a"), &one));
        assert!(store.forget(None, "/a") && !store.has(None, "/a"));
    }

    #[test]
    fn an_id_map_or_an_id_that_is_not_one_leaves_the_folder_entries_in_force() {
        let (dir, store) = store();
        let path = dir.path().join("project_trust.json");
        let s = scan("hooks", Severity::Danger, "x");
        store.record(&at("/a").with("a\nb"), &s);
        assert!(!std::fs::read_to_string(&path).unwrap().contains("by_project"));
        let mut value: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        value["by_project"] = 5.into();
        std::fs::write(&path, value.to_string()).unwrap();
        assert!(TrustStore::open(path.clone()).trusts(&at("/a"), &s));
        assert!(!dir.path().join("project_trust.json.broken").exists());
    }

    fn store() -> (tempfile::TempDir, TrustStore) {
        let dir = tempfile::tempdir().unwrap();
        let store = TrustStore::open(dir.path().join("project_trust.json"));
        (dir, store)
    }

    #[test]
    fn what_was_trusted_holds_across_a_restart_in_a_private_file_and_only_for_the_same_hashes() {
        let (dir, store) = store();
        let shown = scan("hooks", Severity::Danger, "one");
        assert!(store.record(&at("/p"), &shown));
        let again = TrustStore::open(dir.path().join("project_trust.json"));
        assert!(again.trusts(&at("/p"), &shown));
        assert!(!again.trusts(&at("/p"), &scan("hooks", Severity::Danger, "two")), "any change of the risky parts asks again");
        assert!(!again.trusts(&at("/other"), &shown), "another project does not inherit it");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(dir.path().join("project_trust.json")).unwrap().permissions().mode() & 0o777, 0o600);
        }
    }

    #[test]
    fn an_instruction_file_in_downloads_is_remembered_only_for_the_same_content() {
        let (_dir, store) = store();
        let home = tempfile::tempdir().unwrap();
        let cwd = home.path().join("Downloads");
        std::fs::create_dir_all(&cwd).unwrap();
        std::fs::write(cwd.join("CLAUDE.md"), "one").unwrap();
        let shown = crate::project_check::scan_with(&cwd, Some(home.path()));
        assert!(shown.needs_decision() && remember_allowed(&shown));
        assert!(store.record(&at("/d"), &shown));
        assert!(store.trusts(&at("/d"), &crate::project_check::scan_with(&cwd, Some(home.path()))));
        std::fs::write(cwd.join("CLAUDE.md"), "two").unwrap();
        assert!(!store.trusts(&at("/d"), &crate::project_check::scan_with(&cwd, Some(home.path()))), "a changed file asks again");
    }

    #[test]
    fn a_link_a_file_too_big_or_not_valid_is_never_recorded_or_trusted() {
        let (_dir, store) = store();
        for key in ["link", "too_big", "malformed"] {
            let s = scan(key, Severity::Warn, key);
            assert!(!remember_allowed(&s), "{key}");
            assert!(!store.record(&at("/p"), &s), "{key}");
            assert!(!store.trusts(&at("/p"), &s), "{key}");
        }
        // Nothing risky at all: nothing to remember either.
        let calm = Scan { findings: vec![], hash: "h".into(), strong: "s".into() };
        assert!(!store.record(&at("/p"), &calm));
    }

    #[test]
    fn a_hand_written_entry_only_skips_the_question_when_the_files_as_they_are_match_it() {
        let (dir, _store) = store();
        let path = dir.path().join("project_trust.json");
        let current = scan("hooks", Severity::Danger, "now");
        let write = |entry: serde_json::Value| std::fs::write(&path, serde_json::json!({"v": 1, "projects": {"\n/p": entry}}).to_string()).unwrap();
        write(serde_json::json!({"hash": "0000", "strong": "ffff"}));
        assert!(!TrustStore::open(path.clone()).trusts(&at("/p"), &current), "wrong hashes");
        write(serde_json::json!({"hash": current.hash}));
        assert!(!TrustStore::open(path.clone()).trusts(&at("/p"), &current), "a weak hash alone is not enough");
        write(serde_json::json!({"hash": current.hash, "strong": "ffff"}));
        assert!(!TrustStore::open(path.clone()).trusts(&at("/p"), &current), "the strong one must agree too");
        write(serde_json::json!({"hash": "", "strong": ""}));
        assert!(!TrustStore::open(path.clone()).trusts(&at("/p"), &current));
        write(serde_json::json!({"hash": current.hash, "strong": current.strong}));
        assert!(TrustStore::open(path).trusts(&at("/p"), &current), "the same files: the question is skipped");
    }

    #[test]
    fn forgetting_removes_only_that_project_and_says_whether_there_was_one() {
        let (_dir, store) = store();
        let s = scan("hooks", Severity::Danger, "x");
        store.record(&at("/a"), &s);
        store.record(&at("/b"), &s);
        assert!(store.has(None, "/a"));
        assert!(store.forget(None, "/a"));
        assert!(!store.has(None, "/a") && store.has(None, "/b"));
        assert!(!store.forget(None, "/a"), "nothing left to forget");
        assert!(!store.trusts(&at("/a"), &s));
    }

    #[cfg(unix)]
    #[test]
    fn forgetting_says_so_only_when_the_change_was_written() {
        use std::os::unix::fs::PermissionsExt;
        let (dir, store) = store();
        let s = scan("hooks", Severity::Danger, "x");
        store.record(&at("/a"), &s);
        std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o500)).unwrap();
        // A program that may write anyway (root) cannot show a failed write: nothing to check then.
        let can_still_write = std::fs::File::create(dir.path().join(".probe")).is_ok();
        let forgot = store.forget(None, "/a");
        std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
        if !can_still_write {
            assert!(!forgot, "the file could not be written, so the trust is still there and must not be reported forgotten");
            assert!(store.trusts(&at("/a"), &s));
        }
    }

    #[test]
    fn the_account_is_part_of_the_key() {
        assert_ne!(key(Some("a1"), "/p"), key(None, "/p"));
        assert_ne!(key(Some("a1"), "/p"), key(Some("a2"), "/p"));
        assert_eq!(key(None, "/p"), "\n/p");
    }

    #[test]
    fn the_project_used_longest_ago_is_dropped_past_the_cap() {
        let (_dir, store) = store();
        let s = scan("hooks", Severity::Danger, "x");
        for i in 0..=MAX_PROJECTS as u64 {
            store.record_at(&at(&format!("/p{i}")).with(&format!("{i:08x}")), &s, 1000 + i);
        }
        assert!(!store.has(None, "/p0") && store.has(None, "/p1") && store.has(None, &format!("/p{MAX_PROJECTS}")));
    }

    #[test]
    fn a_file_that_is_bad_at_open_or_goes_bad_later_is_kept_aside_and_never_written_over() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("project_trust.json");
        std::fs::write(&path, "{ not json").unwrap();
        let store = TrustStore::open(path.clone());
        assert_eq!(std::fs::read_to_string(dir.path().join("project_trust.json.broken")).unwrap(), "{ not json");
        let s = scan("hooks", Severity::Danger, "x");
        assert!(store.record(&at("/a"), &s));
        std::fs::write(&path, [0xff, 0xfe, 0x00]).unwrap();
        assert!(store.record(&at("/b"), &s), "the write goes on into a fresh file");
        assert_eq!(std::fs::read(dir.path().join("project_trust.json.broken")).unwrap(), vec![0xff, 0xfe, 0x00], "and the bad one is what was kept");
    }
}
