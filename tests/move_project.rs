//! A project whose folder was moved by hand: what follows it, what does not, and what blocks the move.
#![cfg(unix)]
use std::path::{Path, PathBuf};

use tenrec::registry::Blocker;
use tenrec::server::{start, Config, Running};

const SESSION: &str = "748aa02c-6299-4224-8d60-1131a940bf14";

struct Rig {
    _dir: tempfile::TempDir,
    root: PathBuf,
    server: Running,
    account: String,
    config: PathBuf,
}

fn config(root: &Path) -> Config {
    Config { port: 0, data_dir: root.join("data"), bin: Some(env!("CARGO_BIN_EXE_fake-claude").into()), mcp_bin: None, extract: Default::default(), propose: Default::default(), sched: Default::default() }
}

/// One chat in `old` that has had a turn: its session file is in its own settings folder, and its trust is its own and remembered.
async fn rig() -> (Rig, String) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let old = root.join("old");
    std::fs::create_dir_all(&old).unwrap();
    let first = start(config(&root)).await.unwrap();
    let account = first.registry.add_account("work", tenrec::accounts::AccountKind::Claude).unwrap().id.as_str().to_owned();
    let settings = first.registry.account_login(&account).unwrap().0;
    let sid = first.registry.create_in(old.to_str().unwrap(), None, None, false, Some(&account)).unwrap().sid.clone();
    first.registry.realm(Some(&account)).unwrap().memory.clone().unwrap().add(tenrec::memory::NewMem { scope: "project", cwd: Some(old.to_str().unwrap().into()), kind: "fact".into(), text: "built with make".into(), source: "manual", sid: None, seq: None, status: "active", instr: false, allow_secret: false });
    drop(first);
    let meta_path = tenrec::session::meta_path(&root.join("data"), &sid);
    let mut meta: serde_json::Value = serde_json::from_slice(&std::fs::read(&meta_path).unwrap()).unwrap();
    meta["claude_session_id"] = SESSION.into();
    meta["project_cfg"] = serde_json::json!({"Trusted": {"hash": "h"}});
    std::fs::write(&meta_path, meta.to_string()).unwrap();
    let file = tenrec::handover::session_path(&settings, old.to_str().unwrap(), SESSION);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, "{\"type\":\"user\"}\n").unwrap();
    let server = start(config(&root)).await.unwrap();
    (Rig { _dir: dir, root, server, account, config: settings }, sid)
}

#[tokio::test]
async fn a_moved_folder_takes_the_project_its_chats_and_notes_but_not_the_trust() {
    let (r, sid) = rig().await;
    let (old, new) = (r.root.join("old"), r.root.join("new"));
    let registry = &r.server.registry;
    let id = registry.projects().resolve(&old).unwrap();

    std::fs::create_dir_all(&new).unwrap();
    let (plan, _) = registry.move_preview(&id, new.to_str().unwrap()).await.unwrap();
    assert_eq!(plan.blockers, [Blocker::OldStillThere]);
    assert!(registry.move_root(&id, new.to_str().unwrap()).await.is_err());

    // A named chat keeps an idle program between messages: the move ends it and waits for it before copying.
    registry.get(&sid).unwrap().rename("named".into()).await.unwrap();
    std::fs::remove_dir(&old).unwrap();
    let (plan, _) = registry.move_preview(&id, new.to_str().unwrap()).await.unwrap();
    assert!(plan.blockers.is_empty() && plan.can_apply(), "{plan:?}");
    assert_eq!((plan.chats, plan.copies, plan.notes, plan.starts_over.len()), (1, 1, 1, 0));

    let report = tokio::time::timeout(std::time::Duration::from_secs(20), registry.move_root(&id, new.to_str().unwrap())).await.expect("the held program ends").unwrap();
    assert_eq!((report.moved, report.failed.len()), (1, 0), "{report:?}");
    let meta: serde_json::Value = serde_json::from_slice(&std::fs::read(tenrec::session::meta_path(&r.root.join("data"), &sid)).unwrap()).unwrap();
    assert_eq!(meta["cwd"], new.to_str().unwrap());
    assert!(meta.get("project_cfg").is_none_or(|v| v.is_null()), "the chat's own trust was for the old folder: {meta}");
    let config = r.config.clone();
    for folder in [&old, &new] {
        assert!(tenrec::handover::session_path(&config, folder.to_str().unwrap(), SESSION).is_file(), "copied, and the original stays");
    }
    let memory = registry.realm(Some(&r.account)).unwrap().memory.clone().unwrap();
    assert_eq!((memory.count_project(old.to_str().unwrap()), memory.count_project(new.to_str().unwrap())), (0, 1));
    assert_eq!(registry.projects().resolve(&new), Some(id.clone()));
    assert_eq!(registry.projects().resolve(&old), Some(id.clone()), "the old path finds it while nothing is there");
    std::fs::create_dir(&old).unwrap();
    assert_eq!(registry.projects().resolve(&old), None, "a folder made there again is another project");

    let (plan, _) = registry.move_preview(&id, new.to_str().unwrap()).await.unwrap();
    assert!(!plan.can_apply(), "nothing is left, and nothing is taken from the new folder at the old path: {plan:?}");
}

