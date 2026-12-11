//! A `claude` program older than an option this app passes (measured: it prints `error: unknown option '--name'` and ends before any
//! `init`) still gets the chat: an option that may be left out is left out, the person is told once, and the message is not lost. One that
//! must not be left out stops the chat with a plain message and no start loop.
use std::time::Duration;

use tenrec::server::{start, Config};
use tenrec::session::Envelope;

const FAKE: &str = env!("CARGO_BIN_EXE_fake-claude");
const ID: &str = "748aa02c-6299-4224-8d60-1131a940bf14";

async fn until_state(rx: &mut tokio::sync::broadcast::Receiver<Envelope>, wanted: &str) {
    loop {
        let got = tokio::time::timeout(Duration::from_secs(8), rx.recv()).await.unwrap_or_else(|_| panic!("timed out waiting for {wanted}")).unwrap();
        if got.kind == "state" && got.data["state"] == wanted {
            return;
        }
    }
}

struct Rig {
    root: std::path::PathBuf,
    project: std::path::PathBuf,
    wrapper: std::path::PathBuf,
    _dir: tempfile::TempDir,
}

impl Rig {
    /// A program that ends before its init with `refusal` on stderr whenever the flag file `reject` exists and its arguments hold `when`.
    fn new(when: &str, refusal: &str) -> Rig {
        let check = format!("case \" $* \" in *\"{when}\"*) echo \"{refusal}\" >&2; exit 1;; esac;");
        Rig::with_checks(&check)
    }

    /// A program that does not know each of `flags`: it names the first of them that is in its arguments, as the real one does.
    fn without(flags: &[&str]) -> Rig {
        let checks: String = flags.iter().map(|f| format!("case \" $* \" in *\" {f} \"*) echo \"error: unknown option '{f}'\" >&2; exit 1;; esac;")).collect();
        Rig::with_checks(&checks)
    }

