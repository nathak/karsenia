//! What a chat's sub-agents did, added up per kind: how many calls, the tokens they report, the time they report. Worked out from the
//! chat's events one at a time (a replay in one go and a live follow give the same rows), with no I/O.
//!
//! Where the numbers come from (measured with Claude Code 2.1.333, whose print mode sends no frames of a sub-agent itself):
//! - a **call** is the `tool_use` of a `Task` or `Agent` tool in the chat's own stream (not one inside another sub-agent), so it is
//!   counted while it runs and on a Claude Code that sends no `task_*` events;
//! - **tokens and time** are what the end of the call reports (`system/task_notification`, named by `tool_use_id`:
//!   `usage.total_tokens` and `usage.duration_ms`), so an older program that does not send it shows calls only;
//! - tokens are the sub-agent's own, they are not part of the chat's context or of its cost, and the times of calls that ran at the same
//!   time add up to more than the time that passed.
use std::collections::HashMap;

use serde::Serialize;
use serde_json::Value;

use super::i18n::{fill, tr, Lang};
use super::transcript::short_count;

/// What the end of one kind of sub-agent adds up to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SubRow {
    /// `smartworkbench:advisor` -> `advisor`; a call with no kind is `general-purpose`, Claude Code's own default.
    pub label: String,
    pub calls: u32,
    /// How many of them have ended (said so by their `task_notification`).
    pub ended: u32,
    /// How many ended as failed or stopped.
    pub failed: u32,
    /// The tokens the ended ones reported (None when none of them reported any).
    pub tokens: Option<u64>,
    /// The time the ended ones reported, in milliseconds (None when none of them reported any).
    pub ms: Option<u64>,
}

struct Open {
    label: String,
    ended: bool,
}

/// The sub-agents of one chat, as its events come.
#[derive(Default)]
pub struct SubUse {
    calls: HashMap<String, Open>,
    rows: HashMap<String, SubRow>,
}

/// How many kinds are listed apart; the calls of any further kind are added up under `other`, so what a model writes cannot grow the list.
pub const MAX_KINDS: usize = 12;
pub const OTHER: &str = "other";

/// The short label of the kind a `Task`/`Agent` call names: the part after the last `:`, without control characters, at most 24 characters.
pub fn agent_label(input: &Value) -> String {
    agent_label_with(input, &|text| text.to_owned())
}

/// As `agent_label`, with `redact` applied to the whole kind first: a secret is recognised from its context and its full length, which
/// cutting the text down to the label would take away.
pub fn agent_label_with(input: &Value, redact: &dyn Fn(&str) -> String) -> String {
    let kind = redact(input.get("subagent_type").and_then(Value::as_str).unwrap_or(""));
    let label: String = kind.rsplit(':').next().unwrap_or("").chars().filter(|c| !c.is_control()).take(24).collect();
    let label = label.trim().to_owned();
    if label.is_empty() {
        "general-purpose".to_owned()
    } else {
        label
    }
}

impl SubUse {
    /// Takes one event (`kind` as the chat's log names it, `data` its body). True when the rows changed.
    pub fn push(&mut self, kind: &str, data: &Value) -> bool {
        self.push_with(kind, data, &|text| text.to_owned())
    }

