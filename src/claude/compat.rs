//! Older `claude` programs: what to do when one does not know a launch option this app passes.
//!
//! Measured with the real program (npm `@anthropic-ai/claude-code`, `ANTHROPIC_BASE_URL` on a dead port): an option the program does not
//! know ends it before any `init` with `error: unknown option '--name'` on stderr (exit 1), and a value it does not accept ends it the
//! same way with `error: option '--permission-mode <mode>' argument 'auto' is invalid. Allowed choices are ...`. `--help` is no way to
//! find out (it hides options such as `--permission-prompt-tool`), so the refusal itself is the signal.
//!
//! | option                         | unknown before |
//! |--------------------------------|----------------|
//! | `--plugin-dir`                 | 2.0.50         |
//! | `--append-system-prompt-file`  | 2.0.50         |
//! | `--effort`, `--debug-file`     | 2.1.50         |
//! | `--name`                       | 2.1.100        |
//! | `--permission-mode auto`       | 2.1.100        |
//!
//! Only options that add something on top of a working chat may be left out ([`Optional`]); a chat that cannot have one starts without it
//! and says what it lacks. Everything that carries a guarantee (`--settings` with the guard hook and the pinned address,
//! `--setting-sources`, `--permission-mode`, `--mcp-config`, `--agents`, `--model`, `--resume`) is never left out: a program that refuses
//! one of those makes the chat stop with a plain message, because starting without it would be a silent downgrade.
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use super::process::SpawnOpts;

/// A launch option this app may leave out when the program does not have it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Optional {
    Name,
    Effort,
    DebugFile,
    SystemFile,
    PluginDir,
}

impl Optional {
    pub const ALL: [Optional; 5] = [Optional::Name, Optional::Effort, Optional::DebugFile, Optional::SystemFile, Optional::PluginDir];

    pub fn flag(self) -> &'static str {
        match self {
            Optional::Name => "--name",
            Optional::Effort => "--effort",
            Optional::DebugFile => "--debug-file",
            Optional::SystemFile => "--append-system-prompt-file",
            Optional::PluginDir => "--plugin-dir",
        }
    }

    pub fn from_flag(flag: &str) -> Option<Optional> {
        Optional::ALL.into_iter().find(|o| o.flag() == flag)
    }

    /// What the chat does without it, for the person.
    pub fn loses(self) -> &'static str {
        match self {
            Optional::Name => "the chat's name is not given to Claude Code (its own session list shows no name)",
            Optional::Effort => "the lead's effort setting is not applied",
            Optional::DebugFile => "no Claude Code debug log is written",
            Optional::SystemFile => "the notes that would be added to the system prompt are not given to this chat",
            Optional::PluginDir => "the skills of this app are not loaded in this chat",
        }
    }
}

/// What the program's stderr says about an option it would not take.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    /// `error: unknown option '--x'`.
    Unknown(String),
    /// `error: option '--x <v>' argument 'y' is invalid.`
    BadValue { flag: String, value: String },
}

impl Refusal {
    pub fn flag(&self) -> &str {
        match self {
            Refusal::Unknown(flag) | Refusal::BadValue { flag, .. } => flag,
        }
    }

    /// The value that was refused (an unknown option has none: the option as a whole is).
    fn value(&self) -> Option<&str> {
        match self {
            Refusal::Unknown(_) => None,
            Refusal::BadValue { value, .. } => Some(value),
        }
    }
}

fn clean_flag(text: &str) -> Option<String> {
    (text.len() > 2 && text.len() <= 40 && text.starts_with("--") && text[2..].chars().all(|c| c.is_ascii_lowercase() || c == '-')).then(|| text.to_owned())
}

fn clean_value(text: &str) -> Option<String> {
    (!text.is_empty() && text.len() <= 64 && text.chars().all(|c| c.is_ascii_graphic())).then(|| text.to_owned())
}

/// The refusal the program's stderr holds, if it holds one (the first, as the program reports one at a time). The text only ever selects
/// from this app's own table of options (see [`Optional::from_flag`]); it is never put into an argument list.
pub fn refusal(stderr: &str) -> Option<Refusal> {
    for line in stderr.lines() {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix("error: unknown option '") {
            if let Some(flag) = rest.split('\'').next().and_then(clean_flag) {
                return Some(Refusal::Unknown(flag));
            }
        }
        if let Some(rest) = line.strip_prefix("error: option '") {
            let flag = rest.split(|c: char| c == '\'' || c == ' ').next().and_then(clean_flag);
            let value = line.split_once("' argument '").and_then(|(_, tail)| tail.split('\'').next()).and_then(clean_value);
            if let (Some(flag), Some(value)) = (flag, value) {
                if line.contains("is invalid") {
                    return Some(Refusal::BadValue { flag, value });
                }
            }
        }
    }
    None
}

/// The option the refusal is about, when it is one this app may leave out.
pub fn optional(refusal: &Refusal) -> Option<Optional> {
    Optional::from_flag(refusal.flag())
}

