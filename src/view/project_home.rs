//! The chats tab of a project's home page: the board's lines, kept to one project, filtered and sorted. Nothing here reads the clock
//! or the disk.
use crate::costs::{project_key, Days};
use crate::local_rules::{Kind, Listing};
use crate::projects::ProjectId;
use crate::registry::{Blocker, MovePlan};
use super::board::{line, sorted, Line, Sort as BoardSort};
use super::cost::{sums, usd};
use super::i18n::{fill, tr, Lang};
use crate::board::Row;

/// Which of the project's chats are listed. An archived chat is listed only under `Archived`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Filter {
    #[default]
    All,
    Waiting,
    Running,
    Archived,
}

impl Filter {
    pub const ALL: [Filter; 4] = [Filter::All, Filter::Waiting, Filter::Running, Filter::Archived];

    pub fn from_index(i: i32) -> Self {
        usize::try_from(i).ok().and_then(|i| Self::ALL.get(i).copied()).unwrap_or_default()
    }

    pub fn names(lang: Lang) -> Vec<String> {
        Self::ALL.iter().map(|f| tr(lang, match f { Filter::All => "board_f_all", Filter::Waiting => "board_f_asks", Filter::Running => "board_f_running", Filter::Archived => "home_f_archived" })).collect()
    }

    fn keeps(self, r: &Row) -> bool {
        match self {
            Filter::All => !r.archived,
            Filter::Waiting => !r.archived && r.pending > 0 && r.state != "exited",
            Filter::Running => !r.archived && r.state == "running",
            Filter::Archived => r.archived,
        }
    }
}

pub const SORTS: [BoardSort; 3] = [BoardSort::Recent, BoardSort::Cost, BoardSort::Name];

pub fn sort_from_index(i: i32) -> BoardSort {
    usize::try_from(i).ok().and_then(|i| SORTS.get(i).copied()).unwrap_or(BoardSort::Recent)
}

pub fn sort_names(lang: Lang) -> Vec<String> {
    let all = BoardSort::names(lang);
    SORTS.iter().filter_map(|s| BoardSort::ALL.iter().position(|a| a == s).map(|i| all[i].clone())).collect()
}

/// The lines of the project's chats; `ours` says whether a row belongs to the project (and to the account shown).
pub fn lines(rows: &[Row], ours: impl Fn(&Row) -> bool, filter: Filter, sort: BoardSort, now: u64, lang: Lang) -> Vec<Line> {
    let kept: Vec<Row> = rows.iter().filter(|r| filter.keeps(r) && ours(r)).cloned().collect();
    sorted(kept, sort).iter().map(|r| line(r, false, now, lang)).collect()
}

/// The project folder the side pages follow: the open chat's wins over the one picked in the sidebar.
pub fn target(open_chat: Option<String>, picked: Option<String>) -> Option<String> {
    open_chat.or(picked)
}

/// The project's estimated cost under the account shown, and since when it has been counted.
pub fn cost_lines(since: &str, days: &Days, project: &ProjectId, account: Option<&str>, today: &str, lang: Lang) -> (String, String) {
    let (t, w, m) = sums(days, Some(&project_key(project, account)), today);
    (fill(&tr(lang, "home_cost"), &[("t", usd(t)), ("w", usd(w)), ("m", usd(m))]), fill(&tr(lang, "home_cost_since"), &[("date", since.to_owned())]))
}

