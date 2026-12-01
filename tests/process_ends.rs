//! What the chat does when its `claude` process ends by itself: a tool call that never got its result is ended with an error result (so it
//! does not stay "running"), and a model the program refused to start with is given up.
use std::time::Duration;

use tenrec::server::{start, Config};

const FAKE: &str = env!("CARGO_BIN_EXE_fake-claude");
const INIT: &str = r#"{"type":"system","subtype":"init","session_id":"S1","cwd":"/p","model":"haiku"}"#;

struct Rig {
    _dir: tempfile::TempDir,
    root: std::path::PathBuf,
    server: tenrec::server::Running,
    chat: tenrec::session::SessionHandle,
}

async fn rig(scenario: &[&str], model: &str) -> Rig {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    std::fs::write(root.join("scenario.jsonl"), scenario.join("\n") + "\n").unwrap();
    let wrapper = root.join("claude");
    std::fs::write(&wrapper, format!("#!/bin/sh\nFAKE_SCENARIO='{}' FAKE_LOG='{}' exec '{}' \"$@\"\n", root.join("scenario.jsonl").display(), root.join("fake.log").display(), FAKE)).unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&wrapper, std::fs::Permissions::from_mode(0o755)).unwrap();
    let project = root.join("p");
    std::fs::create_dir_all(&project).unwrap();
    let server = start(Config { port: 0, data_dir: root.join("data"), bin: Some(wrapper.display().to_string()), mcp_bin: None, extract: Default::default(), propose: Default::default(), sched: Default::default() }).await.unwrap();
    let chat = server.registry.create_in(project.to_str().unwrap(), Some(model.into()), None, false, None).unwrap();
    Rig { _dir: dir, root, server, chat }
}

impl Rig {
    /// Sends a message and waits until the chat is exited.
    async fn send_until_exited(&self) {
        let (_, mut rx) = self.chat.subscribe(0).await.unwrap();
        self.chat.send("go".into(), vec![]).await.unwrap();
        loop {
            let got = tokio::time::timeout(Duration::from_secs(8), rx.recv()).await.expect("an event in time").unwrap();
            if got.kind == "state" && got.data["state"] == "exited" {
                return;
            }
        }
    }
    async fn events(&self) -> Vec<tenrec::session::Envelope> {
        self.chat.subscribe(0).await.unwrap().0
    }
    async fn meta(&self) -> tenrec::session::Meta {
        self.server.registry.list().await.into_iter().find(|i| i.meta.sid == self.chat.sid).unwrap().meta
    }
    fn spawns(&self) -> Vec<String> {
        std::fs::read_to_string(self.root.join("fake.log")).unwrap_or_default().lines().filter(|l| l.starts_with("ARGV ")).map(str::to_owned).collect()
    }
}