#[tokio::test]
async fn the_old_folder_gives_a_new_project_neither_defaults_nor_history() {
    let (r, sid) = rig().await;
    let (old, new) = (r.root.join("old"), r.root.join("new"));
    let (old_text, new_text) = (old.to_str().unwrap(), new.to_str().unwrap());
    let registry = &r.server.registry;
    let id = registry.projects().resolve(&old).unwrap();
    assert!(registry.set_project_defaults(old_text, tenrec::project_defaults::Entry { permission: Some("plan".into()), ..Default::default() }));
    let index = registry.realm(Some(&r.account)).unwrap().index.clone().unwrap();
    let said = serde_json::from_value(serde_json::json!({"v": 1, "sid": sid, "seq": 1_000_000, "ts": 1, "kind": "user", "data": {"text": "needle words here"}})).unwrap();
    index.add(old_text, 0, &said);

    std::fs::rename(&old, &new).unwrap();
    registry.move_root(&id, new_text).await.unwrap();
    index.flush();
    let found = |cwd: &str| index.search(&tenrec::index::SearchQuery { q: "needle".into(), cwd: Some(cwd.into()), limit: 20, ..Default::default() }).unwrap().len();
    assert_eq!((found(new_text), found(old_text)), (1, 0));
    std::fs::create_dir(&old).unwrap();
    assert_eq!(registry.project_defaults(old_text, None)["found"], false);
    assert_eq!(registry.project_defaults(new_text, None)["permission"], "plan");
    // The older file, which 0.1.10 reads, moved too.
    let file: serde_json::Value = serde_json::from_slice(&std::fs::read(r.root.join("data/project_defaults.json")).unwrap()).unwrap();
    assert!(file["projects"].get(new_text).is_some() && file["projects"].get(old_text).is_none(), "{file}");
}

#[tokio::test]
async fn what_was_deleted_follows_the_move_and_a_failed_write_of_the_defaults_can_be_finished() {
    let (r, _sid) = rig().await;
    let (old, new) = (r.root.join("old"), r.root.join("new"));
    let (old_text, new_text) = (old.to_str().unwrap(), new.to_str().unwrap());
    let registry = &r.server.registry;
    let id = registry.projects().resolve(&old).unwrap();
    let memory = registry.realm(Some(&r.account)).unwrap().memory.clone().unwrap();
    let note = memory.overview(Some(old_text)).project[0].id;
    assert!(memory.delete(note));
    assert!(registry.set_project_defaults(old_text, tenrec::project_defaults::Entry { permission: Some("plan".into()), ..Default::default() }));
    let path = r.root.join("data/project_defaults.json");
    let bytes = std::fs::read(&path).unwrap();
    std::fs::remove_file(&path).unwrap();
    std::fs::create_dir(&path).unwrap();

    std::fs::rename(&old, &new).unwrap();
    let report = registry.move_root(&id, new_text).await.unwrap();
    assert_eq!((report.moved, report.failed.len()), (1, 1), "{report:?}");
    assert!(memory.undo_delete(note));
    assert_eq!((memory.count_project(old_text), memory.count_project(new_text)), (0, 1));

    std::fs::remove_dir(&path).unwrap();
    std::fs::write(&path, bytes).unwrap();
    let (plan, _) = registry.move_preview(&id, new_text).await.unwrap();
    assert!(plan.can_apply() && plan.leftover == 1, "{plan:?}");
    assert!(registry.move_root(&id, new_text).await.unwrap().failed.is_empty());
    let file: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert!(file["projects"].get(new_text).is_some() && file["projects"].get(old_text).is_none(), "{file}");
    assert!(!registry.move_preview(&id, new_text).await.unwrap().0.can_apply());
}

