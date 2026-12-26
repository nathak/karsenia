//! The chats tab of a project's home page: the board's lines, kept to one project, filtered and sorted. Nothing here reads the clock
//! or the disk.
use super::board::{line, sorted, Line, Sort as BoardSort};
use super::i18n::{tr, Lang};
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::board::Counters;

    fn row(sid: &str, dir: &str) -> Row {
        Row { sid: sid.into(), title: sid.into(), project: "p".into(), dir: dir.into(), account: None, account_name: None, created: 100, worktree: false, provider: false, container: false, state: "idle", pending: 0, archived: false, counters: Counters::default(), cost: 0.0, ctx_pct: None, wt: None, signals: Vec::new() }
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
    fn the_open_chats_folder_wins_and_every_sort_has_a_name() {
        assert_eq!(target(Some("/chat".into()), Some("/picked".into())).as_deref(), Some("/chat"));
        assert_eq!(target(None, Some("/picked".into())).as_deref(), Some("/picked"));
        assert_eq!(sort_names(Lang::En).len(), SORTS.len());
    }
}
