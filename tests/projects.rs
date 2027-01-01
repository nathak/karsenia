//! The projects file is made once from the chats and the form's remembered folders, and nothing that was there before is changed.
use std::collections::BTreeMap;
use std::path::Path;

use tenrec::server::{start, Config};

fn config(root: &Path) -> Config {
    Config { port: 0, data_dir: root.join("data"), bin: Some(env!("CARGO_BIN_EXE_fake-claude").into()), mcp_bin: None, extract: Default::default(), propose: Default::default(), sched: Default::default() }
}

/// Every file of the data folder that is not the projects file, with its bytes.
fn old_files(data: &Path) -> BTreeMap<String, Vec<u8>> {
    std::fs::read_dir(data)
        .unwrap()
        .flatten()
        .filter(|e| e.path().is_file() && e.file_name() != "projects.json")
        .map(|e| (e.file_name().to_string_lossy().into_owned(), std::fs::read(e.path()).unwrap()))
        .collect()
}

#[tokio::test]
async fn the_file_is_made_from_the_chats_without_changing_what_was_there_and_is_not_made_again() {
    let dir = tempfile::tempdir().unwrap();
    let root = tenrec::platform::canon(dir.path()).unwrap();
    let (a, b) = (root.join("a"), root.join("b"));
    std::fs::create_dir_all(&a).unwrap();
    std::fs::create_dir_all(&b).unwrap();
    let data = root.join("data");
    {
        let server = start(config(&root)).await.unwrap();
        for folder in [&a, &a, &b] {
            server.registry.create_in(folder.to_str().unwrap(), None, None, false, None).unwrap();
        }
        assert_eq!(server.registry.projects().list().len(), 2, "each new chat names its project, one for each folder");
    }
    // What a person who updates from the version before has: chats, and no projects file.
    let _ = std::fs::remove_file(data.join("projects.json"));
    let before = old_files(&data);
    assert!(before.keys().any(|n| n.ends_with(".meta.json")));

    let server = start(config(&root)).await.unwrap();
    let list = server.registry.projects().list();
    let mut roots: Vec<_> = list.iter().map(|p| p.root.clone()).collect();
    roots.sort();
    assert_eq!(roots, vec![a.clone(), b.clone()], "one project for each folder, twice-used or not");
    assert!(list.iter().all(|p| !p.name.is_empty() && !p.pinned && !p.archived));
    assert_eq!(old_files(&data), before, "no old file was changed, added or removed");
    assert_eq!(server.registry.projects().resolve(&a), Some(list.iter().find(|p| p.root == a).unwrap().id.clone()));
    let ids: Vec<_> = list.iter().map(|p| p.id.clone()).collect();
    drop(server);

    let again = start(config(&root)).await.unwrap();
    assert_eq!(again.registry.projects().list().iter().map(|p| p.id.clone()).collect::<Vec<_>>(), ids, "a second start keeps the ids");
    assert_eq!(old_files(&data), before);
}

/// A data folder of the versions before there were projects: no chat names one, and only the two older files say anything more.
#[tokio::test]
async fn an_old_data_folder_becomes_the_expected_projects() {
    use tenrec::session::{meta_path, new_meta};
    let dir = tempfile::tempdir().unwrap();
    let root = tenrec::platform::canon(dir.path()).unwrap();
    let (data, a, b, c) = (root.join("data"), root.join("a"), root.join("b"), root.join("c"));
    let (gone, never, wt) = (root.join("gone"), root.join("never"), root.join("wts").join("a-1"));
    for folder in [&data, &a, &b, &c, &wt] {
        std::fs::create_dir_all(folder).unwrap();
    }
    let mut sids = Vec::new();
    let mut chat = |cwd: &Path, created: u64, repo: Option<&Path>| {
        let mut meta = new_meta(cwd.to_path_buf(), None, None, false, None);
        meta.created = created;
        let mut json = serde_json::to_value(&meta).unwrap();
        if let Some(repo) = repo {
            json["worktree"] = serde_json::json!({"repo": repo, "path": cwd, "branch": "tenrec/1", "base_branch": "main", "base_commit": "c"});
        }
        assert!(json.get("project").is_none());
        std::fs::write(meta_path(&data, &meta.sid), json.to_string()).unwrap();
        sids.push((meta.sid, repo.unwrap_or(cwd).to_path_buf()));
    };
    chat(&a, 20, None);
    chat(&a, 10, None);
    chat(&b, 30, None);
    chat(&gone, 40, None);
    chat(&wt, 50, Some(&a));
    let entry = |used: u64| serde_json::json!({"model": null, "account": null, "permission": "plan", "worktree": false, "used": used});
    let mut remembered = serde_json::Map::new();
    remembered.insert(c.to_str().unwrap().into(), entry(60));
    remembered.insert(never.to_str().unwrap().into(), entry(70));
    std::fs::write(data.join("project_defaults.json"), serde_json::json!({"v": 1, "projects": remembered}).to_string()).unwrap();
    std::fs::write(data.join("project_trust.json"), serde_json::json!({"v": 1, "projects": {}}).to_string()).unwrap();
    let before = old_files(&data);

    let server = start(config(&root)).await.unwrap();
    let list = server.registry.projects().list();
    let mut made: Vec<_> = list.iter().map(|p| (p.root.clone(), p.name.clone(), p.created)).collect();
    made.sort();
    let name = |p: &Path| p.file_name().unwrap().to_string_lossy().into_owned();
    // A remembered folder that is gone and has no chat makes nothing; the worktree chat is its repository's.
    assert_eq!(made.iter().map(|m| (m.0.clone(), m.1.clone())).collect::<Vec<_>>(), [&a, &b, &c, &gone].map(|p| (p.clone(), name(p))));
    assert_eq!((made[0].2, made[1].2, made[3].2), (10, 30, 40), "as old as the oldest chat");
    let after = old_files(&data);
    for (name, bytes) in &before {
        assert_eq!(after.get(name), Some(bytes), "{name} was changed");
    }
    for (sid, expected) in &sids {
        let meta = server.registry.get(sid).unwrap().info().await.unwrap().meta;
        assert_eq!(server.registry.projects().resolve(&meta.project_dir()), server.registry.projects().resolve(expected), "{sid}");
        assert!(server.registry.projects().resolve(expected).is_some());
    }
}
