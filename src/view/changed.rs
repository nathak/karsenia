//! The files Claude changed in one chat: the paths of the successful `Edit`, `MultiEdit`, `Write` and `NotebookEdit` calls of the chat's own
//! stream, with the lines added and removed. Worked out from the chat's events one at a time (a reopened chat and a live follow give the
//! same list), with no I/O.
//!
//! A call counts when its *result* arrives and is not an error: a failed edit, an edit the guard held and a call the program's end closed
//! (`host: process_ended`) all come back as errors and are left out; a call with no result yet is not listed. The numbers come from
//! Claude Code's structured result when it sent one (the hunks, or `type: create` for a new file), else from the call's own input. What
//! the list holds is paths as the tool wrote them: the desktop turns one into a path of the project (`rel_in`) before anything is read,
//! and the host judges that path again.
use std::collections::{HashMap, HashSet, VecDeque};

use serde_json::Value;

use super::transcript::{edit_diff, patch_lines_max, DiffLine};

/// The most files listed; more are only counted (`Changes::extra`).
pub const MAX_FILES: usize = 200;
/// The most diff lines kept of one call, of one file and of the whole chat (the oldest changes go first), and the most characters of a line.
pub const HUNK_PER_CALL: usize = 400;
pub const HUNK_PER_FILE: usize = 2000;
pub const HUNK_PER_CHAT: usize = 20_000;
const HUNK_LINE_CHARS: usize = 500;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChangeKind {
    /// The first change this chat made to the file made it (a `Write` whose result said `create`).
    New,
    Edit,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangedFile {
    /// The path as the tool wrote it, for showing (control characters taken out, at most 300 characters).
    pub shown: String,
    /// `shown` is the tool's path to the letter; when it is not, the file is listed but never opened (a path made shorter or cleaned could
    /// be another file's).
    pub exact: bool,
    pub kind: ChangeKind,
    pub add: u32,
    pub del: u32,
    /// How many successful calls changed it.
    pub edits: u32,
    /// The order of the last change (a counter, not a time).
    pub last: u64,
}

struct Pending {
    name: String,
    path: String,
    exact: bool,
    input_counts: (u32, u32),
    /// The call's own lines (what `edit_diff` makes of the input: at most 400), used when its result has no hunks.
    input_lines: Vec<(char, String)>,
}

/// Where the lines of a change come from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HunkSource {
    /// Claude Code's structured result: the hunks with their context and line numbers (a created file: its content as added lines).
    Result,
    /// The call's input: what was asked to replace what, no context and no line numbers; a `Write` whose old text is not recorded shows as
    /// all added.
    Input,
}

/// The lines one successful call changed in one file.
#[derive(Debug, Clone, PartialEq)]
pub struct Hunk {
    /// The order of the change, as `ChangedFile::last` counts.
    pub seq: u64,
    pub tool: String,
    pub source: HunkSource,
    pub lines: Vec<DiffLine>,
}

#[derive(Default)]
struct FileHunks {
    list: VecDeque<Hunk>,
    lines: usize,
    /// How many earlier changes were dropped to keep to the limits.
    dropped: u32,
}

#[derive(Default)]
pub struct Changes {
    pending: HashMap<String, Pending>,
    files: HashMap<String, ChangedFile>,
    seq: u64,
    /// The lines of the changes, by the same key as `files` (only for a file that is listed), and how many lines are kept in all.
    hunks: HashMap<String, FileHunks>,
    hunk_lines: usize,
    /// Files past `MAX_FILES`, counted and not listed.
    pub extra: u32,
}

/// What a file is told apart by: its path with `/` between the parts; a path that had to be cleaned for showing is never the same file as
/// a real one.
fn key_of(path: &str, exact: bool) -> String {
    let path = path.replace('\\', "/");
    if exact {
        path
    } else {
        format!("\u{0}inexact:{path}")
    }
}

/// The path a call names, cleaned for showing, and whether the cleaning left it as it was.
fn path_of(name: &str, input: &Value) -> Option<(String, bool)> {
    let key = if name == "NotebookEdit" { "notebook_path" } else { "file_path" };
    let raw = input.get(key).and_then(Value::as_str)?;
    let clean: String = raw.chars().filter(|c| !c.is_control()).take(300).collect();
    (!clean.trim().is_empty()).then(|| (clean.clone(), clean == raw))
}

impl Changes {
    /// Takes one event (`kind` as the chat's log names it, `data` its body). True when the list changed.
    pub fn push(&mut self, kind: &str, data: &Value) -> bool {
        // What was taken over from another chat or the CLI's own history, and what a sub-agent did, is not this chat's own work.
        if kind != "claude" || data["imported"] == true || data["ambient"] == true {
            return false;
        }
        match data["type"].as_str() {
            Some("assistant") if data["parent_tool_use_id"].as_str().is_none() => {
                for block in data.pointer("/message/content").and_then(Value::as_array).into_iter().flatten() {
                    let name = block["name"].as_str().unwrap_or_default();
                    if block["type"] != "tool_use" || !matches!(name, "Edit" | "MultiEdit" | "Write" | "NotebookEdit") {
                        continue;
                    }
                    let (Some(id), Some((path, exact))) = (block["id"].as_str(), path_of(name, &block["input"])) else { continue };
                    let (input_lines, add, del) = edit_diff(name, &block["input"]);
                    self.pending.entry(id.to_owned()).or_insert(Pending { name: name.to_owned(), path, exact, input_counts: (add.max(0) as u32, del.max(0) as u32), input_lines });
                }
                false
            }
            Some("user") => {
                let blocks: Vec<&Value> = data.pointer("/message/content").and_then(Value::as_array).into_iter().flatten().filter(|b| b["type"] == "tool_result").collect();
                // Claude Code's structured form of a result rides on the event itself, and belongs to a lone result.
                let structured = if blocks.len() == 1 { data.get("tool_use_result").or_else(|| data.get("toolUseResult")) } else { None };
                let mut changed = false;
                for block in blocks {
                    let Some(call) = block["tool_use_id"].as_str().and_then(|id| self.pending.remove(id)) else { continue };
                    if block["is_error"] == true {
                        continue;
                    }
                    changed |= self.done(call, structured);
                }
                changed
            }
            _ => false,
        }
    }