#[tokio::test]
async fn a_move_to_a_folder_that_will_not_do_is_blocked_and_a_failed_chat_is_finished_by_asking_again() {
    let (r, _sid) = rig().await;
    let (old, new, other) = (r.root.join("old"), r.root.join("new"), r.root.join("other"));
    let registry = &r.server.registry;
    let id = registry.projects().resolve(&old).unwrap();
    std::fs::create_dir_all(&other).unwrap();
    registry.create_in(other.to_str().unwrap(), None, None, false, None).unwrap();
    std::fs::rename(&old, &new).unwrap();
    for (to, blocker) in [(r.root.join("data"), Blocker::Unsafe), (r.root.join("missing"), Blocker::NotAFolder), (other.clone(), Blocker::OtherProject("other".into()))] {
        let (plan, _) = registry.move_preview(&id, to.to_str().unwrap()).await.unwrap();
        assert!(plan.blockers.contains(&blocker), "{to:?}: {plan:?}");
    }

    let config = r.config.clone();
    let there = tenrec::handover::session_path(&config, new.to_str().unwrap(), SESSION);
    std::fs::create_dir_all(there.parent().unwrap()).unwrap();
    std::fs::write(&there, "{\"type\":\"other\"}\n").unwrap();
    let report = registry.move_root(&id, new.to_str().unwrap()).await.unwrap();
    assert_eq!((report.moved, report.failed.len()), (0, 1), "{report:?}");
    assert_eq!(std::fs::read_to_string(&there).unwrap(), "{\"type\":\"other\"}\n");

    std::fs::remove_file(&there).unwrap();
    // A folder is there again where the chat was left: it is not taken out of it.
    std::fs::create_dir(&old).unwrap();
    let (plan, chats) = registry.move_preview(&id, new.to_str().unwrap()).await.unwrap();
    assert!(chats.is_empty() && !plan.can_apply(), "{plan:?}");
    std::fs::remove_dir(&old).unwrap();
    let report = registry.move_root(&id, new.to_str().unwrap()).await.unwrap();
    assert_eq!((report.moved, report.failed.len()), (1, 0), "{report:?}");
    assert!(there.is_file());
}

#[tokio::test]
async fn a_folder_another_project_has_taken_since_is_never_moved_from() {
    let (r, _sid) = rig().await;
    let (old, new, third) = (r.root.join("old"), r.root.join("new"), r.root.join("third"));
    let registry = &r.server.registry;
    let id = registry.projects().resolve(&old).unwrap();
    std::fs::rename(&old, &new).unwrap();
    registry.move_root(&id, new.to_str().unwrap()).await.unwrap();
    // Another project is made where the first one was, and that folder goes away too. A chat of the first is still filed there, as
    // one left behind by a move that failed part way.
    std::fs::create_dir(&old).unwrap();
    let other = registry.create_in(old.to_str().unwrap(), None, None, false, None).unwrap().sid.clone();
    assert!(registry.set_project_defaults(old.to_str().unwrap(), tenrec::project_defaults::Entry { permission: Some("plan".into()), ..Default::default() }));
    std::fs::remove_dir(&old).unwrap();
    let second = registry.projects().list().into_iter().find(|p| p.id != id).unwrap().id;
    std::fs::create_dir(&old).unwrap();
    std::fs::rename(&old, r.root.join("elsewhere")).unwrap();
    let (plan, chats) = registry.move_preview(&second, r.root.join("elsewhere").to_str().unwrap()).await.unwrap();
    assert_eq!(chats.iter().map(|c| c.meta.sid.as_str()).collect::<Vec<_>>(), [other.as_str()], "{plan:?}");
    std::fs::rename(&new, &third).unwrap();
    let report = registry.move_root(&id, third.to_str().unwrap()).await.unwrap();
    assert_eq!((report.moved, report.failed.len()), (1, 0), "{report:?}");
    let meta: serde_json::Value = serde_json::from_slice(&std::fs::read(tenrec::session::meta_path(&r.root.join("data"), &other)).unwrap()).unwrap();
    assert_eq!(meta["cwd"], old.to_str().unwrap(), "the other project's chat stays");
    let defaults: serde_json::Value = serde_json::from_slice(&std::fs::read(r.root.join("data/project_defaults.json")).unwrap()).unwrap();
    assert!(defaults["projects"].get(old.to_str().unwrap()).is_some(), "the other project's defaults stay: {defaults}");
}