fn call(id: &str, parent: Option<&str>) -> String {
    let parent = parent.map_or("null".to_owned(), |p| format!("\"{p}\""));
    format!(r#"{{"type":"assistant","parent_tool_use_id":{parent},"message":{{"role":"assistant","content":[{{"type":"tool_use","id":"{id}","name":"Bash","input":{{"command":"sleep 99"}}}}]}}}}"#)
}

#[tokio::test]
async fn a_tool_call_without_a_result_is_ended_with_an_error_when_the_process_goes_and_once_only() {
    let (t1, s1) = (call("t1", None), call("s1", Some("t1")));
    let closed = r#"{"type":"user","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"t2","content":"fine"}]}}"#;
    let t2 = call("t2", None);
    let r = rig(&[r#"{"$wait":"user"}"#, INIT, &t2, closed, &t1, &s1, r#"{"$exit":1}"#], "haiku").await;
    r.send_until_exited().await;
    let events = r.events().await;
    let ended: Vec<(&str, Option<&str>, u64)> = events
        .iter()
        .filter(|e| e.kind == "claude" && e.data["host"] == "process_ended")
        .map(|e| (e.data["message"]["content"][0]["tool_use_id"].as_str().unwrap(), e.data["parent_tool_use_id"].as_str(), e.seq))
        .collect();
    assert_eq!(ended.iter().map(|(id, parent, _)| (*id, *parent)).collect::<Vec<_>>(), [("t1", None), ("s1", Some("t1"))], "only the calls without a result, with their parent");
    let exited_at = events.iter().find(|e| e.kind == "state" && e.data["state"] == "exited").unwrap().seq;
    assert!(ended.iter().all(|(_, _, seq)| *seq < exited_at), "the calls are ended before the chat is said to be exited");
    assert_eq!(events.iter().find(|e| e.data["host"] == "process_ended").unwrap().data["message"]["content"][0]["is_error"], true);
}

#[tokio::test]
async fn a_model_the_program_ends_on_before_its_init_is_given_up_and_one_it_started_with_is_kept() {
    // The program ends at once, with no `init`: the model chosen for this start is not one it takes.
    let r = rig(&[r#"{"$wait":"user"}"#, r#"{"$exit":1}"#], "haiku").await;
    r.chat.set_model(Some("bad-model".into())).await.unwrap();
    assert_eq!(r.meta().await.model.as_deref(), Some("bad-model"));
    r.send_until_exited().await;
    assert_eq!(r.meta().await.model.as_deref(), Some("haiku"), "back to the model it had");
    let events = r.events().await;
    assert!(events.iter().any(|e| e.kind == "model" && e.data["reverted"] == true && e.data["model"] == "haiku"));
    assert!(events.iter().any(|e| e.kind == "error" && e.data["message"].as_str().is_some_and(|m| m.contains("bad-model"))));
    assert_eq!(r.spawns().len(), 1);
    assert!(r.spawns()[0].contains("bad-model"));
    r.send_until_exited().await;
    assert_eq!(r.spawns().len(), 2);
    assert!(!r.spawns()[1].contains("bad-model"), "the next start no longer asks for it: {:?}", r.spawns());
}

#[tokio::test]
async fn a_model_the_program_started_with_stays_when_the_process_ends_later() {
    let r = rig(&[r#"{"$wait":"user"}"#, INIT, r#"{"$exit":1}"#], "haiku").await;
    r.chat.set_model(Some("opus".into())).await.unwrap();
    r.send_until_exited().await;
    assert_eq!(r.meta().await.model.as_deref(), Some("opus"), "its init came: the model is one it takes");
    assert!(!r.events().await.iter().any(|e| e.kind == "model" && e.data["reverted"] == true));
}

#[tokio::test]
async fn the_way_back_from_an_unconfirmed_model_survives_the_app_being_closed_before_the_first_start() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    std::fs::write(root.join("scenario.jsonl"), "{\"$wait\":\"user\"}\n{\"$exit\":1}\n").unwrap();
    let wrapper = root.join("claude");
    std::fs::write(&wrapper, format!("#!/bin/sh\nFAKE_SCENARIO='{}' FAKE_LOG='{}' exec '{}' \"$@\"\n", root.join("scenario.jsonl").display(), root.join("fake.log").display(), FAKE)).unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&wrapper, std::fs::Permissions::from_mode(0o755)).unwrap();
    let project = root.join("p");
    std::fs::create_dir_all(&project).unwrap();
    let config = || Config { port: 0, data_dir: root.join("data"), bin: Some(wrapper.display().to_string()), mcp_bin: None, extract: Default::default(), propose: Default::default(), sched: Default::default() };

    let sid = {
        let server = start(config()).await.unwrap();
        let chat = server.registry.create_in(project.to_str().unwrap(), Some("haiku".into()), None, false, None).unwrap();
        chat.set_model(Some("bad-model".into())).await.unwrap();
        let sid = chat.sid.clone();
        chat.stop();
        drop(server);
        sid
    };

    // The app is started again, and the first message starts the program with the model that was never accepted.
    let server = start(config()).await.unwrap();
    let chat = server.registry.get(&sid).expect("the chat is listed again");
    assert_eq!(chat.info().await.unwrap().meta.model.as_deref(), Some("bad-model"));
    let (_, mut rx) = chat.subscribe(0).await.unwrap();
    chat.send("go".into(), vec![]).await.unwrap();
    loop {
        let got = tokio::time::timeout(Duration::from_secs(8), rx.recv()).await.expect("an event in time").unwrap();
        if got.kind == "state" && got.data["state"] == "exited" {
            break;
        }
    }
    let meta = chat.info().await.unwrap().meta;
    assert_eq!(meta.model.as_deref(), Some("haiku"), "back to the model it had, as if the app had stayed open");
    assert!(meta.model_from.is_none(), "and nothing is left to go back to");
}

#[tokio::test]
async fn a_change_back_to_the_model_it_had_leaves_nothing_on_trial() {
    // A to B and back to A before any start: the next start that fails is not about a model change.
    let r = rig(&[r#"{"$wait":"user"}"#, r#"{"$exit":1}"#], "haiku").await;
    r.chat.set_model(Some("bad-model".into())).await.unwrap();
    r.chat.set_model(Some("haiku".into())).await.unwrap();
    assert!(r.meta().await.model_from.is_none());
    r.send_until_exited().await;
    assert!(!r.events().await.iter().any(|e| e.kind == "model" && e.data["reverted"] == true));
    assert_eq!(r.meta().await.model.as_deref(), Some("haiku"));
}

#[tokio::test]
async fn a_program_that_ends_because_it_has_no_record_of_the_conversation_does_not_take_the_model_change_with_it() {
    let r = rig(&[r#"{"$wait":"user"}"#, r#"{"$exit":1}"#], "haiku").await;
    // The program says on its error output why it ended (what the real one prints for a conversation it does not have).
    let wrapper = r.root.join("claude");
    std::fs::write(&wrapper, format!("#!/bin/sh\necho 'No conversation found with session ID x' >&2\nFAKE_SCENARIO='{}' FAKE_LOG='{}' exec '{}' \"$@\"\n", r.root.join("scenario.jsonl").display(), r.root.join("fake.log").display(), FAKE)).unwrap();
    r.chat.set_model(Some("opus".into())).await.unwrap();
    r.send_until_exited().await;
    assert_eq!(r.meta().await.model.as_deref(), Some("opus"), "the model was not what went wrong");
    assert!(!r.events().await.iter().any(|e| e.kind == "model" && e.data["reverted"] == true));
}

const REFUSED_FRAME: &str = r#"{"type":"assistant","error":"model_not_found","api_error_status":404,"is_api_error_message":true,"message":{"role":"assistant","content":[{"type":"text","text":"There's an issue with the selected model (bad-model)."}]}}"#;
const REFUSED: &str = r#"{"type":"result","subtype":"success","is_error":true,"api_error_status":404,"api_error_type":"not_found_error","terminal_reason":"api_error","result":"There's an issue with the selected model (bad-model)."}"#;
const WORKED: &str = r#"{"type":"result","subtype":"success","is_error":false}"#;

/// Sends a message and waits until the chat is idle (its turn is over).
async fn send_until_settled(r: &Rig) {
    let (_, mut rx) = r.chat.subscribe(0).await.unwrap();
    r.chat.send("go".into(), vec![]).await.unwrap();
    loop {
        let got = tokio::time::timeout(Duration::from_secs(8), rx.recv()).await.expect("an event in time").unwrap();
        if got.kind == "state" && got.data["state"] == "idle" {
            return;
        }
    }
}

#[tokio::test]
async fn a_model_the_program_answers_with_not_found_is_given_up_and_the_next_message_starts_again_with_the_old_one() {
    // The real program starts with a wrong name, says it in `init`, and ends the turn with a 404 result (measured).
    let r = rig(&[r#"{"$wait":"user"}"#, INIT, REFUSED_FRAME, REFUSED, r#"{"$sleep":20000}"#], "haiku").await;
    r.chat.set_model(Some("bad-model".into())).await.unwrap();
    send_until_settled(&r).await;
    assert_eq!(r.meta().await.model.as_deref(), Some("haiku"), "back to the model it had");
    assert!(r.meta().await.model_from.is_none());
    let events = r.events().await;
    assert!(events.iter().any(|e| e.kind == "model" && e.data["reverted"] == true));
    assert!(events.iter().any(|e| e.kind == "error" && e.data["message"].as_str().is_some_and(|m| m.contains("bad-model") && m.contains("haiku"))));
    assert_eq!(r.spawns().len(), 1);
    assert!(r.spawns()[0].contains("bad-model"));
    // Another message starts a new process, now without the refused name.
    send_until_settled(&r).await;
    assert_eq!(r.spawns().len(), 2);
    assert!(!r.spawns()[1].contains("bad-model"), "{:?}", r.spawns());
}

#[tokio::test]
async fn a_model_stays_and_nothing_is_left_on_trial_once_a_turn_has_worked() {
    let r = rig(&[r#"{"$wait":"user"}"#, INIT, WORKED, r#"{"$exit":0}"#], "haiku").await;
    r.chat.set_model(Some("opus".into())).await.unwrap();
    assert!(r.meta().await.model_from.is_some(), "on trial until a turn works");
    send_until_settled(&r).await;
    let meta = r.meta().await;
    assert_eq!(meta.model.as_deref(), Some("opus"));
    assert!(meta.model_from.is_none());
    assert!(!r.events().await.iter().any(|e| e.kind == "model" && e.data["reverted"] == true));
}

#[tokio::test]
async fn a_chat_made_with_an_unknown_model_has_nothing_to_go_back_to_and_keeps_it() {
    let r = rig(&[r#"{"$wait":"user"}"#, INIT, REFUSED, r#"{"$sleep":20000}"#], "bad-model").await;
    let (_, mut rx) = r.chat.subscribe(0).await.unwrap();
    r.chat.send("go".into(), vec![]).await.unwrap();
    loop {
        let got = tokio::time::timeout(Duration::from_secs(8), rx.recv()).await.expect("an event in time").unwrap();
        if got.kind == "state" && got.data["state"] == "idle" {
            break;
        }
    }
    assert_eq!(r.meta().await.model.as_deref(), Some("bad-model"));
    assert!(!r.events().await.iter().any(|e| e.kind == "model" && e.data["reverted"] == true));
}

#[tokio::test]
async fn a_404_that_does_not_say_the_model_is_unknown_leaves_the_choice_alone() {
    // The same result shape without the assistant frame that names the model: it could be any resource, so nothing is given up.
    let r = rig(&[r#"{"$wait":"user"}"#, INIT, REFUSED, r#"{"$sleep":20000}"#], "haiku").await;
    r.chat.set_model(Some("opus".into())).await.unwrap();
    send_until_settled(&r).await;
    assert_eq!(r.meta().await.model.as_deref(), Some("opus"));
    assert!(!r.events().await.iter().any(|e| e.kind == "model" && e.data["reverted"] == true));
    assert!(r.meta().await.model_from.is_some(), "still on trial: no turn has worked");
}

#[tokio::test]
async fn a_model_not_found_frame_of_a_sub_agent_is_not_the_chats_model_being_refused() {
    let sub = REFUSED_FRAME.replacen(r#"{"type":"assistant","#, r#"{"type":"assistant","parent_tool_use_id":"agent-1","#, 1);
    let r = rig(&[r#"{"$wait":"user"}"#, INIT, &sub, REFUSED, r#"{"$sleep":20000}"#], "haiku").await;
    r.chat.set_model(Some("opus".into())).await.unwrap();
    send_until_settled(&r).await;
    assert_eq!(r.meta().await.model.as_deref(), Some("opus"));
    assert!(!r.events().await.iter().any(|e| e.kind == "model" && e.data["reverted"] == true));
}
