//! A new chat's file says which project it is in; an older file says nothing and is left that way.
use tenrec::server::{start, Config};

fn config(data: std::path::PathBuf) -> Config {
    Config { port: 0, data_dir: data, bin: Some(env!("CARGO_BIN_EXE_fake-claude").into()), mcp_bin: None, extract: Default::default(), propose: Default::default(), sched: Default::default() }
}

fn meta_file(data: &std::path::Path, sid: &str) -> serde_json::Value {
    serde_json::from_slice(&std::fs::read(tenrec::session::meta_path(data, sid)).unwrap()).unwrap()
}

#[tokio::test]
async fn a_new_chat_records_its_project() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let project = root.join("p");
    std::fs::create_dir_all(&project).unwrap();
    let server = start(config(root.join("data"))).await.unwrap();
    let chat = server.registry.create_in(project.to_str().unwrap(), None, None, false, None).unwrap();
    let id = server.registry.projects().resolve(&project).expect("a project");
    assert_eq!(meta_file(&root.join("data"), &chat.sid)["project"], id.0.as_str());
}

#[tokio::test]
async fn a_chat_is_still_made_when_the_projects_file_is_of_a_newer_version() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let project = root.join("p");
    std::fs::create_dir_all(&project).unwrap();
    std::fs::create_dir_all(root.join("data")).unwrap();
    let newer = br#"{"v":2,"projects":[]}"#;
    std::fs::write(root.join("data/projects.json"), newer).unwrap();
    let server = start(config(root.join("data"))).await.unwrap();
    let chat = server.registry.create_in(project.to_str().unwrap(), None, None, false, None).unwrap();
    assert!(meta_file(&root.join("data"), &chat.sid).get("project").is_none());
    assert_eq!(std::fs::read(root.join("data/projects.json")).unwrap(), newer);
}

#[test]
fn an_older_chat_file_stays_without_a_project() {
    let old = serde_json::to_value(tenrec::session::new_meta("/p".into(), None, None, false, None)).unwrap();
    assert!(old.get("project").is_none());
    let mut newer = old.clone();
    newer["project"] = "0000abcd".into();
    newer["a_later_field"] = 1.into();
    let meta: tenrec::session::Meta = serde_json::from_value(newer).unwrap();
    assert_eq!(meta.project.map(|p| p.0).as_deref(), Some("0000abcd"));
    assert!(serde_json::from_value::<tenrec::session::Meta>(old).unwrap().project.is_none());
}

#[tokio::test]
async fn saving_defaults_on_the_project_page_keeps_the_remembered_account() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let project = root.join("p");
    std::fs::create_dir_all(&project).unwrap();
    let server = start(config(root.join("data"))).await.unwrap();
    let chat = server.registry.create_in(project.to_str().unwrap(), None, None, false, None).unwrap();
    let mut meta = chat.info().await.unwrap().meta;
    meta.account = Some(tenrec::accounts::AccountRef { id: "gone".into(), name: "Gone".into() });
    server.registry.remember_defaults(&meta, project.to_str());
    let entry = tenrec::project_defaults::Entry { permission: Some("plan".into()), ..Default::default() };
    assert!(server.registry.set_project_defaults(project.to_str().unwrap(), entry));
    let kept = server.registry.projects().defaults_of(&project).expect("defaults");
    assert_eq!((kept.account.as_deref(), kept.permission.as_deref()), (Some("gone"), Some("plan")));
}

#[tokio::test]
async fn skipping_every_check_is_never_in_either_defaults_file() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let project = root.join("p");
    std::fs::create_dir_all(&project).unwrap();
    let data = root.join("data");
    let server = start(config(data.clone())).await.unwrap();
    let chat = server.registry.create_in(project.to_str().unwrap(), None, None, false, None).unwrap();
    let mut meta = chat.info().await.unwrap().meta;
    meta.permission_mode = tenrec::claude::perm::PermMode::Bypass;
    server.registry.remember_defaults(&meta, project.to_str());
    let entry = tenrec::project_defaults::Entry { permission: Some("bypassPermissions".into()), ..Default::default() };
    assert!(server.registry.set_project_defaults(project.to_str().unwrap(), entry));
    let saved = |name: &str| std::fs::read_to_string(data.join(name)).unwrap();
    for name in ["projects.json", "project_defaults.json"] {
        assert!(!saved(name).contains("bypassPermissions"), "{name}");
    }
    drop((chat, server));

    // Put there by hand: it is not handed to the form.
    let mut file: serde_json::Value = serde_json::from_str(&saved("projects.json")).unwrap();
    file["projects"][0]["defaults"]["permission"] = "bypassPermissions".into();
    file["projects"][0]["defaults"]["used"] = u64::MAX.into();
    file["projects"][0]["defaults"]["model"] = "haiku".into();
    std::fs::write(data.join("projects.json"), file.to_string()).unwrap();
    let server = start(config(data)).await.unwrap();
    let answer = server.registry.project_defaults(project.to_str().unwrap(), None);
    assert_eq!((&answer["found"], &answer["model"]), (&true.into(), &"haiku".into()), "the hand-written file is what answers: {answer}");
    assert!(!answer.to_string().contains("bypassPermissions"), "{answer}");
}