    fn with_checks(checks: &str) -> Rig {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let init = format!("{{\"type\":\"system\",\"subtype\":\"init\",\"session_id\":\"{ID}\",\"cwd\":\"/p\",\"model\":\"haiku\"}}");
        let done = r#"{"type":"result","subtype":"success","is_error":false}"#;
        std::fs::write(root.join("scenario.jsonl"), format!("{{\"$wait\":\"user\"}}\n{init}\n{done}\n{{\"$wait\":\"user\"}}\n")).unwrap();
        let wrapper = root.join("claude");
        std::fs::write(
            &wrapper,
            format!(
                "#!/bin/sh\necho \"START $*\" >> '{wrap}'\nif [ -e '{reject}' ]; then {checks} fi\nFAKE_SCENARIO='{scenario}' FAKE_LOG='{log}' exec '{fake}' \"$@\"\n",
                wrap = root.join("wrap.log").display(),
                reject = root.join("reject").display(),
                checks = checks,
                scenario = root.join("scenario.jsonl").display(),
                log = root.join("fake.log").display(),
                fake = FAKE
            ),
        )
        .unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&wrapper, std::fs::Permissions::from_mode(0o755)).unwrap();
        let project = root.join("p");
        std::fs::create_dir_all(&project).unwrap();
        Rig { root, project, wrapper, _dir: dir }
    }

    fn config(&self) -> Config {
        Config { port: 0, data_dir: self.root.join("data"), bin: Some(self.wrapper.display().to_string()), mcp_bin: None, extract: Default::default(), propose: Default::default(), sched: Default::default() }
    }

    fn reject_from_now(&self) {
        std::fs::write(self.root.join("reject"), "").unwrap();
    }

    async fn until_starts(&self, n: usize) {
        for _ in 0..200 {
            if self.starts().len() >= n {
                return;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        panic!("fewer than {n} starts: {:?}", self.starts());
    }

    fn starts(&self) -> Vec<String> {
        std::fs::read_to_string(self.root.join("wrap.log")).unwrap_or_default().lines().map(str::to_owned).collect()
    }
}

const NAME_REFUSED: &str = "error: unknown option '--name'";

#[tokio::test]
async fn a_program_without_name_gets_the_first_message_after_one_failed_start() {
    let rig = Rig::new(" --name ", NAME_REFUSED);
    // A chat that has a name (it will start with `--name`) and no running program: made, named, and the app started again.
    let sid = {
        let server = start(rig.config()).await.unwrap();
        let chat = server.registry.create_in(rig.project.to_str().unwrap(), None, None, false, None).unwrap();
        chat.rename("My name".into()).await.unwrap();
        // Naming starts the program at once: its start is waited for, so it is not counted with the later ones.
        rig.until_starts(1).await;
        let sid = chat.sid.clone();
        chat.stop();
        drop(server);
        sid
    };
    let before = rig.starts().len();
    rig.reject_from_now();
    let server = start(rig.config()).await.unwrap();
    let chat = server.registry.get(&sid).unwrap();
    let (_, mut rx) = chat.subscribe(0).await.unwrap();
    // The named chat's program starts when the app does: a message that comes while that one is ending for its refusal is told to try again.
    let mut tries = 0;
    while let Err(why) = chat.send("hello".into(), vec![]).await {
        tries += 1;
        assert!(why.contains("process is gone") && tries < 20, "{why}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    // The chat is idle before the message too, so an idle state proves nothing: wait for the second program's answer.
    loop {
        let got = tokio::time::timeout(Duration::from_secs(8), rx.recv()).await.expect("the second program answers").unwrap();
        if got.kind == "claude" && got.data["type"] == "result" {
            break;
        }
    }

    let starts: Vec<String> = rig.starts().split_off(before);
    assert_eq!(starts.len(), 2, "one start that was refused and one without the option: {starts:?}");
    assert!(starts[0].contains("--name My name"), "{starts:?}");
    assert!(!starts[1].contains("--name"), "the second start leaves it out: {starts:?}");
    let (log, _rx) = chat.subscribe(0).await.unwrap();
    let said: Vec<_> = log.iter().filter(|e| e.kind == "error" && e.data["compat"] == "--name").collect();
    assert_eq!(said.len(), 1, "the person is told once");
    assert!(said[0].data["message"].as_str().unwrap().contains("--name"), "{:?}", said[0].data);
    assert_eq!(log.iter().filter(|e| e.kind == "user" && e.data["text"] == "hello").count(), 1, "the message is shown once");
    assert!(!log.iter().any(|e| e.kind == "model"), "a refused option is not blamed on the model");
    assert!(log.iter().any(|e| e.kind == "claude" && e.data["type"] == "result"), "the second program answered the message");
}

#[tokio::test]
async fn a_second_start_leaves_out_what_is_known_and_does_not_tell_again() {
    let rig = Rig::new(" --name ", NAME_REFUSED);
    rig.reject_from_now();
    let server = start(rig.config()).await.unwrap();
    let chat = server.registry.create_in(rig.project.to_str().unwrap(), None, None, false, None).unwrap();
    let (_, mut rx) = chat.subscribe(0).await.unwrap();
    // Naming the chat starts its program at once (warm): that start is refused and the chat goes on without the option, idle, not ended.
    chat.rename("Named".into()).await.unwrap();
    rig.until_starts(2).await;
    let starts = rig.starts();
    assert_eq!(starts.len(), 2, "{starts:?}");
    assert!(starts[0].contains("--name Named") && !starts[1].contains("--name"), "{starts:?}");
    chat.send("hello".into(), vec![]).await.unwrap();
    // The idle states that came before (the chat was idle all along) are passed over: the answer is what is waited for.
    loop {
        let got = tokio::time::timeout(Duration::from_secs(8), rx.recv()).await.expect("the warm program answers").unwrap();
        if got.kind == "claude" && got.data["type"] == "result" {
            break;
        }
    }
    assert_eq!(rig.starts().len(), 2, "the warm program took the message");
    let (log, _rx) = chat.subscribe(0).await.unwrap();
    assert!(!log.iter().any(|e| e.kind == "state" && e.data["state"] == "exited"), "the chat never showed as ended");
    assert_eq!(log.iter().filter(|e| e.kind == "error" && e.data["compat"] == "--name").count(), 1);
}

#[tokio::test]
async fn an_option_that_must_not_be_left_out_stops_the_chat_with_a_plain_message_and_no_loop() {
    let rig = Rig::new("--permission-mode", "error: option '--permission-mode <mode>' argument 'acceptEdits' is invalid. Allowed choices are default, plan.");
    rig.reject_from_now();
    let server = start(rig.config()).await.unwrap();
    let chat = server.registry.create_in_mode(rig.project.to_str().unwrap(), None, None, false, None, "acceptEdits".parse_mode()).unwrap();
    let (_, mut rx) = chat.subscribe(0).await.unwrap();
    chat.send("hello".into(), vec![]).await.unwrap();
    until_state(&mut rx, "exited").await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(rig.starts().len(), 1, "no second start");
    let (log, _rx) = chat.subscribe(0).await.unwrap();
    let said: Vec<_> = log.iter().filter(|e| e.kind == "error" && e.data["compat"] == "--permission-mode").collect();
    assert_eq!(said.len(), 1);
    let message = said[0].data["message"].as_str().unwrap();
    assert!(message.contains("acceptEdits") && message.contains("update Claude Code"), "{message}");
}

trait ParseMode {
    fn parse_mode(&self) -> tenrec::claude::perm::PermMode;
}

impl ParseMode for str {
    fn parse_mode(&self) -> tenrec::claude::perm::PermMode {
        tenrec::claude::perm::PermMode::parse(self).unwrap()
    }
}

#[tokio::test]
async fn a_program_that_lacks_two_options_is_started_twice_over_and_still_gets_the_message_once() {
    // `--name` comes first in the arguments and `--debug-file` later: the program reports one at a time, so the second start is refused too,
    // maybe before the first line reaches it.
    let rig = Rig::without(&["--name", "--debug-file"]);
    rig.reject_from_now();
    let server = start(rig.config()).await.unwrap();
    server.registry.settings().update(|s| s.debug_api = true);
    let chat = server.registry.create_in(rig.project.to_str().unwrap(), None, None, false, None).unwrap();
    let (_, mut rx) = chat.subscribe(0).await.unwrap();
    chat.rename("Named".into()).await.unwrap();
    rig.until_starts(3).await;
    chat.send("hello".into(), vec![]).await.unwrap();
    loop {
        let got = tokio::time::timeout(Duration::from_secs(8), rx.recv()).await.expect("the chat answers").unwrap();
        if got.kind == "claude" && got.data["type"] == "result" {
            break;
        }
    }
    let starts = rig.starts();
    assert_eq!(starts.len(), 3, "{starts:?}");
    assert!(starts[0].contains("--name") && starts[0].contains("--debug-file"), "{starts:?}");
    assert!(!starts[1].contains("--name") && starts[1].contains("--debug-file"), "{starts:?}");
    assert!(!starts[2].contains("--name") && !starts[2].contains("--debug-file"), "{starts:?}");
    let (log, _rx) = chat.subscribe(0).await.unwrap();
    for flag in ["--name", "--debug-file"] {
        assert_eq!(log.iter().filter(|e| e.kind == "error" && e.data["compat"] == flag).count(), 1, "{flag} is told once");
    }
    assert!(!log.iter().any(|e| e.kind == "state" && e.data["state"] == "exited"));
}

#[tokio::test]
async fn the_first_message_survives_two_refusals_in_a_row() {
    let rig = Rig::without(&["--name", "--debug-file"]);
    let sid = {
        let server = start(rig.config()).await.unwrap();
        let chat = server.registry.create_in(rig.project.to_str().unwrap(), None, None, false, None).unwrap();
        chat.rename("Named".into()).await.unwrap();
        rig.until_starts(1).await;
        let sid = chat.sid.clone();
        chat.stop();
        drop(server);
        sid
    };
    rig.reject_from_now();
    let server = start(rig.config()).await.unwrap();
    server.registry.settings().update(|s| s.debug_api = true);
    let chat = server.registry.get(&sid).unwrap();
    let (_, mut rx) = chat.subscribe(0).await.unwrap();
    // The named chat's program is started at once when the app starts; a message that arrives while that one is ending for its refusal is
    // told "the claude process is gone; try again" (as before this was added), and the same message sent again is taken.
    let mut tries = 0;
    while let Err(why) = chat.send("hello".into(), vec![]).await {
        tries += 1;
        assert!(why.contains("process is gone") && tries < 20, "{why}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    loop {
        let got = tokio::time::timeout(Duration::from_secs(8), rx.recv()).await.expect("the message is answered after two refusals").unwrap();
        if got.kind == "claude" && got.data["type"] == "result" {
            break;
        }
    }
    let (log, _rx) = chat.subscribe(0).await.unwrap();
    assert_eq!(log.iter().filter(|e| e.kind == "user" && e.data["text"] == "hello").count(), 1);
    assert!(!log.iter().any(|e| e.kind == "state" && e.data["state"] == "exited"));
}

#[tokio::test]
async fn a_program_that_keeps_refusing_what_was_left_out_ends_the_chat_with_a_message_and_no_loop() {
    // It names `--name` on every start, also on the one that no longer has it.
    let rig = Rig::new(" -p ", NAME_REFUSED);
    rig.reject_from_now();
    let server = start(rig.config()).await.unwrap();
    let chat = server.registry.create_in(rig.project.to_str().unwrap(), None, None, false, None).unwrap();
    let (_, mut rx) = chat.subscribe(0).await.unwrap();
    chat.rename("Named".into()).await.unwrap();
    until_state(&mut rx, "exited").await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(rig.starts().len(), 2, "one more start that left the option out, and no third");
    let (log, _rx) = chat.subscribe(0).await.unwrap();
    assert!(log.iter().any(|e| e.kind == "error" && e.data["compat"] == "--name" && e.data["message"].as_str().is_some_and(|m| m.contains("still ended"))), "the person is told");
}
