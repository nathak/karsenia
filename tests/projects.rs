//! The projects file is made once from the chats and the form's remembered folders, and nothing that was there before is changed.
use std::collections::BTreeMap;
use std::path::Path;

use tenrec::server::{start, Config};

fn config(root: &Path) -> Config {
    Config { port: 0, data_dir: root.join("data"), bin: Some("/bin/true".into()), mcp_bin: None, extract: Default::default(), propose: Default::default(), sched: Default::default() }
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
    let root = dir.path().canonicalize().unwrap();
    let (a, b) = (root.join("a"), root.join("b"));
    std::fs::create_dir_all(&a).unwrap();
    std::fs::create_dir_all(&b).unwrap();
    let data = root.join("data");
    {
        let server = start(config(&root)).await.unwrap();
        for folder in [&a, &a, &b] {
            server.registry.create_in(folder.to_str().unwrap(), None, None, false, None).unwrap();
        }
        assert_eq!(server.registry.projects().list().len(), 0, "an empty data folder made an empty file: later chats wait for a later stage");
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