/// What the move card says about a plan: what moves, what is left, and why it cannot be done.
pub fn move_lines(plan: &MovePlan, lang: Lang) -> Vec<String> {
    let n = |key: &str, count: usize| fill(&tr(lang, key), &[("n", count.to_string())]);
    let mut out = vec![fill(&tr(lang, "move_to"), &[("path", plan.to.clone())])];
    for blocker in &plan.blockers {
        out.push(match blocker {
            Blocker::NotAFolder => tr(lang, "move_b_folder"),
            Blocker::Unsafe => tr(lang, "move_b_unsafe"),
            Blocker::OtherProject(name) => fill(&tr(lang, "move_b_other"), &[("name", name.clone())]),
            Blocker::OldStillThere => tr(lang, "move_b_old"),
            Blocker::Running(count) => n("move_b_running", *count),
            Blocker::Worktree(count) => n("move_b_wt", *count),
        });
    }
    if !plan.blockers.is_empty() {
        return out;
    }
    if !plan.can_apply() {
        out.push(tr(lang, "move_nothing"));
        return out;
    }
    if !plan.new_root && plan.leftover > 0 && plan.chats + plan.notes + plan.skills + plan.trusted == 0 {
        out.push(n("move_leftover", plan.leftover));
        return out;
    }
    out.push(n("move_chats", plan.chats));
    if plan.copies > 0 {
        out.push(n("move_copy", plan.copies));
    }
    if !plan.starts_over.is_empty() {
        out.push(fill(&tr(lang, "move_over"), &[("n", plan.starts_over.len().to_string()), ("names", plan.starts_over.iter().take(3).cloned().collect::<Vec<_>>().join(", "))]));
    }
    if plan.notes + plan.skills > 0 {
        out.push(fill(&tr(lang, "move_notes"), &[("n", plan.notes.to_string()), ("m", plan.skills.to_string())]));
    }
    out.push(tr(lang, "move_trust"));
    if plan.in_subfolders > 0 {
        out.push(n("move_left_sub", plan.in_subfolders));
    }
    if plan.scheduled > 0 {
        out.push(n("move_left_sched", plan.scheduled));
    }
    if !plan.contested.is_empty() {
        out.push(fill(&tr(lang, "move_contested"), &[("path", plan.contested.join(", ")), ("n", plan.skipped_chats.to_string())]));
    }
    if !plan.unchecked.is_empty() {
        out.push(fill(&tr(lang, "move_unchecked"), &[("n", plan.unchecked.len().to_string()), ("names", plan.unchecked.iter().take(3).cloned().collect::<Vec<_>>().join(", "))]));
    }
    out
}

/// The worktree folders of the listed chats (title, folder), each once: Claude Code keeps that folder's own local settings.
pub fn worktree_folders(rows: &[Row], keep: impl Fn(&Row) -> bool) -> Vec<(&str, &str)> {
    let mut out: Vec<(&str, &str)> = Vec::new();
    for r in rows.iter().filter(|r| r.worktree && r.cwd != r.dir && keep(r)) {
        if !out.iter().any(|(_, folder)| *folder == r.cwd) {
            out.push((&r.title, &r.cwd));
        }
    }
    out
}