    fn done(&mut self, call: Pending, structured: Option<&Value>) -> bool {
        let patch = structured.and_then(|r| patch_lines_max(r, HUNK_PER_CALL));
        let counted = patch.as_ref().map(|(_, a, d)| ((*a).max(0) as u32, (*d).max(0) as u32));
        let (add, del) = counted.unwrap_or(call.input_counts);
        let created = call.name == "Write" && structured.is_some_and(|r| r["type"] == "create");
        let key = key_of(&call.path, call.exact);
        if !self.files.contains_key(&key) && self.files.len() >= MAX_FILES {
            self.extra += 1;
            return true;
        }
        self.seq += 1;
        let seq = self.seq;
        let file = self.files.entry(key.clone()).or_insert(ChangedFile { shown: call.path.clone(), exact: call.exact, kind: if created { ChangeKind::New } else { ChangeKind::Edit }, add: 0, del: 0, edits: 0, last: 0 });
        file.add = file.add.saturating_add(add);
        file.del = file.del.saturating_add(del);
        file.edits += 1;
        file.last = seq;
        file.exact &= call.exact;
        // The lines: the result's own hunks when it had them, else the call's input (nothing for a call that has neither, a notebook cell).
        let hunk = match patch {
            Some((lines, _, _)) => Some((HunkSource::Result, lines)),
            None => {
                let mut lines: Vec<DiffLine> = call.input_lines.into_iter().map(|(kind, text)| DiffLine { kind, no: 0, text }).collect();
                // `edit_diff` keeps 400 lines and counts all: what was cut is said, with how many lines it was.
                let all = (call.input_counts.0 + call.input_counts.1) as usize;
                if all > lines.len() && !lines.is_empty() {
                    lines.push(DiffLine { kind: '…', no: u32::try_from(all - lines.len()).unwrap_or(u32::MAX), text: String::new() });
                }
                (!lines.is_empty()).then_some((HunkSource::Input, lines))
            }
        };
        if let Some((source, mut lines)) = hunk {
            for line in &mut lines {
                if line.text.chars().count() > HUNK_LINE_CHARS {
                    line.text = line.text.chars().take(HUNK_LINE_CHARS).collect();
                }
            }
            self.keep(&key, Hunk { seq, tool: call.name, source, lines });
        }
        true
    }

    /// Keeps a hunk and drops the oldest ones until the limits hold: a file keeps at most `HUNK_PER_FILE` lines, the chat `HUNK_PER_CHAT`.
    fn keep(&mut self, key: &str, hunk: Hunk) {
        let file = self.hunks.entry(key.to_owned()).or_default();
        file.lines += hunk.lines.len();
        self.hunk_lines += hunk.lines.len();
        file.list.push_back(hunk);
        while file.lines > HUNK_PER_FILE && file.list.len() > 1 {
            if let Some(old) = file.list.pop_front() {
                file.lines -= old.lines.len();
                self.hunk_lines -= old.lines.len();
                file.dropped += 1;
            }
        }
        while self.hunk_lines > HUNK_PER_CHAT {
            // The oldest change of any file.
            let Some(oldest) = self.hunks.iter().filter_map(|(k, f)| f.list.front().map(|h| (h.seq, k.clone()))).min() else { break };
            let Some(f) = self.hunks.get_mut(&oldest.1) else { break };
            if let Some(old) = f.list.pop_front() {
                f.lines -= old.lines.len();
                self.hunk_lines -= old.lines.len();
                f.dropped += 1;
            }
        }
    }

    /// The changes made to a file, oldest first, and how many earlier ones were dropped. `spellings` are the paths the window joined into one
    /// file, as (path as shown, whether it is the tool's exact path).
    pub fn hunks(&self, spellings: &[(&str, bool)]) -> (Vec<Hunk>, u32) {
        let mut all: Vec<Hunk> = Vec::new();
        let mut dropped = 0;
        for (path, exact) in spellings {
            if let Some(file) = self.hunks.get(&key_of(path, *exact)) {
                all.extend(file.list.iter().cloned());
                dropped += file.dropped;
            }
        }
        all.sort_by_key(|h| h.seq);
        (all, dropped)
    }

    /// The files, the one changed last first (ties by path), so the same events always give the same list.
    pub fn rows(&self) -> Vec<ChangedFile> {
        let mut rows: Vec<ChangedFile> = self.files.values().cloned().collect();
        rows.sort_by(|a, b| b.last.cmp(&a.last).then_with(|| a.shown.cmp(&b.shown)));
        rows
    }
}

