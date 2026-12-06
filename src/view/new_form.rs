//! What the desktop new-chat form takes from what the core remembers for a folder (the `project_defaults` answer, see
//! `project_defaults::form_json`): which fields it fills in and with what, never a field the person already touched in this form, never a
//! late answer for another folder, never the mode that skips every check.
use crate::claude::perm::PermMode;
use serde_json::Value;

/// The model choices of the form, in the order of its box (the first is the program's own default).
pub const MODELS: [&str; 4] = ["default", "haiku", "sonnet", "opus"];

/// The fields the person has set by hand in this form: they stay as they are.
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Touched {
    pub model: bool,
    pub account: bool,
    pub permission: bool,
    pub worktree: bool,
}

/// What to put into the form; None is a field to leave alone.
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Fill {
    pub model: Option<i32>,
    pub account: Option<i32>,
    /// An index into `PermMode::ALL`, never the one that skips every check.
    pub permission: Option<i32>,
    pub worktree: Option<bool>,
}

impl Fill {
    /// Whether anything is filled in (the form then says so).
    pub fn any(&self) -> bool {
        *self != Fill::default()
    }
}

/// `answer` is what the core said for `asked` (the folder the form holds now); `account_ids` are the ids behind the form's account list (None:
/// the default account).
pub fn prefill(answer: &Value, asked: &str, touched: Touched, account_ids: &[Option<String>]) -> Fill {
    if answer["found"] != true || answer["cwd"].as_str() != Some(asked) {
        return Fill::default();
    }
    let mut fill = Fill::default();
    if !touched.model {
        fill.model = match &answer["model"] {
            Value::Null => Some(0),
            Value::String(name) => MODELS.iter().position(|m| m == name).map(|i| i as i32),
            _ => None,
        };
    }
    if !touched.account {
        // A missing key is an account that is not known any more: the form keeps its own.
        fill.account = match answer.get("account") {
            Some(Value::Null) => account_ids.iter().position(Option::is_none).map(|i| i as i32),
            Some(Value::String(id)) => account_ids.iter().position(|one| one.as_deref() == Some(id.as_str())).map(|i| i as i32),
            _ => None,
        };
    }
    if !touched.permission {
        fill.permission = answer["permission"].as_str().and_then(PermMode::parse).filter(|m| *m != PermMode::Bypass).and_then(|m| PermMode::ALL.iter().position(|one| *one == m)).map(|i| i as i32);
    }
    if !touched.worktree {
        fill.worktree = answer["worktree"].as_bool();
    }
    fill
}

/// How many recent folders the form lists.
pub const RECENT: usize = 8;

/// The folders the person worked in lately, newest first: one per project (a worktree chat counts for the folder it was made from), by the
/// newest chat made there, at most `limit`, and only folders that are still there (`exists`). `chats` is each chat's project folder and when it
/// was made; archived chats count too.
pub fn recent_projects(chats: impl IntoIterator<Item = (String, u64)>, limit: usize, exists: impl Fn(&str) -> bool) -> Vec<String> {
    let mut newest: std::collections::HashMap<String, u64> = std::collections::HashMap::new();
    for (folder, created) in chats {
        let slot = newest.entry(folder).or_insert(0);
        *slot = (*slot).max(created);
    }
    let mut folders: Vec<(String, u64)> = newest.into_iter().collect();
    // Newest first; the same time in the folder's name order, so the list does not shuffle between calls.
    folders.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    folders.into_iter().map(|(folder, _)| folder).filter(|folder| exists(folder)).take(limit).collect()
}

/// How long after the form changed fields by itself a click on "start" is held back: the person has not had time to see what was filled in (a
/// press on the button takes the focus from the folder field, which fills the form, and the click follows within a moment).
pub const UNSEEN_MS: u128 = 700;

/// Whether `fill` would change the form: some field it names is not already what `current` holds.
pub fn differs(fill: &Fill, current: &Fill) -> bool {
    let changes = |new: Option<i32>, now: Option<i32>| new.is_some() && new != now;
    changes(fill.model, current.model)
        || changes(fill.account, current.account)
        || changes(fill.permission, current.permission)
        || fill.worktree.is_some() && fill.worktree != current.worktree
}

/// Whether what the form filled in `elapsed_ms` ago may still be unseen.
pub fn unseen(elapsed_ms: u128) -> bool {
    elapsed_ms < UNSEEN_MS
}