    /// As `push`, with `redact` applied to the whole kind a call names before its label is made (see `agent_label_with`).
    pub fn push_with(&mut self, kind: &str, data: &Value, redact: &dyn Fn(&str) -> String) -> bool {
        // What was taken over from another chat or the CLI's own history, and what a background job (not a sub-agent) says, is not counted.
        if kind != "claude" || data["imported"] == true || data["ambient"] == true {
            return false;
        }
        match data["type"].as_str() {
            Some("assistant") if data["parent_tool_use_id"].as_str().is_none() => {
                let mut changed = false;
                for block in data.pointer("/message/content").and_then(Value::as_array).into_iter().flatten() {
                    let named = matches!(block["name"].as_str(), Some("Task" | "Agent"));
                    let Some(id) = block["id"].as_str().filter(|_| block["type"] == "tool_use" && named) else { continue };
                    if self.calls.contains_key(id) {
                        continue;
                    }
                    let label = self.slot(agent_label_with(&block["input"], redact));
                    self.row(&label).calls += 1;
                    self.calls.insert(id.to_owned(), Open { label, ended: false });
                    changed = true;
                }
                changed
            }
            Some("system") if data["subtype"] == "task_notification" => {
                let Some(call) = data["tool_use_id"].as_str().and_then(|id| self.calls.get_mut(id)) else { return false };
                if call.ended {
                    return false;
                }
                call.ended = true;
                let label = call.label.clone();
                let failed = matches!(data["status"].as_str(), Some("failed" | "stopped"));
                let tokens = data.pointer("/usage/total_tokens").and_then(Value::as_u64).filter(|n| *n > 0);
                let ms = data.pointer("/usage/duration_ms").and_then(Value::as_u64);
                let row = self.row(&label);
                row.ended += 1;
                row.failed += u32::from(failed);
                if let Some(n) = tokens {
                    *row.tokens.get_or_insert(0) += n;
                }
                if let Some(n) = ms {
                    *row.ms.get_or_insert(0) += n;
                }
                true
            }
            _ => false,
        }
    }

    /// The label a call is listed under: its own while there is room (or the kind is listed already), else `other`.
    fn slot(&self, label: String) -> String {
        if self.rows.contains_key(&label) || self.rows.len() < MAX_KINDS || label == OTHER {
            label
        } else {
            OTHER.to_owned()
        }
    }

    fn row(&mut self, label: &str) -> &mut SubRow {
        self.rows.entry(label.to_owned()).or_insert_with(|| SubRow { label: label.to_owned(), calls: 0, ended: 0, failed: 0, tokens: None, ms: None })
    }

    /// The rows, the kind with the most calls first (ties by label), so the same events always give the same list.
    pub fn rows(&self) -> Vec<SubRow> {
        let mut rows: Vec<SubRow> = self.rows.values().cloned().collect();
        rows.sort_by(|a, b| b.calls.cmp(&a.calls).then_with(|| a.label.cmp(&b.label)));
        rows
    }
}

/// `1.2s` style time of a sub-agent's own run: `<1s`, `18s`, `3m12s`.
pub fn fmt_dur(ms: u64) -> String {
    let secs = (ms + 500) / 1000;
    match secs {
        0 => "<1s".to_owned(),
        1..=59 => format!("{secs}s"),
        _ => format!("{}m{:02}s", secs / 60, secs % 60),
    }
}