/// One file as the tree takes it: its path in the project (None: outside it, or a path that cannot be opened), the path as shown, and its
/// numbers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Leaf {
    pub rel: Option<String>,
    pub shown: String,
    /// `shown` is the tool's path to the letter (see `ChangedFile::exact`); part of the key of a file outside the project.
    pub exact: bool,
    pub add: u32,
    pub del: u32,
    /// The file changed last.
    pub latest: bool,
}

/// What a file outside the project (or one that cannot be opened) is told apart by in the tree and in a selection: its path as shown, and
/// whether that is the tool's exact path (two paths that look the same once cleaned are two files).
pub fn outside_key(shown: &str, exact: bool) -> String {
    format!("\u{0}x:{}{shown}", if exact { '=' } else { '!' })
}

/// The key of the group of files outside the project (not a path of any project).
pub const OUTSIDE_KEY: &str = "\u{0}outside";

/// A row of the tree, flattened: folders and files in the order they are drawn, each with its depth.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Node {
    pub depth: u16,
    pub dir: bool,
    /// The group of files outside the project (a folder row with no name of its own: the window words it).
    pub group: bool,
    /// A folder's name (a chain of folders with one folder each is one row: `src/claude`), or a file's name.
    pub name: String,
    /// What the row is told apart by: a folder's whole path, a file's path in the project, or `\0x:` and the path as shown for a file outside.
    pub key: String,
    /// The index of the leaf, for a file.
    pub leaf: Option<usize>,
    /// For a folder: the numbers and the count of the files under it, also when it is folded.
    pub add: u32,
    pub del: u32,
    pub files: u32,
    pub open: bool,
}

#[derive(Default)]
struct Dir {
    name: String,
    dirs: Vec<Dir>,
    files: Vec<(String, usize)>,
}

impl Dir {
    fn insert(&mut self, parts: &[&str], leaf: usize) {
        match parts {
            [] => {}
            [name] => self.files.push(((*name).to_owned(), leaf)),
            [head, rest @ ..] => {
                let at = match self.dirs.iter().position(|d| d.name == *head) {
                    Some(at) => at,
                    None => {
                        self.dirs.push(Dir { name: (*head).to_owned(), ..Dir::default() });
                        self.dirs.len() - 1
                    }
                };
                self.dirs[at].insert(rest, leaf);
            }
        }
    }

    fn totals(&self, leaves: &[Leaf]) -> (u32, u32, u32) {
        let mut sum = (0u32, 0u32, 0u32);
        for (_, i) in &self.files {
            sum = (sum.0 + leaves[*i].add, sum.1 + leaves[*i].del, sum.2 + 1);
        }
        for d in &self.dirs {
            let t = d.totals(leaves);
            sum = (sum.0 + t.0, sum.1 + t.1, sum.2 + t.2);
        }
        sum
    }
}

fn by_name(a: &str, b: &str) -> std::cmp::Ordering {
    a.to_lowercase().cmp(&b.to_lowercase()).then_with(|| a.cmp(b))
}

fn emit(dir: &Dir, parent: &str, depth: u16, leaves: &[Leaf], collapsed: &HashSet<String>, out: &mut Vec<Node>) {
    let mut dirs: Vec<&Dir> = dir.dirs.iter().collect();
    dirs.sort_by(|a, b| by_name(&a.name, &b.name));
    for d in dirs {
        // A folder whose only content is one folder is shown together with it (`src/claude`).
        let (mut name, mut node) = (d.name.clone(), d);
        while node.files.is_empty() && node.dirs.len() == 1 {
            node = &node.dirs[0];
            name = format!("{name}/{}", node.name);
        }
        let key = if parent.is_empty() { name.clone() } else { format!("{parent}/{name}") };
        let (add, del, files) = node.totals(leaves);
        let open = !collapsed.contains(&key);
        out.push(Node { depth, dir: true, group: false, name, key: key.clone(), leaf: None, add, del, files, open });
        if open {
            emit(node, &key, depth + 1, leaves, collapsed, out);
        }
    }
    let mut files: Vec<&(String, usize)> = dir.files.iter().collect();
    files.sort_by(|a, b| by_name(&a.0, &b.0));
    for (name, i) in files {
        let l = &leaves[*i];
        let key = if parent.is_empty() { name.clone() } else { format!("{parent}/{name}") };
        out.push(Node { depth, dir: false, group: false, name: name.clone(), key, leaf: Some(*i), add: l.add, del: l.del, files: 1, open: false });
    }
}

