//! The version the `claude` program says it is, kept per program (a path, or a container image) for the rest of this run: from the
//! `claude_code_version` of an `init` event, and, for a program the app has not yet heard from in this run, from `claude --version` (the
//! program answers it by itself: no model call, no network). It is only used to write the program's own User-Agent back (see
//! `env::with_user_agent`): without it the first provider chat after the app was started had no app name in its User-Agent.
use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use super::container::Spec;

static KNOWN: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();
/// Programs that were asked and gave no usable answer: not asked again in this run.
static ASKED: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();

/// A version that is safe to put into a header line: 1 to 32 characters of letters, digits, `.`, `+` and `-`, and nothing else (no space,
/// no line break, no `{}` or `:`), so a program cannot make the line say anything but a version.
pub fn clean(text: &str) -> Option<String> {
    let text = text.trim();
    (!text.is_empty() && text.len() <= 32 && text.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '+' | '-'))).then(|| text.to_owned())
}

/// The version an `init` event reports, if it is a clean one.
pub fn from_init(raw: &serde_json::Value) -> Option<String> {
    raw["claude_code_version"].as_str().and_then(clean)
}

/// Which program a chat runs: the container's image (its own program, inside it), or the host's `claude` path.
pub fn key(bin: &str, container: Option<&Spec>) -> String {
    match container {
        Some(spec) => format!("container:{}", spec.runtime.image),
        None => bin.to_owned(),
    }
}

pub fn remember(key: &str, version: String) {
    if let Ok(mut map) = KNOWN.get_or_init(Default::default).lock() {
        map.insert(key.to_owned(), version);
    }
}

pub fn known(key: &str) -> Option<String> {
    KNOWN.get_or_init(Default::default).lock().ok()?.get(key).cloned()
}

/// The version out of what `claude --version` printed (`2.1.334 (Claude Code)`): its first word, when that is a clean version that starts
/// with a digit.
pub fn from_output(text: &str) -> Option<String> {
    text.split_whitespace().next().filter(|w| w.starts_with(|c: char| c.is_ascii_digit())).and_then(clean)
}

/// Runs `program --version` and reads its answer; None when it cannot be started, does not answer within `wait`, or says something else.
/// Nothing but the one argument is passed, and the answer is read only up to a few hundred bytes.
pub fn ask(program: &str, wait: Duration) -> Option<String> {
    use std::io::Read;
    let mut command = std::process::Command::new(program);
    command.arg("--version").stdin(std::process::Stdio::null()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null());
    crate::proc_group::no_window_std(&mut command);
    let mut child = command.spawn().ok()?;
    let deadline = Instant::now() + wait;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(20)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
    let mut text = String::new();
    child.stdout.take()?.take(512).read_to_string(&mut text).ok()?;
    from_output(&text)
}

/// The version of a program: the one known from this run, else (once per program, when `may_ask`) the program's own answer to `--version`,
/// which is then remembered. A container's program is not asked here (it would be a container run): `may_ask` is false for it.
pub fn known_or_ask(key: &str, program: &str, may_ask: bool) -> Option<String> {
    if let Some(version) = known(key) {
        return Some(version);
    }
    let asked = ASKED.get_or_init(Default::default);
    if !may_ask || asked.lock().map_or(true, |set| set.contains(key)) {
        return None;
    }
    let version = ask(program, Duration::from_secs(5));
    match &version {
        Some(version) => remember(key, version.clone()),
        None => {
            if let Ok(mut set) = asked.lock() {
                set.insert(key.to_owned());
            }
        }
    }
    version
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_a_plain_version_is_taken() {
        for good in ["2.1.326", "2.1.326-beta+3", " 2.1.326\n"] {
            assert!(clean(good).is_some(), "{good:?}");
        }
        assert_eq!(clean(" 2.1.326\n").as_deref(), Some("2.1.326"));
        for bad in ["", "   ", "2.1.326\r\nX-Evil: 1", "2.1.326 (x)", "{key}", "1:2", "２.１", &"1".repeat(33)] {
            assert!(clean(bad).is_none(), "{bad:?}");
        }
        assert!(clean(env!("CARGO_PKG_VERSION")).is_some());
    }

    #[test]
    fn the_version_is_read_from_the_init_event() {
        assert_eq!(from_init(&json!({"claude_code_version": "2.1.326"})).as_deref(), Some("2.1.326"));
        assert_eq!(from_init(&json!({"type": "system"})), None);
        assert_eq!(from_init(&json!({"claude_code_version": 2})), None);
        assert_eq!(from_init(&json!({"claude_code_version": "1\r\nHost: x"})), None);
    }

    #[test]
    fn a_version_is_kept_for_its_own_program_only() {
        remember("/cli-version-test/claude", "9.9.9".into());
        assert_eq!(known("/cli-version-test/claude").as_deref(), Some("9.9.9"));
        assert_eq!(known("container:cli-version-test-image"), None);
        assert_eq!(key("/cli-version-test/claude", None), "/cli-version-test/claude");
    }

    #[test]
    fn the_version_is_the_first_word_of_the_answer_and_only_when_it_is_one() {
        assert_eq!(from_output("2.1.334 (Claude Code)\n").as_deref(), Some("2.1.334"));
        for bad in ["", "Claude Code 2.1.334", "v2.1.334", "2.1.334\r\nX: y 1", "usage: claude [options]"] {
            // "2.1.334\r\nX: y 1" has a clean first word; the rest is not read
            if bad.starts_with("2.1.334") {
                assert_eq!(from_output(bad).as_deref(), Some("2.1.334"));
            } else {
                assert_eq!(from_output(bad), None, "{bad:?}");
            }
        }
    }

    #[cfg(unix)]
    fn script(dir: &std::path::Path, name: &str, body: &str) -> String {
        use std::os::unix::fs::PermissionsExt;
        let path = dir.join(name);
        std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path.display().to_string()
    }

    #[cfg(unix)]
    #[test]
    fn a_program_is_asked_once_and_its_answer_remembered_and_a_silent_one_is_not_asked_again() {
        let dir = tempfile::tempdir().unwrap();
        let counter = dir.path().join("asked");
        let good = script(dir.path(), "good", &format!("echo run >> '{}'\necho '9.8.7 (Claude Code)'", counter.display()));
        assert_eq!(known_or_ask("test-good", &good, true).as_deref(), Some("9.8.7"));
        assert_eq!(known_or_ask("test-good", &good, true).as_deref(), Some("9.8.7"));
        assert_eq!(std::fs::read_to_string(&counter).unwrap().lines().count(), 1, "asked once");
        let quiet = script(dir.path(), "quiet", &format!("echo run >> '{}.q'\necho 'not a version'", counter.display()));
        assert_eq!(known_or_ask("test-quiet", &quiet, true), None);
        assert_eq!(known_or_ask("test-quiet", &quiet, true), None);
        assert_eq!(std::fs::read_to_string(format!("{}.q", counter.display())).unwrap().lines().count(), 1, "not asked again");
        assert_eq!(known_or_ask("test-never", &good, false), None, "a container's program is not asked");
    }

    #[cfg(unix)]
    #[test]
    fn a_program_that_does_not_answer_in_time_is_ended_and_gives_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let slow = script(dir.path(), "slow", "sleep 30");
        let started = Instant::now();
        assert_eq!(ask(&slow, Duration::from_millis(300)), None);
        assert!(started.elapsed() < Duration::from_secs(5));
        assert_eq!(ask("/definitely/not/a/program", Duration::from_millis(300)), None);
    }
}