/// `explorer 5회 · 42k tok · 18s / advisor 2회 · 9k tok`; empty when no sub-agent was called.
pub fn sub_line(rows: &[SubRow], lang: Lang) -> String {
    let calls = tr(lang, "sub_use_calls");
    rows.iter()
        .map(|r| {
            let mut bits = vec![format!("{} {}", r.label, fill(&calls, &[("n", r.calls.to_string())]))];
            if let Some(n) = r.tokens {
                bits.push(format!("{} tok", short_count(n)));
            }
            if let Some(ms) = r.ms {
                bits.push(fmt_dur(ms));
            }
            bits.join(" · ")
        })
        .collect::<Vec<_>>()
        .join(" / ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn call(id: &str, kind: &str) -> Value {
        json!({"type": "assistant", "message": {"content": [{"type": "tool_use", "id": id, "name": "Agent", "input": {"subagent_type": kind, "description": "d"}}]}})
    }

    fn end(id: &str, status: &str, tokens: u64, ms: u64) -> Value {
        json!({"type": "system", "subtype": "task_notification", "task_id": "t", "tool_use_id": id, "status": status, "usage": {"total_tokens": tokens, "tool_uses": 1, "duration_ms": ms}})
    }

    fn feed(events: &[Value]) -> Vec<SubRow> {
        let mut s = SubUse::default();
        for e in events {
            s.push("claude", e);
        }
        s.rows()
    }

    #[test]
    fn counts_a_call_at_its_tool_use_and_adds_tokens_and_time_at_its_end() {
        let mut s = SubUse::default();
        assert!(s.push("claude", &call("a", "smartworkbench:explorer")));
        let running = s.rows();
        assert_eq!((running[0].calls, running[0].ended, running[0].tokens, running[0].ms), (1, 0, None, None), "a running call is counted, with no numbers yet");
        assert!(s.push("claude", &end("a", "completed", 20_000, 9000)));
        s.push("claude", &call("b", "smartworkbench:explorer"));
        s.push("claude", &end("b", "completed", 22_000, 9000));
        let rows = s.rows();
        assert_eq!(rows.len(), 1);
        assert_eq!((rows[0].label.as_str(), rows[0].calls, rows[0].ended, rows[0].failed, rows[0].tokens, rows[0].ms), ("explorer", 2, 2, 0, Some(42_000), Some(18_000)));
    }

    #[test]
    fn an_older_cli_without_notifications_shows_calls_only() {
        let rows = feed(&[call("a", "smartworkbench:advisor"), call("b", "smartworkbench:advisor")]);
        assert_eq!(sub_line(&rows, Lang::En), "advisor 2×");
        assert_eq!(sub_line(&rows, Lang::Ko), "advisor 2회");
    }

    #[test]
    fn unknown_repeated_or_ambient_notifications_add_nothing() {
        let mut s = SubUse::default();
        s.push("claude", &call("a", "x:explorer"));
        assert!(!s.push("claude", &end("zz", "completed", 9, 9)), "a call nobody made (a background command)");
        assert!(!s.push("claude", &json!({"type": "system", "subtype": "task_notification", "status": "completed", "usage": {"total_tokens": 5}})), "no tool_use_id");
        assert!(s.push("claude", &end("a", "completed", 100, 50)));
        assert!(!s.push("claude", &end("a", "completed", 0, 0)), "the second notice of a call");
        let mut ambient = end("a", "completed", 7, 7);
        ambient["ambient"] = json!(true);
        assert!(!s.push("claude", &ambient));
        let rows = s.rows();
        assert_eq!((rows[0].ended, rows[0].tokens, rows[0].ms), (1, Some(100), Some(50)));
    }

    #[test]
    fn failed_and_stopped_calls_count_and_their_tokens_too() {
        let rows = feed(&[call("a", "x:explorer"), call("b", "x:explorer"), call("c", "x:explorer"), end("a", "failed", 10, 1), end("b", "stopped", 20, 2), end("c", "completed", 30, 3)]);
        assert_eq!((rows[0].calls, rows[0].ended, rows[0].failed, rows[0].tokens), (3, 3, 2, Some(60)));
    }

    #[test]
    fn imported_events_and_sub_agent_frames_are_not_counted() {
        let mut imported = call("a", "x:explorer");
        imported["imported"] = json!(true);
        let mut nested = call("n", "x:explorer");
        nested["parent_tool_use_id"] = json!("a");
        let not_a_chat_event = call("c", "x:explorer");
        let mut s = SubUse::default();
        assert!(!s.push("claude", &imported));
        assert!(!s.push("claude", &nested));
        assert!(!s.push("user", &not_a_chat_event));
        let other_tool = json!({"type": "assistant", "message": {"content": [{"type": "tool_use", "id": "w", "name": "Workflow", "input": {}}]}});
        assert!(!s.push("claude", &other_tool));
        assert!(s.rows().is_empty());
        assert_eq!(sub_line(&s.rows(), Lang::En), "");
    }

    #[test]
    fn a_repeated_assistant_frame_counts_once() {
        let rows = feed(&[call("a", "x:explorer"), call("a", "x:explorer")]);
        assert_eq!(rows[0].calls, 1);
    }

    #[test]
    fn any_subagent_type_groups_by_short_label() {
        let nokind = json!({"type": "assistant", "message": {"content": [{"type": "tool_use", "id": "n", "name": "Task", "input": {"description": "d"}}]}});
        let rows = feed(&[call("a", "smartworkbench:advisor"), call("b", "advisor"), call("c", "general-purpose"), nokind, call("e", "smartworkbench:explorer")]);
        let got: Vec<(&str, u32)> = rows.iter().map(|r| (r.label.as_str(), r.calls)).collect();
        assert_eq!(got, vec![("advisor", 2), ("general-purpose", 2), ("explorer", 1)], "most calls first, then by name");
    }

    #[test]
    fn a_label_is_cut_and_has_no_control_characters() {
        assert_eq!(agent_label(&json!({"subagent_type": "a:b\u{7}c\nd"})), "bcd");
        assert_eq!(agent_label(&json!({"subagent_type": "x".repeat(60)})).chars().count(), 24);
        assert_eq!(agent_label(&json!({"subagent_type": "plugin:"})), "general-purpose");
        assert_eq!(agent_label(&json!({})), "general-purpose");
    }

    #[test]
    fn the_list_is_bounded_and_the_rest_is_added_up_as_other() {
        let mut events = Vec::new();
        for i in 0..40 {
            events.push(call(&format!("c{i}"), &format!("x:kind-{i:02}")));
            events.push(end(&format!("c{i}"), "completed", 10, 5));
        }
        let rows = feed(&events);
        assert_eq!(rows.len(), MAX_KINDS + 1, "{} kinds listed apart and one `other`", MAX_KINDS);
        let other = rows.iter().find(|r| r.label == OTHER).unwrap();
        assert_eq!((other.calls, other.tokens), (40 - MAX_KINDS as u32, Some(10 * (40 - MAX_KINDS as u64))));
        assert_eq!(rows.iter().map(|r| r.calls).sum::<u32>(), 40, "no call is lost");
    }

    #[test]
    fn a_secret_is_redacted_from_the_whole_kind_before_the_label_is_cut() {
        let hide = |text: &str| text.replace("hunter2", "[hidden]");
        let input = json!({"subagent_type": "password:hunter2"});
        assert_eq!(agent_label_with(&input, &hide), "[hidden]");
        assert_eq!(agent_label(&input), "hunter2", "without a redactor the label is the plain tail");
    }

    #[test]
    fn the_line_reads_the_same_in_ko_and_en() {
        let rows = feed(&[
            call("a", "smartworkbench:explorer"),
            call("b", "smartworkbench:explorer"),
            call("c", "smartworkbench:explorer"),
            call("d", "smartworkbench:explorer"),
            call("e", "smartworkbench:explorer"),
            end("a", "completed", 42_000, 18_000),
            call("f", "smartworkbench:advisor"),
            call("g", "smartworkbench:advisor"),
            end("f", "completed", 9_000, 200),
        ]);
        assert_eq!(sub_line(&rows, Lang::Ko), "explorer 5회 · 42k tok · 18s / advisor 2회 · 9k tok · <1s");
        assert_eq!(sub_line(&rows, Lang::En), "explorer 5× · 42k tok · 18s / advisor 2× · 9k tok · <1s");
        assert_eq!(fmt_dur(192_000), "3m12s");
        assert_eq!(fmt_dur(59_400), "59s");
    }

    #[test]
    fn a_replay_in_one_go_and_event_by_event_agree() {
        let events = [call("a", "x:explorer"), end("a", "completed", 5, 5), call("b", "x:advisor")];
        let mut live = SubUse::default();
        for e in &events {
            live.push("claude", e);
        }
        assert_eq!(live.rows(), feed(&events));
    }
}