/// The rows of the tree of the changed files, like a file explorer's: folders first, then files, each in name order (letters compared
/// without case); a chain of folders with one folder each is one row; a folder's numbers are those of all the files under it, also when it
/// is folded (`collapsed` holds the keys of the folded ones). The files outside the project, and those that cannot be opened, are one
/// group at the end, flat, in the order of their paths as shown. The same input always gives the same rows.
pub fn tree(leaves: &[Leaf], collapsed: &HashSet<String>) -> Vec<Node> {
    let mut root = Dir::default();
    let mut outside: Vec<usize> = Vec::new();
    for (i, l) in leaves.iter().enumerate() {
        match &l.rel {
            Some(rel) => root.insert(&rel.split('/').collect::<Vec<_>>(), i),
            None => outside.push(i),
        }
    }
    let mut out = Vec::new();
    emit(&root, "", 0, leaves, collapsed, &mut out);
    if !outside.is_empty() {
        outside.sort_by(|a, b| by_name(&leaves[*a].shown, &leaves[*b].shown).then_with(|| leaves[*b].exact.cmp(&leaves[*a].exact)));
        let (add, del) = outside.iter().fold((0, 0), |(a, d), i| (a + leaves[*i].add, d + leaves[*i].del));
        let open = !collapsed.contains(OUTSIDE_KEY);
        out.push(Node { depth: 0, dir: true, group: true, name: String::new(), key: OUTSIDE_KEY.to_owned(), leaf: None, add, del, files: outside.len() as u32, open });
        if open {
            for i in outside {
                let l = &leaves[i];
                let name = l.shown.replace('\\', "/").rsplit('/').next().unwrap_or(&l.shown).to_owned();
                out.push(Node { depth: 1, dir: false, group: false, name, key: outside_key(&l.shown, l.exact), leaf: Some(i), add: l.add, del: l.del, files: 1, open: false });
            }
        }
    }
    out
}

fn norm(path: &str) -> String {
    path.strip_prefix("\\\\?\\").unwrap_or(path).replace('\\', "/")
}