/// What one program (a path or a container image) was seen to refuse: the option, and the value when only that value was refused.
#[derive(Debug, Clone, Default, PartialEq)]
struct Refused {
    /// The program's version at the time (None until an `init` said it).
    version: Option<String>,
    flags: Vec<(Optional, Option<String>)>,
}

static REFUSED: OnceLock<Mutex<HashMap<String, Refused>>> = OnceLock::new();

/// Remembers, for the rest of this run, that this program does not take `refusal`'s option. False when it was known already.
pub fn remember(key: &str, refusal: &Refusal, version: Option<String>) -> bool {
    let Some(which) = optional(refusal) else { return false };
    let entry = (which, refusal.value().map(str::to_owned));
    let Ok(mut map) = REFUSED.get_or_init(Default::default).lock() else { return false };
    let known = map.entry(key.to_owned()).or_default();
    if known.flags.contains(&entry) {
        return false;
    }
    known.version = known.version.clone().or(version);
    known.flags.push(entry);
    true
}

/// What this program was seen to refuse.
pub fn refused(key: &str) -> Vec<(Optional, Option<String>)> {
    REFUSED.get_or_init(Default::default).lock().ok().and_then(|map| map.get(key).map(|r| r.flags.clone())).unwrap_or_default()
}

/// The program just said its version in an `init`: a program that was updated (another version than the one that refused) may take the
/// options now, so what was remembered is forgotten; a refusal made before any version was known takes this one as its own.
pub fn seen_version(key: &str, version: &str) {
    let Ok(mut map) = REFUSED.get_or_init(Default::default).lock() else { return };
    let Some(known) = map.get_mut(key) else { return };
    match known.version.as_deref() {
        None => known.version = Some(version.to_owned()),
        Some(then) if then != version => {
            map.remove(key);
        }
        Some(_) => {}
    }
}

/// Leaves out of `opts` what the program refused; returns the options that were really set and are now left out.
pub fn apply(refused: &[(Optional, Option<String>)], opts: &mut SpawnOpts) -> Vec<Optional> {
    let mut left_out = Vec::new();
    for (which, value) in refused {
        let (set, current): (bool, Option<String>) = match which {
            Optional::Name => (opts.name.as_ref().is_some_and(|n| !n.is_empty()), opts.name.clone()),
            Optional::Effort => (opts.effort.is_some(), opts.effort.clone()),
            Optional::DebugFile => (opts.debug_file.is_some(), opts.debug_file.as_ref().map(|p| p.display().to_string())),
            Optional::SystemFile => (opts.system_file.is_some(), opts.system_file.as_ref().map(|p| p.display().to_string())),
            Optional::PluginDir => (opts.plugin_dir.is_some(), opts.plugin_dir.as_ref().map(|p| p.display().to_string())),
        };
        if !set || value.as_ref().is_some_and(|v| Some(v) != current.as_ref()) {
            continue;
        }
        match which {
            Optional::Name => opts.name = None,
            Optional::Effort => opts.effort = None,
            Optional::DebugFile => opts.debug_file = None,
            Optional::SystemFile => opts.system_file = None,
            Optional::PluginDir => opts.plugin_dir = None,
        }
        if !left_out.contains(which) {
            left_out.push(*which);
        }
    }
    left_out
}

