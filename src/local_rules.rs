//! The permission rules a project folder carries, and removing an allow rule that "Always allow in this project" made Claude Code write.
//! Only an entry of `permissions.allow` in `.claude/settings.local.json` is ever removed: nothing is added, ask and deny rules are
//! only shown, and a file that is not what the person was shown is left alone. The limits are the project check's (no links followed,
//! 256 KiB).
use std::io::Write;
use std::path::Path;

use serde_json::Value;

use crate::project_check::{allow_risk, open_checked, Raw};

pub const LOCAL: &str = ".claude/settings.local.json";
pub const SHARED: &str = ".claude/settings.json";
const BOM: &[u8] = b"\xEF\xBB\xBF";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Deny,
    Ask,
    Allow,
}

impl Kind {
    const ALL: [Kind; 3] = [Kind::Deny, Kind::Ask, Kind::Allow];

    pub fn name(self) -> &'static str {
        match self {
            Kind::Deny => "deny",
            Kind::Ask => "ask",
            Kind::Allow => "allow",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rule {
    pub kind: Kind,
    /// Its place in its own list.
    pub index: usize,
    /// None: the entry is not a text.
    pub text: Option<String>,
    /// The project check's name for a rule that widens a lot.
    pub risk: Option<&'static str>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    Link,
    TooBig,
    NotJson,
    NotList,
    Changed,
    Gone,
    Write,
}

impl Refusal {
    /// The sentence's name in `view::i18n`.
    pub fn key(self) -> &'static str {
        match self {
            Refusal::Link => "rules_err_link",
            Refusal::TooBig => "rules_err_big",
            Refusal::NotJson => "rules_err_json",
            Refusal::NotList => "rules_err_list",
            Refusal::Changed => "rules_err_changed",
            Refusal::Gone => "rules_err_gone",
            Refusal::Write => "rules_err_write",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listing {
    pub file: &'static str,
    pub rules: Vec<Rule>,
    /// The bytes the rules were read from (None: no file, or one that is not read).
    pub seen: Option<Vec<u8>>,
    pub problem: Option<Refusal>,
}

fn bytes_of(root: &Path, file: &str) -> Result<Option<Vec<u8>>, Refusal> {
    match open_checked(root, file) {
        Raw::Absent => Ok(None),
        Raw::Link(_) => Err(Refusal::Link),
        Raw::Big(_) => Err(Refusal::TooBig),
        Raw::Bytes(b) => Ok(Some(b)),
    }
}

fn parse(bytes: &[u8]) -> Result<Value, Refusal> {
    match serde_json::from_slice::<Value>(bytes.strip_prefix(BOM).unwrap_or(bytes)) {
        Ok(v) if v.is_object() => Ok(v),
        _ => Err(Refusal::NotJson),
    }
}

pub fn read(root: &Path, file: &'static str) -> Listing {
    let mut out = Listing { file, rules: Vec::new(), seen: None, problem: None };
    let parsed = bytes_of(root, file).and_then(|b| {
        out.seen = b;
        out.seen.as_deref().map(parse).transpose()
    });
    let value = match parsed {
        Ok(Some(v)) => v,
        Ok(None) => return out,
        Err(why) => {
            out.problem = Some(why);
            return out;
        }
    };
    let permissions = &value["permissions"];
    if !permissions.is_null() && !permissions.is_object() {
        out.problem = Some(Refusal::NotList);
    }
    for kind in Kind::ALL {
        match &permissions[kind.name()] {
            Value::Null => {}
            Value::Array(list) => out.rules.extend(list.iter().enumerate().map(|(index, entry)| {
                let text = entry.as_str().map(str::to_owned);
                let risk = text.as_deref().filter(|_| kind == Kind::Allow).and_then(allow_risk);
                Rule { kind, index, text, risk }
            })),
            _ => out.problem = Some(Refusal::NotList),
        }
    }
    out
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Removed {
    /// The rule was one the project check counts, so a remembered trust may no longer match.
    pub trust_may_change: bool,
}

/// Removes the `index`-th allow rule, which must still read `rule`, from the local settings file that still is `seen`.
pub fn remove_allow(root: &Path, seen: &[u8], index: usize, rule: &str) -> Result<Removed, Refusal> {
    remove_allow_with(root, seen, index, rule, || {})
}

fn unchanged(root: &Path, seen: &[u8]) -> Result<(), Refusal> {
    match bytes_of(root, LOCAL)? {
        None => Err(Refusal::Gone),
        Some(now) if now == seen => Ok(()),
        Some(_) => Err(Refusal::Changed),
    }
}

fn remove_allow_with(root: &Path, seen: &[u8], index: usize, rule: &str, before_rename: impl FnOnce()) -> Result<Removed, Refusal> {
    unchanged(root, seen)?;
    let mut value = parse(seen)?;
    let list = value.get_mut("permissions").and_then(|p| p.get_mut("allow")).and_then(Value::as_array_mut).ok_or(Refusal::NotList)?;
    if list.get(index).and_then(Value::as_str) != Some(rule) {
        return Err(Refusal::Changed);
    }
    list.remove(index);
    let folder = root.join(".claude");
    if !std::fs::symlink_metadata(&folder).is_ok_and(|m| m.is_dir()) {
        return Err(Refusal::Link);
    }
    let mut out = if seen.starts_with(BOM) { BOM.to_vec() } else { Vec::new() };
    out.extend(serde_json::to_vec_pretty(&value).map_err(|_| Refusal::Write)?);
    if seen.ends_with(b"\n") {
        out.push(b'\n');
    }
    // A name made only if it does not exist: a planted link of the same name is never written through.
    let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    let tmp = folder.join(format!(".settings.local.{:x}-{nonce:x}.tmp", std::process::id()));
    let target = root.join(LOCAL);
    let written = (|| {
        let mut f = std::fs::OpenOptions::new().write(true).create_new(true).open(&tmp).map_err(|_| Refusal::Write)?;
        // The file keeps the rights it had.
        let rights = std::fs::metadata(&target).map_err(|_| Refusal::Gone)?.permissions();
        f.set_permissions(rights).map_err(|_| Refusal::Write)?;
        f.write_all(&out).and_then(|()| f.sync_all()).map_err(|_| Refusal::Write)?;
        drop(f);
        before_rename();
        // Claude Code writes the same file: looked at once more, as late as can be.
        unchanged(root, seen)?;
        std::fs::rename(&tmp, &target).map_err(|_| Refusal::Write)
    })();
    if let Err(why) = written {
        let _ = std::fs::remove_file(&tmp);
        return Err(why);
    }
    Ok(Removed { trust_may_change: allow_risk(rule).is_some() })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn project(text: &str) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join(".claude")).unwrap();
        std::fs::write(dir.path().join(LOCAL), text).unwrap();
        dir
    }

    fn file(dir: &tempfile::TempDir) -> Vec<u8> {
        std::fs::read(dir.path().join(LOCAL)).unwrap()
    }

    fn only_the_file_is_there(dir: &tempfile::TempDir) -> bool {
        std::fs::read_dir(dir.path().join(".claude")).unwrap().count() == 1
    }

    #[test]
    fn removing_one_allow_rule_keeps_everything_else() {
        let before = json!({"env": {"A": "1"}, "hooks": {"Stop": []}, "unknown": [1, {"b": null}], "permissions": {"allow": ["Bash(ls)", 7, "Bash(ls)", "Read"], "ask": ["Edit"], "deny": ["Bash(rm *)"], "defaultMode": "plan"}});
        let dir = project(&format!("\u{feff}{before}\n"));
        let listing = read(dir.path(), LOCAL);
        assert_eq!(listing.rules.iter().map(|r| (r.kind, r.index)).collect::<Vec<_>>(), [(Kind::Deny, 0), (Kind::Ask, 0), (Kind::Allow, 0), (Kind::Allow, 1), (Kind::Allow, 2), (Kind::Allow, 3)]);
        assert_eq!(listing.rules[3].text, None);
        let done = remove_allow(dir.path(), listing.seen.as_deref().unwrap(), 2, "Bash(ls)").unwrap();
        assert!(!done.trust_may_change);
        let now = file(&dir);
        assert!(now.starts_with(BOM) && now.ends_with(b"\n"));
        let mut wanted = before;
        wanted["permissions"]["allow"] = json!(["Bash(ls)", 7, "Read"]);
        assert_eq!(parse(&now).unwrap(), wanted);
        assert!(only_the_file_is_there(&dir));
    }

    #[test]
    fn a_file_that_is_not_what_was_shown_is_left_alone() {
        let dir = project(r#"{"permissions":{"allow":["a"],"deny":["b"]}}"#);
        let seen = file(&dir);
        assert_eq!(remove_allow(dir.path(), &seen, 0, "b"), Err(Refusal::Changed));
        assert_eq!(remove_allow(dir.path(), &seen, 1, "a"), Err(Refusal::Changed));
        assert_eq!(remove_allow(dir.path(), b"{}", 0, "a"), Err(Refusal::Changed));
        assert_eq!(file(&dir), seen);
        let newer = br#"{"permissions":{"allow":["a","c"]}}"#;
        let path = dir.path().join(LOCAL);
        assert_eq!(remove_allow_with(dir.path(), &seen, 0, "a", || std::fs::write(&path, newer).unwrap()), Err(Refusal::Changed));
        assert_eq!(file(&dir), newer);
        assert!(only_the_file_is_there(&dir));
        std::fs::remove_file(&path).unwrap();
        assert_eq!(remove_allow(dir.path(), &seen, 0, "a"), Err(Refusal::Gone));
        assert!(!path.exists());
    }

    #[test]
    fn a_file_that_cannot_be_understood_is_never_rewritten() {
        for (text, problem) in [("{", Refusal::NotJson), ("[]", Refusal::NotJson), (r#"{"permissions":{"allow":"a"}}"#, Refusal::NotList), (r#"{"permissions":[]}"#, Refusal::NotList)] {
            let dir = project(text);
            assert_eq!(read(dir.path(), LOCAL).problem, Some(problem), "{text}");
            assert!(remove_allow(dir.path(), text.as_bytes(), 0, "a").is_err());
            assert_eq!(file(&dir), text.as_bytes());
        }
        let dir = project(&" ".repeat(256 * 1024 + 1));
        assert_eq!(read(dir.path(), LOCAL).problem, Some(Refusal::TooBig));
        let empty = tempfile::tempdir().unwrap();
        assert_eq!(read(empty.path(), LOCAL), Listing { file: LOCAL, rules: Vec::new(), seen: None, problem: None });
    }

    #[cfg(unix)]
    #[test]
    fn links_are_not_followed_or_written_through() {
        let victim = project(r#"{"permissions":{"allow":["a"]}}"#);
        let seen = file(&victim);
        let folder = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink(victim.path().join(".claude"), folder.path().join(".claude")).unwrap();
        let single = tempfile::tempdir().unwrap();
        std::fs::create_dir(single.path().join(".claude")).unwrap();
        std::os::unix::fs::symlink(victim.path().join(LOCAL), single.path().join(LOCAL)).unwrap();
        for dir in [&folder, &single] {
            assert_eq!(read(dir.path(), LOCAL).problem, Some(Refusal::Link));
            assert_eq!(remove_allow(dir.path(), &seen, 0, "a"), Err(Refusal::Link));
        }
        assert_eq!(file(&victim), seen);
    }

    #[test]
    fn only_a_wide_rule_changes_what_a_remembered_trust_is_compared_with() {
        let dir = project(r#"{"permissions":{"allow":["Bash(ls)","Bash"]},"hooks":{"Stop":[{"hooks":[{"type":"command","command":"x"}]}]}}"#);
        let scan = || crate::project_check::scan_with(dir.path(), None);
        let before = scan().strong;
        let seen = file(&dir);
        assert!(!remove_allow(dir.path(), &seen, 0, "Bash(ls)").unwrap().trust_may_change);
        assert_eq!(scan().strong, before);
        let seen = file(&dir);
        assert!(remove_allow(dir.path(), &seen, 0, "Bash").unwrap().trust_may_change);
        assert_ne!(scan().strong, before);
    }
}