/// The path of a project's file, from the path a tool wrote and the project's folder, by text alone (nothing on disk is looked at, and the
/// host judges the answer again): relative to the project, with `/` between parts. Err is a word key for the reason it cannot be opened:
/// `chg_outside` (not under the project) or `chg_bad_path` (the project itself, or a `.`, `..` or empty part). A path with a drive letter
/// is compared without regard to case, as Windows does.
pub fn rel_in(project: &str, path: &str) -> Result<String, &'static str> {
    // No folder is known (a chat just opened, or none): nothing can be made relative to it.
    if project.trim().is_empty() {
        return Err("chg_bad_path");
    }
    let (project, path) = (norm(project), norm(path));
    let project = project.trim_end_matches('/');
    let windows_style = |p: &str| p.chars().nth(1) == Some(':') && p.chars().next().is_some_and(|c| c.is_ascii_alphabetic());
    let absolute = path.starts_with('/') || windows_style(&path);
    // A relative path is the program's own working directory's (which a command can move about inside the project), not the project's: it
    // is listed and not opened.
    if !absolute {
        return Err("chg_bad_path");
    }
    let rel: String = if absolute {
        let fold = windows_style(&path) && windows_style(project);
        // ASCII letters only: another script's letters are folded by Windows with its own table, which a text comparison here would not match.
        let same = |a: &str, b: &str| if fold { a.eq_ignore_ascii_case(b) } else { a == b };
        let head: String = path.chars().take(project.chars().count()).collect();
        let rest = path.get(head.len()..).unwrap_or("");
        if !same(&head, project) || !(rest.starts_with('/') || rest.is_empty()) {
            return Err("chg_outside");
        }
        rest.trim_start_matches('/').to_owned()
    } else {
        path
    };
    if rel.is_empty() || rel.split('/').any(|p| p.is_empty() || p == "." || p == "..") {
        return Err("chg_bad_path");
    }
    Ok(rel)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn call(id: &str, name: &str, input: Value) -> Value {
        json!({"type": "assistant", "message": {"content": [{"type": "tool_use", "id": id, "name": name, "input": input}]}})
    }

    fn ok(id: &str, structured: Option<Value>) -> Value {
        let mut v = json!({"type": "user", "message": {"content": [{"type": "tool_result", "tool_use_id": id, "content": "done"}]}});
        if let Some(s) = structured {
            v["tool_use_result"] = s;
        }
        v
    }

    fn failed(id: &str) -> Value {
        json!({"type": "user", "message": {"content": [{"type": "tool_result", "tool_use_id": id, "content": "no", "is_error": true}]}})
    }

    fn feed(events: &[Value]) -> Changes {
        let mut c = Changes::default();
        for e in events {
            c.push("claude", e);
        }
        c
    }

    fn edit(path: &str) -> Value {
        json!({"file_path": path, "old_string": "a\nb", "new_string": "a\nc\nd"})
    }

    #[test]
    fn a_successful_edit_is_listed_with_its_counts_from_the_input_and_better_ones_from_the_result() {
        let c = feed(&[call("e1", "Edit", edit("/p/src/a.rs")), ok("e1", None)]);
        let rows = c.rows();
        assert_eq!((rows[0].shown.as_str(), rows[0].kind, rows[0].add, rows[0].del, rows[0].edits), ("/p/src/a.rs", ChangeKind::Edit, 3, 2, 1));
        let patch = json!({"structuredPatch": [{"oldStart": 1, "newStart": 1, "lines": [" x", "-old", "+new", "+more"]}]});
        let rows = feed(&[call("e1", "Edit", edit("/p/src/a.rs")), ok("e1", Some(patch))]).rows();
        assert_eq!((rows[0].add, rows[0].del), (2, 1), "the result's own hunks win over the input");
    }

    #[test]
    fn a_failed_held_or_unfinished_call_is_not_listed() {
        let ended = json!({"type": "user", "host": "process_ended", "message": {"content": [{"type": "tool_result", "tool_use_id": "c", "is_error": true, "content": "the program ended"}]}});
        let c = feed(&[call("a", "Edit", edit("/p/a.rs")), failed("a"), call("b", "Write", json!({"file_path": "/p/b.rs", "content": "x"})), call("c", "Edit", edit("/p/c.rs")), ended, call("d", "Edit", edit("/p/d.rs"))]);
        assert!(c.rows().is_empty(), "{:?}", c.rows());
    }

    #[test]
    fn a_write_is_new_only_when_the_result_says_it_created_the_file() {
        let created = json!({"type": "create", "filePath": "/p/n.rs", "content": "one\ntwo\n"});
        let updated = json!({"type": "update", "filePath": "/p/o.rs", "structuredPatch": [{"oldStart": 1, "newStart": 1, "lines": ["-a", "+b"]}]});
        let c = feed(&[
            call("n", "Write", json!({"file_path": "/p/n.rs", "content": "one\ntwo\n"})),
            ok("n", Some(created)),
            call("o", "Write", json!({"file_path": "/p/o.rs", "content": "b"})),
            ok("o", Some(updated)),
            call("l", "Write", json!({"file_path": "/p/l.rs", "content": "x\ny"})),
            ok("l", None),
        ]);
        let by = |p: &str| c.rows().into_iter().find(|r| r.shown == p).unwrap();
        assert_eq!((by("/p/n.rs").kind, by("/p/n.rs").add), (ChangeKind::New, 2));
        assert_eq!(by("/p/o.rs").kind, ChangeKind::Edit);
        assert_eq!((by("/p/l.rs").kind, by("/p/l.rs").add), (ChangeKind::Edit, 2), "an old log with no structured result is an edit, never a false 'new'");
    }

    #[test]
    fn a_multi_edit_and_a_notebook_edit_name_their_files() {
        let multi = json!({"file_path": "/p/m.rs", "edits": [{"old_string": "a", "new_string": "b"}, {"old_string": "c\nd", "new_string": "e"}]});
        let c = feed(&[call("m", "MultiEdit", multi), ok("m", None), call("nb", "NotebookEdit", json!({"notebook_path": "/p/n.ipynb", "new_source": "x"})), ok("nb", None)]);
        let by = |p: &str| c.rows().into_iter().find(|r| r.shown == p).unwrap();
        assert_eq!((by("/p/m.rs").add, by("/p/m.rs").del), (2, 3));
        assert_eq!(by("/p/n.ipynb").edits, 1);
    }

    #[test]
    fn sub_agent_imported_and_ambient_events_are_not_this_chats_work() {
        let mut nested = call("n", "Edit", edit("/p/n.rs"));
        nested["parent_tool_use_id"] = json!("agent");
        let mut imported = call("i", "Edit", edit("/p/i.rs"));
        imported["imported"] = json!(true);
        let mut c = Changes::default();
        assert!(!c.push("claude", &nested) && !c.push("claude", &imported) && !c.push("user", &call("u", "Edit", edit("/p/u.rs"))));
        for id in ["n", "i", "u"] {
            c.push("claude", &ok(id, None));
        }
        assert!(c.rows().is_empty());
    }

    #[test]
    fn the_same_result_twice_and_the_same_file_many_times() {
        let mut c = Changes::default();
        for e in [call("a", "Edit", edit("/p/a.rs")), ok("a", None), ok("a", None), call("b", "Edit", edit("/p/b.rs")), ok("b", None), call("c", "Edit", edit("C:\\p\\a.rs")), ok("c", None), call("d", "Edit", edit("/p/a.rs")), ok("d", None)] {
            c.push("claude", &e);
        }
        let rows = c.rows();
        let a = rows.iter().find(|r| r.shown == "/p/a.rs").unwrap();
        assert_eq!((a.edits, a.add), (2, 6), "a repeated result adds nothing; two real edits add up");
        assert_eq!(rows[0].shown, "/p/a.rs", "the file changed last is first");
        assert_eq!(rows.len(), 3, "paths are told apart by their text here (the window joins the ones that are one file of the project)");
    }

    #[test]
    fn a_path_that_had_to_be_cleaned_is_listed_but_marked_not_exact_and_never_merged_with_a_real_one() {
        let long = format!("/p/{}.rs", "d/".repeat(200));
        let c = feed(&[call("a", "Edit", edit("/p/a\n.rs")), ok("a", None), call("b", "Edit", edit("/p/a.rs")), ok("b", None), call("l", "Edit", edit(&long)), ok("l", None)]);
        let rows = c.rows();
        assert_eq!(rows.len(), 3, "{rows:?}");
        let by = |p: &str| rows.iter().find(|r| r.shown == p).unwrap();
        assert!(by("/p/a.rs").exact, "the real one stays openable");
        assert_eq!(rows.iter().filter(|r| !r.exact).count(), 2, "the cleaned one and the cut one are not");
    }

    #[test]
    fn the_list_is_bounded_and_the_rest_is_counted() {
        let mut c = Changes::default();
        for i in 0..MAX_FILES + 5 {
            c.push("claude", &call(&format!("e{i}"), "Edit", edit(&format!("/p/f{i}.rs"))));
            c.push("claude", &ok(&format!("e{i}"), None));
        }
        assert_eq!((c.rows().len(), c.extra), (MAX_FILES, 5));
        c.push("claude", &call("again", "Edit", edit("/p/f0.rs")));
        c.push("claude", &ok("again", None));
        assert_eq!((c.rows().len(), c.extra, c.rows().iter().find(|r| r.shown == "/p/f0.rs").unwrap().edits), (MAX_FILES, 5, 2), "a listed file still counts");
    }

    #[test]
    fn a_replay_in_one_go_and_event_by_event_agree() {
        let events = [call("a", "Edit", edit("/p/a.rs")), ok("a", None), call("b", "Write", json!({"file_path": "/p/b.rs", "content": "x"})), ok("b", Some(json!({"type": "create", "content": "x"})))];
        let mut live = Changes::default();
        for e in &events {
            live.push("claude", e);
        }
        assert_eq!(live.rows(), feed(&events).rows());
    }

    #[test]
    fn a_path_is_made_relative_to_the_project_by_text_and_refused_when_it_is_not_one_of_its_files() {
        assert_eq!(rel_in("/home/me/p", "/home/me/p/src/a.rs").as_deref(), Ok("src/a.rs"));
        assert_eq!(rel_in("/home/me/p/", "/home/me/p/a.rs").as_deref(), Ok("a.rs"));
        for relative in ["src/a.rs", "a.rs", "~/p/a.rs", "./a.rs"] {
            assert_eq!(rel_in("/home/me/p", relative), Err("chg_bad_path"), "{relative}: the program's own directory is not known here");
        }
        assert_eq!(rel_in("/home/me/p", "/home/me/other/a.rs"), Err("chg_outside"));
        assert_eq!(rel_in("/home/me/p", "/home/me/p2/a.rs"), Err("chg_outside"), "a longer name with the same start is another folder");
        assert_eq!(rel_in("/home/me/p", "/home/me/p"), Err("chg_bad_path"), "the project itself is not a file");
        for bad in ["../a.rs", "src/../../a.rs", "/home/me/p/src/../a.rs", "src//a.rs", "./a.rs", "src/"] {
            assert_eq!(rel_in("/home/me/p", bad), Err("chg_bad_path"), "{bad}");
        }
        assert_eq!(rel_in("C:\\Users\\Me\\P", "c:\\users\\me\\p\\src\\a.rs").as_deref(), Ok("src/a.rs"), "drive paths are compared without case");
        assert_eq!(rel_in("C:\\Users\\Me\\P", "\\\\?\\C:\\Users\\Me\\P\\x.rs").as_deref(), Ok("x.rs"));
        assert_eq!(rel_in("C:\\Users\\Me\\P", "D:\\Users\\Me\\P\\x.rs"), Err("chg_outside"));
        assert_eq!(rel_in("/home/me/p", "/HOME/me/p/a.rs"), Err("chg_outside"), "unix paths are compared as they are");
        assert_eq!(rel_in("C:\\work", "C:\\wor\u{212A}\\x.rs"), Err("chg_outside"), "the Kelvin sign is not a k to Windows' own table");
        assert_eq!(rel_in("", "/a.rs"), Err("chg_bad_path"), "no folder known");
        assert_eq!(rel_in("  ", "a.rs"), Err("chg_bad_path"));
    }

    fn leaf(rel: Option<&str>, shown: &str, add: u32, del: u32) -> Leaf {
        Leaf { rel: rel.map(str::to_owned), shown: shown.to_owned(), exact: true, add, del, latest: false }
    }

    fn shape(nodes: &[Node]) -> Vec<String> {
        nodes.iter().map(|n| format!("{}{}{}", "  ".repeat(n.depth as usize), n.name, if n.dir { "/" } else { "" })).collect()
    }

    #[test]
    fn the_tree_puts_folders_first_in_name_order_and_joins_a_chain_of_single_folders() {
        let leaves = [
            leaf(Some("src/claude/compat.rs"), "/p/src/claude/compat.rs", 180, 0),
            leaf(Some("src/claude/env.rs"), "/p/src/claude/env.rs", 5, 2),
            leaf(Some("README.md"), "/p/README.md", 1, 1),
            leaf(Some("src/session.rs"), "/p/src/session.rs", 42, 7),
            leaf(Some("docs/guide/a.md"), "/p/docs/guide/a.md", 3, 0),
            leaf(Some("Cargo.toml"), "/p/Cargo.toml", 1, 1),
        ];
        let rows = tree(&leaves, &HashSet::new());
        assert_eq!(shape(&rows), ["docs/guide/", "  a.md", "src/", "  claude/", "    compat.rs", "    env.rs", "  session.rs", "Cargo.toml", "README.md"]);
        let src = rows.iter().find(|n| n.key == "src").unwrap();
        assert_eq!((src.add, src.del, src.files), (227, 9, 3));
        assert_eq!(rows.iter().find(|n| n.key == "docs/guide").unwrap().name, "docs/guide", "a chain is one row, keyed by the whole path");
        assert!(rows.iter().filter(|n| !n.dir).all(|n| n.leaf.is_some()));
    }

    #[test]
    fn a_folded_folder_hides_what_is_under_it_and_keeps_its_numbers() {
        let leaves = [leaf(Some("src/a.rs"), "/p/src/a.rs", 2, 1), leaf(Some("src/b.rs"), "/p/src/b.rs", 3, 0), leaf(Some("x.rs"), "/p/x.rs", 1, 1)];
        let rows = tree(&leaves, &HashSet::from(["src".to_owned()]));
        assert_eq!(shape(&rows), ["src/", "x.rs"]);
        assert_eq!((rows[0].add, rows[0].del, rows[0].files, rows[0].open), (5, 1, 2, false));
    }

    #[test]
    fn files_outside_the_project_are_one_flat_group_at_the_end_and_can_be_folded() {
        let leaves = [leaf(None, "/other/b.txt", 2, 0), leaf(Some("a.rs"), "/p/a.rs", 1, 0), leaf(None, "/other/a.txt", 3, 1)];
        let rows = tree(&leaves, &HashSet::new());
        assert_eq!(shape(&rows), ["a.rs", "/", "  a.txt", "  b.txt"]);
        let group = &rows[1];
        assert!(group.group && group.dir && group.key == OUTSIDE_KEY);
        assert_eq!((group.add, group.del, group.files), (5, 1, 2));
        assert!(rows[2].key == outside_key("/other/a.txt", true) && rows[2].leaf == Some(2), "{:?}", rows[2]);
        let folded = tree(&leaves, &HashSet::from([OUTSIDE_KEY.to_owned()]));
        assert_eq!(shape(&folded), ["a.rs", "/"]);
    }

    #[test]
    fn a_folder_with_a_file_and_a_folder_is_not_joined_and_the_tree_is_the_same_every_time() {
        let leaves = [leaf(Some("src/a.rs"), "a", 1, 0), leaf(Some("src/inner/b.rs"), "b", 1, 0), leaf(Some("Src/c.rs"), "c", 1, 0)];
        let rows = tree(&leaves, &HashSet::new());
        assert_eq!(shape(&rows), ["Src/", "  c.rs", "src/", "  inner/", "    b.rs", "  a.rs"]);
        assert_eq!(rows, tree(&leaves, &HashSet::new()));
        assert!(tree(&[], &HashSet::new()).is_empty());
    }

    fn kinds(h: &Hunk) -> String {
        h.lines.iter().map(|l| l.kind).collect()
    }

    #[test]
    fn a_structured_result_gives_its_hunks_with_line_numbers_and_a_create_is_all_added() {
        let patch = json!({"structuredPatch": [{"oldStart": 10, "newStart": 10, "lines": [" keep", "-old", "+new", "+more"]}]});
        let created = json!({"type": "create", "content": "one\ntwo\nthree"});
        let c = feed(&[call("e", "Edit", edit("/p/a.rs")), ok("e", Some(patch)), call("w", "Write", json!({"file_path": "/p/n.rs", "content": "x"})), ok("w", Some(created))]);
        let (hunks, dropped) = c.hunks(&[("/p/a.rs", true)]);
        assert_eq!((hunks.len(), dropped, hunks[0].source, hunks[0].tool.as_str()), (1, 0, HunkSource::Result, "Edit"));
        assert_eq!(kinds(&hunks[0]), " -++");
        assert_eq!((hunks[0].lines[0].no, hunks[0].lines[1].no, hunks[0].lines[2].no), (10, 11, 11), "the old line has the old file's number, the others the new one's");
        let (made, _) = c.hunks(&[("/p/n.rs", true)]);
        assert_eq!((made[0].source, kinds(&made[0])), (HunkSource::Result, "+++".to_owned()));
    }

    #[test]
    fn a_result_without_hunks_shows_the_calls_input_and_a_multi_edit_keeps_its_order() {
        let multi = json!({"file_path": "/p/m.rs", "edits": [{"old_string": "a", "new_string": "b"}, {"old_string": "c\nd", "new_string": "e"}]});
        let c = feed(&[call("m", "MultiEdit", multi), ok("m", None), call("w", "Write", json!({"file_path": "/p/w.rs", "content": "l1\nl2"})), ok("w", None), call("nb", "NotebookEdit", json!({"notebook_path": "/p/n.ipynb", "new_source": "x"})), ok("nb", None)]);
        let (m, _) = c.hunks(&[("/p/m.rs", true)]);
        assert_eq!((m[0].source, kinds(&m[0])), (HunkSource::Input, "-+--+".to_owned()));
        assert!(m[0].lines.iter().all(|l| l.no == 0));
        let (w, _) = c.hunks(&[("/p/w.rs", true)]);
        assert_eq!((w[0].tool.as_str(), w[0].source, kinds(&w[0])), ("Write", HunkSource::Input, "++".to_owned()));
        let (nb, _) = c.hunks(&[("/p/n.ipynb", true)]);
        assert!(nb.is_empty(), "a notebook cell has no line-level record");
    }

    #[test]
    fn a_failed_or_held_call_leaves_no_hunk_and_the_same_result_twice_adds_one() {
        let c = feed(&[call("a", "Edit", edit("/p/a.rs")), failed("a"), call("b", "Edit", edit("/p/b.rs")), ok("b", None), ok("b", None)]);
        assert!(c.hunks(&[("/p/a.rs", true)]).0.is_empty());
        assert_eq!(c.hunks(&[("/p/b.rs", true)]).0.len(), 1);
    }

    #[test]
    fn the_hunks_of_two_spellings_of_one_file_are_in_the_order_they_were_made() {
        let c = feed(&[call("a", "Edit", edit("/p/a.rs")), ok("a", None), call("b", "Edit", edit("C:\\p\\a.rs")), ok("b", None), call("c", "Edit", edit("/p/a.rs")), ok("c", None)]);
        let (hunks, _) = c.hunks(&[("C:\\p\\a.rs", true), ("/p/a.rs", true)]);
        assert_eq!(hunks.iter().map(|h| h.seq).collect::<Vec<_>>(), [1, 2, 3]);
    }

    #[test]
    fn a_files_lines_are_bounded_oldest_change_first_and_the_loss_is_counted() {
        let big = |n: usize| json!({"file_path": "/p/big.rs", "old_string": "x\n".repeat(n), "new_string": "y\n".repeat(n)});
        let mut events = Vec::new();
        for i in 0..12 {
            events.push(call(&format!("e{i}"), "Edit", big(100)));
            events.push(ok(&format!("e{i}"), None));
        }
        let c = feed(&events);
        let (hunks, dropped) = c.hunks(&[("/p/big.rs", true)]);
        let lines: usize = hunks.iter().map(|h| h.lines.len()).sum();
        assert!(lines <= HUNK_PER_FILE, "{lines}");
        assert_eq!(hunks.len() as u32 + dropped, 12, "every change is kept or counted as dropped");
        assert_eq!(hunks.last().unwrap().seq, 12, "the newest stays");
        assert!(dropped > 0 && hunks[0].seq > 1);
    }

    #[test]
    fn the_whole_chat_keeps_at_most_its_limit_of_lines_and_a_long_line_is_cut() {
        let mut events = Vec::new();
        for i in 0..30 {
            let one = json!({"file_path": format!("/p/f{i}.rs"), "old_string": "x\n".repeat(400), "new_string": "y\n".repeat(400)});
            events.push(call(&format!("e{i}"), "Edit", one));
            events.push(ok(&format!("e{i}"), None));
        }
        let c = feed(&events);
        let total: usize = (0..30).map(|i| c.hunks(&[(&format!("/p/f{i}.rs"), true)]).0.iter().map(|h| h.lines.len()).sum::<usize>()).sum();
        assert!(total <= HUNK_PER_CHAT, "{total}");
        assert!(c.hunks(&[("/p/f29.rs", true)]).0.len() == 1, "the newest is kept");
        let long = json!({"file_path": "/p/l.rs", "old_string": "a", "new_string": "b".repeat(5000)});
        let c = feed(&[call("l", "Edit", long), ok("l", None)]);
        assert!(c.hunks(&[("/p/l.rs", true)]).0[0].lines.iter().all(|l| l.text.chars().count() <= 500));
    }

    #[test]
    fn a_file_past_the_list_limit_keeps_no_hunks_and_a_replay_equals_a_live_follow() {
        let mut events = Vec::new();
        for i in 0..MAX_FILES + 3 {
            events.push(call(&format!("e{i}"), "Edit", edit(&format!("/p/f{i}.rs"))));
            events.push(ok(&format!("e{i}"), None));
        }
        let c = feed(&events);
        assert!(c.hunks(&[(&format!("/p/f{}.rs", MAX_FILES + 1), true)]).0.is_empty(), "not listed, so not kept");
        assert_eq!(c.hunks(&[("/p/f0.rs", true)]).0.len(), 1);
        let mut live = Changes::default();
        for e in &events {
            live.push("claude", e);
        }
        assert_eq!(live.hunks(&[("/p/f5.rs", true)]), c.hunks(&[("/p/f5.rs", true)]));
    }

    #[test]
    fn an_input_diff_cut_at_400_lines_says_how_many_were_left_out_also_for_a_multi_result_event() {
        let big = json!({"file_path": "/p/big.rs", "old_string": "x\n".repeat(450), "new_string": "y\n".repeat(450)});
        let two = json!({"type": "user", "message": {"content": [{"type": "tool_result", "tool_use_id": "b", "content": "ok"}, {"type": "tool_result", "tool_use_id": "other", "content": "ok"}]}, "tool_use_result": {"structuredPatch": []}});
        let c = feed(&[call("b", "Edit", big), two]);
        let (hunks, _) = c.hunks(&[("/p/big.rs", true)]);
        let h = &hunks[0];
        assert_eq!(h.source, HunkSource::Input, "a result for several calls carries no structured data of this one");
        let last = h.lines.last().unwrap();
        assert_eq!((last.kind, last.no), ('…', 500), "900 lines of the call, 400 kept: 500 left out");
        assert_eq!(h.lines.len(), 401);
    }

    #[test]
    fn two_outside_paths_that_look_the_same_once_cleaned_are_two_rows_with_two_keys() {
        let a = Leaf { rel: None, shown: "/other/a".into(), exact: true, add: 1, del: 0, latest: false };
        let b = Leaf { rel: None, shown: "/other/a".into(), exact: false, add: 2, del: 0, latest: false };
        let rows = tree(&[a, b], &HashSet::new());
        let keys: Vec<&str> = rows.iter().filter(|n| !n.dir).map(|n| n.key.as_str()).collect();
        assert_eq!(keys.len(), 2);
        assert_ne!(keys[0], keys[1]);
        assert_eq!(rows.iter().filter(|n| !n.dir).map(|n| n.leaf).collect::<Vec<_>>(), [Some(0), Some(1)], "the exact one first");
    }
}