/// The sentence told when a program does not take an option that must not be left out.
pub fn required_message(refusal: &Refusal, version: Option<&str>) -> String {
    let program = version.map_or_else(|| "This Claude Code".to_owned(), |v| format!("Claude Code {v}"));
    match refusal {
        Refusal::Unknown(flag) => format!("{program} does not have the option {flag}, which this chat needs; update Claude Code."),
        Refusal::BadValue { flag, value } => format!("{program} does not accept {value} for {flag}; update Claude Code or make a chat with another setting."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_messages_the_real_program_printed_are_read() {
        assert_eq!(refusal("error: unknown option '--name'\n"), Some(Refusal::Unknown("--name".into())));
        assert_eq!(refusal("warning: x\nerror: unknown option '--effort'\n(Did you mean --effort-level?)\n"), Some(Refusal::Unknown("--effort".into())));
        let bad = "error: option '--permission-mode <mode>' argument 'auto' is invalid. Allowed choices are acceptEdits, bypassPermissions, default, plan.\n";
        assert_eq!(refusal(bad), Some(Refusal::BadValue { flag: "--permission-mode".into(), value: "auto".into() }));
    }

    #[test]
    fn noise_and_odd_names_are_not_a_refusal() {
        for text in ["", "could not connect", "error: unknown option ''", "error: unknown option '--Name'", "error: unknown option 'x'", "error: unknown option '--a b'", "error: option '--x <v>' is missing", "error: option '--x <v>' argument '' is invalid."] {
            assert_eq!(refusal(text), None, "{text}");
        }
        assert_eq!(refusal(&format!("error: unknown option '--{}'", "a".repeat(50))), None);
    }

    #[test]
    fn only_the_five_options_that_add_something_may_be_left_out() {
        let all = ["--name", "--effort", "--debug-file", "--append-system-prompt-file", "--plugin-dir"];
        assert_eq!(Optional::ALL.map(Optional::flag), all);
        for flag in ["--settings", "--setting-sources", "--permission-mode", "--mcp-config", "--agents", "--model", "--resume", "--permission-prompt-tool", "--verbose"] {
            assert_eq!(Optional::from_flag(flag), None, "{flag} carries a guarantee or is needed");
        }
        assert_eq!(optional(&Refusal::Unknown("--name".into())), Some(Optional::Name));
        assert_eq!(optional(&Refusal::Unknown("--settings".into())), None);
    }

    fn opts() -> SpawnOpts {
        SpawnOpts { bin: "claude".into(), cwd: ".".into(), model: None, resume: None, mcp_config: None, system_file: Some("/d/x.mem.txt".into()), plugin_dir: Some("/d/x.skills".into()), env: Default::default(), pinned_url: None, container: None, permission_mode: Default::default(), name: Some("my chat".into()), plugins_off: false, guard_hook: None, stop_hook: None, debug_file: None, agents: None, effort: Some("high".into()), user_settings_only: false }
    }

    #[test]
    fn what_a_program_refused_is_left_out_and_only_what_was_set_is_reported() {
        let mut o = opts();
        let left = apply(&[(Optional::Name, None), (Optional::DebugFile, None), (Optional::Effort, None)], &mut o);
        assert_eq!(left, vec![Optional::Name, Optional::Effort], "the debug file was not set, so nothing is lost");
        assert!(o.name.is_none() && o.effort.is_none() && o.debug_file.is_none());
        let args = crate::claude::process::args(&o);
        assert!(!args.iter().any(|a| a == "--name" || a == "--effort"), "{args:?}");
        assert!(args.iter().any(|a| a == "--plugin-dir"), "the rest stays");
    }

    #[test]
    fn a_refused_value_leaves_out_that_value_only() {
        let mut o = opts();
        assert!(apply(&[(Optional::Effort, Some("xhigh".into()))], &mut o).is_empty());
        assert_eq!(o.effort.as_deref(), Some("high"));
        assert_eq!(apply(&[(Optional::Effort, Some("high".into()))], &mut o), vec![Optional::Effort]);
    }

    #[test]
    fn a_refusal_is_remembered_once_and_forgotten_when_the_program_changes() {
        let key = "test-program-a";
        let name = Refusal::Unknown("--name".into());
        assert!(remember(key, &name, None));
        assert!(!remember(key, &name, None), "already known");
        assert!(!remember(key, &Refusal::Unknown("--settings".into()), None), "not one that may be left out");
        assert_eq!(refused(key), vec![(Optional::Name, None)]);
        seen_version(key, "2.1.0");
        assert_eq!(refused(key).len(), 1, "the first version seen becomes the refusal's own");
        seen_version(key, "2.1.0");
        assert_eq!(refused(key).len(), 1);
        seen_version(key, "2.1.200");
        assert!(refused(key).is_empty(), "an updated program is asked again");
    }

    #[test]
    fn the_messages_for_a_program_that_cannot_be_helped() {
        let text = required_message(&Refusal::BadValue { flag: "--permission-mode".into(), value: "auto".into() }, Some("2.1.0"));
        assert_eq!(text, "Claude Code 2.1.0 does not accept auto for --permission-mode; update Claude Code or make a chat with another setting.");
        assert!(required_message(&Refusal::Unknown("--agents".into()), None).starts_with("This Claude Code does not have the option --agents"));
    }

    #[test]
    fn every_option_the_app_passes_is_classified() {
        // A new option must be decided on: either it may be left out (added to `Optional`) or it is listed here as one that must not be.
        const NEEDED: [&str; 13] = ["-p", "--input-format", "--output-format", "--verbose", "--include-partial-messages", "--permission-prompt-tool", "--permission-mode", "--model", "--resume", "--mcp-config", "--agents", "--setting-sources", "--settings"];
        let mut o = opts();
        o.model = Some("haiku".into());
        o.resume = Some("abc".into());
        o.mcp_config = Some("/d/x.mcp.json".into());
        o.debug_file = Some("/d/x.debug".into());
        o.agents = Some("{}".into());
        o.pinned_url = Some("http://x".into());
        o.permission_mode = crate::claude::perm::PermMode::parse("acceptEdits").unwrap_or_default();
        o.plugins_off = true;
        for arg in crate::claude::process::args(&o).iter().filter(|a| a.starts_with('-')) {
            assert!(Optional::from_flag(arg).is_some() || NEEDED.contains(&arg.as_str()), "{arg} is not classified in claude::compat");
        }
    }
}