/// A chat that runs in `folder` is working or waits for an answer, so its program may be about to write the folder's settings.
pub fn folder_busy(rows: &[Row], folder: &str) -> bool {
    let same = |other: &str| if cfg!(windows) { other.eq_ignore_ascii_case(folder) } else { other == folder };
    rows.iter().any(|r| same(&r.cwd) && (r.state == "running" || r.pending > 0))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuleLine {
    pub text: String,
    pub kind: String,
    pub mark: String,
    pub removable: bool,
    pub index: usize,
}

/// A rule as it is read before a decision: nothing invisible, one line, a bounded length. The rule is a stranger's text.
fn shown_rule(raw: &str) -> String {
    const MOST: usize = 500;
    let shown = crate::workbench::risk::reveal_invisible(raw).replace('\n', "<U+000A>").replace('\t', "<U+0009>");
    let over = shown.chars().count().saturating_sub(MOST);
    if over == 0 {
        shown
    } else {
        format!("{}…(+{over})", shown.chars().take(MOST).collect::<String>())
    }
}

/// `own_file`: the file the app may take an allow rule out of.
pub fn rule_lines(listing: &Listing, own_file: bool, lang: Lang) -> Vec<RuleLine> {
    listing
        .rules
        .iter()
        .map(|r| {
            let text = r.text.as_deref();
            let mark = match (r.risk, text) {
                (Some("allow_broad"), _) => tr(lang, "rule_broad"),
                (Some(_), _) => tr(lang, "rule_wide"),
                (None, Some(t)) if t.contains('*') => tr(lang, "rule_wild"),
                _ => String::new(),
            };
            RuleLine {
                text: text.map_or_else(|| tr(lang, "rule_not_text"), shown_rule),
                kind: tr(lang, match r.kind { Kind::Allow => "rule_allow", Kind::Ask => "rule_ask", Kind::Deny => "rule_deny" }),
                mark,
                removable: own_file && r.kind == Kind::Allow && text.is_some() && listing.problem.is_none(),
                index: r.index,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_worktree_chat_has_its_own_folder_and_busies_only_that_one() {
        use crate::session::{Info, Meta, State};
        let meta: Meta = serde_json::from_value(serde_json::json!({"v": 1, "sid": "s", "title": "wt", "cwd": "/wt/a", "created": 1, "worktree": {"repo": "/repo", "root": "/wt/a", "branch": "tenrec/a", "base_branch": "main", "base_commit": "x"}})).unwrap();
        let snap = crate::board::BoardSnap { info: Info { meta, state: State::Running, pending: 0 }, counters: Default::default(), cost: 0.0 };
        let rows = [crate::board::row(&snap, None, 0)];
        assert_eq!(worktree_folders(&rows, |_| true), [("wt", "/wt/a")]);
        assert!(folder_busy(&rows, "/wt/a") && !folder_busy(&rows, "/repo"));
    }

    #[test]
    fn rules_are_shown_whole_and_only_allow_rules_of_the_own_file_can_go() {
        use crate::local_rules::Rule;
        let rule = |kind, text: &str, risk| Rule { kind, index: 0, text: Some(text.into()), risk };
        let listing = Listing { file: crate::local_rules::LOCAL, rules: vec![rule(Kind::Deny, "x", None), rule(Kind::Allow, "ls\u{202E}x\nrm", None), rule(Kind::Allow, "Bash(git *)", None), rule(Kind::Allow, "Bash", Some("allow_broad"))], seen: None, problem: None };
        let got = rule_lines(&listing, true, Lang::En);
        assert_eq!(got.iter().map(|l| l.removable).collect::<Vec<_>>(), [false, true, true, true]);
        assert_eq!(got[1].text, "ls<U+202E>x<U+000A>rm");
        assert_eq!((got[2].mark.as_str(), got[3].mark.as_str()), ("contains *", "allows every command"));
        assert!(rule_lines(&listing, false, Lang::En).iter().all(|l| !l.removable));
    }
    use crate::board::Counters;

    fn row(sid: &str, dir: &str) -> Row {
        Row { sid: sid.into(), title: sid.into(), project: "p".into(), dir: dir.into(), cwd: dir.into(), account: None, account_name: None, created: 100, worktree: false, provider: false, container: false, state: "idle", pending: 0, archived: false, counters: Counters::default(), cost: 0.0, ctx_pct: None, wt: None, signals: Vec::new() }
    }

    fn ids(rows: &[Row], filter: Filter, sort: BoardSort) -> Vec<String> {
        lines(rows, |r| r.dir == "/a", filter, sort, 1_000, Lang::En).into_iter().map(|l| l.sid).collect()
    }

    #[test]
    fn only_the_projects_chats_are_listed_and_the_archived_ones_apart() {
        let mut rows = vec![row("idle", "/a"), row("asks", "/a"), row("runs", "/a"), row("old", "/a"), row("other", "/b"), row("gone", "/a")];
        rows[1].pending = 1;
        rows[2].state = "running";
        rows[3].archived = true;
        rows[5].state = "exited";
        rows[5].pending = 1;
        assert_eq!(ids(&rows, Filter::All, BoardSort::Name), ["asks", "gone", "idle", "runs"]);
        assert_eq!(ids(&rows, Filter::Waiting, BoardSort::Name), ["asks"]);
        assert_eq!(ids(&rows, Filter::Running, BoardSort::Name), ["runs"]);
        assert_eq!(ids(&rows, Filter::Archived, BoardSort::Name), ["old"]);
        rows[2].cost = 2.0;
        assert_eq!(ids(&rows, Filter::All, BoardSort::Cost)[0], "runs");
        assert_eq!(ids(&rows, Filter::All, sort_from_index(9))[0], "asks", "the newest, ties by id");
    }

    #[test]
    fn a_projects_cost_is_that_of_the_account_shown_only() {
        let (ours, other) = (ProjectId("aaaa0001".into()), ProjectId("bbbb0002".into()));
        let mut days = Days::new();
        let today = days.entry("2026-11-21".into()).or_default();
        today.insert(project_key(&ours, None), 1.0);
        today.insert(project_key(&ours, Some("0123456789abcdef")), 5.0);
        today.insert(project_key(&other, None), 9.0);
        days.entry("2026-11-02".into()).or_default().insert(project_key(&ours, None), 2.0);
        let (cost, since) = cost_lines("2026-11-02", &days, &ours, None, "2026-11-21", Lang::En);
        assert!(cost.contains("today $1.00") && cost.contains("7 days $1.00") && cost.contains("month $3.00"), "{cost}");
        assert!(since.contains("2026-11-02"), "{since}");
    }

    #[test]
    fn the_open_chats_folder_wins_and_every_sort_has_a_name() {
        assert_eq!(target(Some("/chat".into()), Some("/picked".into())).as_deref(), Some("/chat"));
        assert_eq!(target(None, Some("/picked".into())).as_deref(), Some("/picked"));
        assert_eq!(sort_names(Lang::En).len(), SORTS.len());
    }
}