#[tokio::test]
async fn a_chat_that_cannot_be_saved_or_looked_at_stays_and_is_moved_by_asking_again() {
    use std::os::unix::fs::PermissionsExt;
    let (r, sid) = rig().await;
    let (old, new) = (r.root.join("old"), r.root.join("new"));
    let registry = &r.server.registry;
    let id = registry.projects().resolve(&old).unwrap();
    std::fs::rename(&old, &new).unwrap();
    let saved = || -> serde_json::Value { serde_json::from_slice(&std::fs::read(tenrec::session::meta_path(&r.root.join("data"), &sid)).unwrap()).unwrap() };

    // The account's settings folder cannot be looked at.
    let aside = r.root.join("aside");
    std::fs::rename(&r.config, &aside).unwrap();
    let report = registry.move_root(&id, new.to_str().unwrap()).await.unwrap();
    assert_eq!((report.moved, report.failed.len()), (0, 1), "{report:?}");
    assert_eq!((saved()["cwd"].as_str(), saved()["claude_session_id"].as_str()), (old.to_str(), Some(SESSION)));
    std::fs::rename(&aside, &r.config).unwrap();

    // The chat's record cannot be written. A program that may write anyway (root) cannot show this.
    let data = r.root.join("data");
    let mode = std::fs::metadata(&data).unwrap().permissions();
    std::fs::set_permissions(&data, std::fs::Permissions::from_mode(0o500)).unwrap();
    if std::fs::File::create(data.join(".probe")).is_err() {
        let chat = registry.get(&sid).unwrap();
        chat.hold().await.unwrap();
        assert!(chat.relocate(new.clone()).await.is_err());
        assert_eq!(chat.info().await.unwrap().meta.cwd, old);
    }
    std::fs::set_permissions(&data, mode).unwrap();
    assert_eq!(saved()["cwd"].as_str(), old.to_str());

    let report = registry.move_root(&id, new.to_str().unwrap()).await.unwrap();
    assert_eq!((report.moved, report.failed.len()), (1, 0), "{report:?}");
    assert_eq!(saved()["cwd"].as_str(), new.to_str());
}

#[tokio::test]
async fn a_project_with_a_live_worktree_chat_is_not_moved() {
    let (r, sid) = rig().await;
    let (old, new) = (r.root.join("old"), r.root.join("new"));
    let id = r.server.registry.projects().resolve(&old).unwrap();
    drop(r.server);
    let meta_path = tenrec::session::meta_path(&r.root.join("data"), &sid);
    let mut meta: serde_json::Value = serde_json::from_slice(&std::fs::read(&meta_path).unwrap()).unwrap();
    let wt = r.root.join("wt");
    std::fs::create_dir(&wt).unwrap();
    // As 0.1.9 leaves a chat it writes again: no project named, so the repository's folder says which.
    meta.as_object_mut().unwrap().remove("project");
    meta["cwd"] = wt.to_str().unwrap().into();
    meta["worktree"] = serde_json::json!({"repo": old, "path": wt, "branch": "tenrec/1", "base_branch": "main", "base_commit": "c"});
    std::fs::write(&meta_path, meta.to_string()).unwrap();
    std::fs::rename(&old, &new).unwrap();

    let server = start(config(&r.root)).await.unwrap();
    let (plan, _) = server.registry.move_preview(&id, new.to_str().unwrap()).await.unwrap();
    assert_eq!(plan.blockers, [Blocker::Worktree(1)]);
    assert!(server.registry.move_root(&id, new.to_str().unwrap()).await.is_err());
    assert_eq!(server.registry.projects().get(&id).unwrap().root, old);
    drop(server);

    meta["worktree"]["removed"] = true.into();
    std::fs::write(&meta_path, meta.to_string()).unwrap();
    let server = start(config(&r.root)).await.unwrap();
    let (plan, _) = server.registry.move_preview(&id, new.to_str().unwrap()).await.unwrap();
    assert!(plan.blockers.is_empty(), "{plan:?}");
}