/// What goes back to the form's starting values (`start`): a field `before` filled in (for the folder it was settled on earlier) that `now`
/// does not fill in again and the person has not set by hand since, so one project's settings do not stay on a form for another.
pub fn revert(before: &Fill, now: &Fill, touched: Touched, start: &Fill) -> Fill {
    let back = |was: bool, now: bool, hand: bool| was && !now && !hand;
    Fill {
        model: start.model.filter(|_| back(before.model.is_some(), now.model.is_some(), touched.model)),
        account: start.account.filter(|_| back(before.account.is_some(), now.account.is_some(), touched.account)),
        permission: start.permission.filter(|_| back(before.permission.is_some(), now.permission.is_some(), touched.permission)),
        worktree: start.worktree.filter(|_| back(before.worktree.is_some(), now.worktree.is_some(), touched.worktree)),
    }
}

/// The sandbox a Codex chat's form picks, by the index of its box (`Sandbox::ALL`: read-only first, which is also the default).
pub fn sandbox_at(index: i32) -> Option<crate::codex::engine::Sandbox> {
    usize::try_from(index).ok().and_then(|i| crate::codex::engine::Sandbox::ALL.get(i).copied())
}

/// The Codex account the engine box names. `index` 0 is a Claude chat (`Ok(None)`); `index` n > 0 is the n-th Codex account, taken only
/// when the name the box showed is the name this list has at that place (the list can change while the form is open), as `accounts::chosen`
/// does for Claude accounts. `None` is anything else (a negative or too big index included): the box no longer fits the list.
pub fn codex_pick(index: i32, name: &str, ids: &[String], names: &[String]) -> Option<Option<String>> {
    if index == 0 {
        return Some(None);
    }
    let at = usize::try_from(index).ok().and_then(|i| i.checked_sub(1))?;
    match (ids.get(at), names.get(at)) {
        (Some(id), Some(shown)) if shown == name => Some(Some(id.clone())),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sandbox_box_names_the_two_sandboxes_and_nothing_else() {
        use crate::codex::engine::Sandbox;
        assert_eq!((sandbox_at(0), sandbox_at(1)), (Some(Sandbox::ReadOnly), Some(Sandbox::WorkspaceWrite)));
        for bad in [-1, 2, 3, i32::MIN, i32::MAX] {
            assert_eq!(sandbox_at(bad), None, "{bad}");
        }
    }

    #[test]
    fn the_engine_box_picks_a_codex_account_only_when_its_name_still_fits() {
        let ids = vec!["a1".to_owned(), "b2".to_owned()];
        let names = vec!["Work Codex".to_owned(), "Home Codex".to_owned()];
        assert_eq!(codex_pick(0, "", &ids, &names), Some(None), "0 is a Claude chat, whatever the name");
        assert_eq!(codex_pick(1, "Work Codex", &ids, &names), Some(Some("a1".into())));
        assert_eq!(codex_pick(2, "Home Codex", &ids, &names), Some(Some("b2".into())));
        for (i, n) in [(1, "Home Codex"), (3, "Work Codex"), (-1, "Work Codex"), (i32::MAX, "x"), (1, "")] {
            assert_eq!(codex_pick(i, n, &ids, &names), None, "{i} {n}");
        }
        assert_eq!(codex_pick(1, "x", &[], &[]), None, "no Codex account at all");
    }

    use serde_json::json;

    #[test]
    fn recent_projects_are_newest_first_one_per_folder_capped_and_only_those_still_there() {
        let chats = vec![("/a".to_owned(), 10), ("/b".to_owned(), 30), ("/a".to_owned(), 50), ("/gone".to_owned(), 40), ("/c".to_owned(), 20)];
        let exists = |f: &str| f != "/gone";
        assert_eq!(recent_projects(chats.clone(), 8, exists), ["/a", "/b", "/c"], "/a counts by its newest chat, /gone is dropped");
        assert_eq!(recent_projects(chats.clone(), 2, exists), ["/a", "/b"], "capped after the missing ones are dropped, so the list stays full");
        let many: Vec<(String, u64)> = (0..12).map(|i| (format!("/p{i}"), i)).collect();
        let list = recent_projects(many, RECENT, |_| true);
        assert_eq!((list.len(), list[0].as_str(), list[7].as_str()), (8, "/p11", "/p4"));
        assert_eq!(recent_projects(vec![("/x".to_owned(), 5), ("/y".to_owned(), 5)], 8, |_| true), ["/x", "/y"], "a tie does not shuffle");
        assert!(recent_projects(Vec::new(), 8, |_| true).is_empty());
    }

    #[test]
    fn a_fill_that_changes_nothing_on_screen_is_not_a_change_and_a_fresh_one_is_unseen() {
        let now = Fill { model: Some(1), account: Some(0), permission: Some(2), worktree: Some(false) };
        assert!(!differs(&Fill { model: Some(1), permission: Some(2), ..Fill::default() }, &now), "the same values again");
        assert!(!differs(&Fill::default(), &now));
        assert!(differs(&Fill { worktree: Some(true), ..Fill::default() }, &now));
        assert!(differs(&Fill { model: Some(3), ..Fill::default() }, &now));
        assert!(unseen(0) && unseen(UNSEEN_MS - 1) && !unseen(UNSEEN_MS), "a click right after is held back, one a moment later is not");
    }

    #[test]
    fn what_was_filled_in_for_one_folder_goes_back_to_the_start_when_the_next_has_nothing_for_it() {
        let start = Fill { model: Some(0), account: Some(1), permission: Some(0), worktree: Some(false) };
        let before = Fill { model: Some(2), account: Some(2), permission: Some(2), worktree: Some(true) };
        let now = Fill { model: Some(3), ..Fill::default() };
        // The model is filled again; the rest goes back to where the form starts.
        assert_eq!(revert(&before, &now, Touched::default(), &start), Fill { model: None, account: Some(1), permission: Some(0), worktree: Some(false) });
        // What the person set by hand is not taken back; what was never filled in is not touched.
        let touched = Touched { permission: true, ..Touched::default() };
        assert_eq!(revert(&before, &Fill::default(), touched, &start).permission, None);
        assert_eq!(revert(&Fill::default(), &Fill::default(), Touched::default(), &start), Fill::default());
    }

    fn ids() -> Vec<Option<String>> {
        vec![None, Some("a1".into()), Some("a2".into())]
    }

    fn answer() -> Value {
        json!({"cwd": "/p", "found": true, "model": "haiku", "worktree": true, "account": "a2", "permission": "plan"})
    }

    #[test]
    fn everything_remembered_is_filled_in_as_the_forms_own_indexes() {
        let fill = prefill(&answer(), "/p", Touched::default(), &ids());
        assert_eq!(fill, Fill { model: Some(1), account: Some(2), permission: Some(2), worktree: Some(true) });
        assert!(fill.any());
    }

    #[test]
    fn a_field_the_person_touched_is_left_alone() {
        let touched = Touched { model: true, account: true, permission: true, worktree: true };
        assert_eq!(prefill(&answer(), "/p", touched, &ids()), Fill::default());
        let only_model = prefill(&answer(), "/p", Touched { model: true, ..Default::default() }, &ids());
        assert_eq!((only_model.model, only_model.permission), (None, Some(2)));
    }

    #[test]
    fn an_answer_for_another_folder_or_for_none_is_dropped() {
        assert_eq!(prefill(&answer(), "/other", Touched::default(), &ids()), Fill::default(), "a late answer");
        assert_eq!(prefill(&json!({"cwd": "/p", "found": false}), "/p", Touched::default(), &ids()), Fill::default());
        assert!(!Fill::default().any());
    }

    #[test]
    fn the_mode_that_skips_every_check_is_never_filled_in_even_if_the_answer_names_it() {
        let a = json!({"cwd": "/p", "found": true, "model": null, "worktree": false, "permission": "bypassPermissions"});
        assert_eq!(prefill(&a, "/p", Touched::default(), &ids()).permission, None);
        for unknown in [json!("yolo"), json!(7), Value::Null] {
            let a = json!({"cwd": "/p", "found": true, "model": null, "worktree": false, "permission": unknown});
            assert_eq!(prefill(&a, "/p", Touched::default(), &ids()).permission, None);
        }
    }

    #[test]
    fn an_account_or_model_the_form_does_not_have_is_left_alone() {
        let a = json!({"cwd": "/p", "found": true, "model": "sonnet[1m]", "worktree": false, "account": "gone"});
        let fill = prefill(&a, "/p", Touched::default(), &ids());
        assert_eq!((fill.model, fill.account), (None, None));
        let no_account_key = json!({"cwd": "/p", "found": true, "model": null, "worktree": false});
        assert_eq!(prefill(&no_account_key, "/p", Touched::default(), &ids()).account, None, "no key: the account is not known any more");
    }

    #[test]
    fn the_default_account_and_the_default_model_are_the_first_entries() {
        let a = json!({"cwd": "/p", "found": true, "model": null, "worktree": false, "account": null});
        let fill = prefill(&a, "/p", Touched::default(), &ids());
        assert_eq!((fill.model, fill.account, fill.worktree), (Some(0), Some(0), Some(false)));
        assert_eq!(prefill(&a, "/p", Touched::default(), &[]).account, None, "before the account list came");
    }
}
