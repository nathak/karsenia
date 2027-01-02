//! A project whose folder the person moved (the app never moves or deletes a folder): the project, its chats, their Claude session
//! files (copied), notes, skills and new-chat defaults follow to the new folder. Trust does not: it was given for what was in the old one.
//! The projects file is written first and remembers the old folder, so what fails is done by asking for the same move again.
use std::path::{Path, PathBuf};

use super::Registry;
use crate::projects::{normalize_root, same_key, ProjectId};
use crate::session::{Info, Meta, SessionHandle, State};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Blocker {
    NotAFolder,
    /// The home folder, the root, or inside the app's own data.
    Unsafe,
    OtherProject(String),
    OldStillThere,
    Running(usize),
    /// Chats with a git worktree that is still there: moving the repository breaks it.
    Worktree(usize),
}

/// What a move would do, worked out without changing anything.
#[derive(Debug, Clone, Default)]
pub struct MovePlan {
    pub to: String,
    pub blockers: Vec<Blocker>,
    pub chats: usize,
    /// Session files to copy so those chats go on.
    pub copies: usize,
    /// Chats whose conversation has no file to copy: their next message starts a new one.
    pub starts_over: Vec<String>,
    pub notes: usize,
    pub skills: usize,
    pub trusted: usize,
    /// Chats in folders under the old one (projects of their own): not moved.
    pub in_subfolders: usize,
    /// Scheduled tasks that still name the old folder: not changed.
    pub scheduled: usize,
    /// Former folders another project has been in too: whose what is filed there is cannot be told, so nothing is taken from them.
    pub contested: Vec<String>,
    /// Chats in those folders that do not say which project they are of.
    pub skipped_chats: usize,
    /// Chats whose session file cannot be looked at: they stay where they are until it can.
    pub unchecked: Vec<String>,
    /// The project's folder is not `to` yet.
    pub new_root: bool,
    /// The old folders what is filed under is moved from.
    sources: Vec<String>,
    /// Deleted notes and skills and old-file defaults still under the old folders: asking again moves them.
    pub leftover: usize,
}

impl MovePlan {
    pub fn can_apply(&self) -> bool {
        self.blockers.is_empty() && (self.new_root || self.chats + self.notes + self.skills + self.trusted + self.leftover > 0)
    }
}

/// Where a chat's conversation is, as far as a move is concerned.
enum SessionSource {
    /// No Claude conversation to copy.
    Nothing,
    Found(PathBuf),
    /// Looked for where it would be, and it is not there.
    Absent,
}

/// Releases a held chat unless it was moved, however the move ends.
struct Held<'a>(&'a SessionHandle, bool);

impl Drop for Held<'_> {
    fn drop(&mut self) {
        if !self.1 {
            self.0.release();
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct MoveReport {
    pub moved: usize,
    /// (chat, why)
    pub failed: Vec<(String, String)>,
}

fn under(path: &str, folder: &str) -> bool {
    path.strip_prefix(folder).is_some_and(|rest| rest.starts_with(['/', '\\']))
}

fn text(path: &Path) -> String {
    normalize_root(path).unwrap_or_else(|| path.to_string_lossy().into_owned())
}

impl Registry {
    /// The accounts a trust may be filed under (None: the default one).
    fn trust_accounts(&self) -> Vec<Option<String>> {
        std::iter::once(None).chain(self.accounts.list().into_iter().map(|a| Some(a.id.as_str().to_owned()))).collect()
    }

    /// The Claude settings folder a chat's program runs with, where its session file is (as `ensure_process` chooses it). Only that one
    /// is copied: another account's copy of the session belongs to that account's chat.
    fn session_folder(&self, meta: &Meta) -> Result<PathBuf, String> {
        let home = crate::platform::home_dir();
        let default = crate::accounts::default_config_dir(std::env::var_os("CLAUDE_CONFIG_DIR").map(PathBuf::from).as_deref(), home.as_deref());
        let login = |id: Option<&str>| match id {
            Some(id) => self.account_login(id).map(|found| found.0),
            None => default.clone().ok_or_else(|| "the default account's folder is not known".to_owned()),
        };
        let account = meta.account.as_ref().map(|a| a.id.as_str());
        let Some(bound) = &meta.provider else { return login(account) };
        if bound.login {
            return login(account);
        }
        match self.providers.get(&bound.id) {
            Some(p) if p.auth == crate::providers::Auth::AccountLogin => login(p.login_account.as_deref()),
            _ => Ok(self.dir.join("chatcfg").join(&meta.sid)),
        }
    }

    /// "Not there" only when that is certain: a folder that cannot be looked at must not make a chat go on without its conversation.
    fn session_source(&self, meta: &Meta) -> Result<SessionSource, String> {
        let (None, Some(id)) = (&meta.worktree, meta.claude_session_id.as_deref()) else { return Ok(SessionSource::Nothing) };
        let config = self.session_folder(meta)?;
        // A chat's own settings folder is made when it first runs; any other one that is gone is a folder that cannot be looked at.
        if !config.is_dir() && config.parent() != Some(self.dir.join("chatcfg").as_path()) {
            return Err(format!("its settings folder {} cannot be opened", config.display()));
        }
        let file = crate::handover::session_path(&config, &meta.cwd.to_string_lossy(), id);
        match std::fs::symlink_metadata(&file) {
            Ok(m) if m.is_file() => Ok(SessionSource::Found(config)),
            Ok(_) => Err("its session file is not a plain file".into()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(SessionSource::Absent),
            Err(e) => Err(format!("its session file cannot be looked at: {e}")),
        }
    }

    /// What moving the project `id` to the folder `to` would do.
    pub async fn move_preview(&self, id: &ProjectId, to: &str) -> Result<(MovePlan, Vec<Info>), String> {
        let project = self.projects.get(id).ok_or("no such project")?;
        let target = Path::new(to);
        let to = text(target);
        let mut plan = MovePlan { to: to.clone(), ..MovePlan::default() };
        if !target.is_absolute() || !target.is_dir() {
            plan.blockers.push(Blocker::NotAFolder);
            return Ok((plan, Vec::new()));
        }
        let data = text(&self.dir);
        if !crate::claude::process::is_safe_cwd(target) || to == data || under(&to, &data) {
            plan.blockers.push(Blocker::Unsafe);
        }
        if let Some(other) = self.projects.list().into_iter().find(|p| &p.id != id && text(&p.root) == to) {
            plan.blockers.push(Blocker::OtherProject(other.name));
        }
        let root = text(&project.root);
        plan.new_root = root != to;
        if root != to && Path::new(&root).is_dir() {
            plan.blockers.push(Blocker::OldStillThere);
        }
        // A former folder that exists again is someone else's now, and one another project has been in may hold that project's things. The
        // folder this project is in now is only its own.
        let others: Vec<String> = self.projects.list().into_iter().filter(|p| &p.id != id).flat_map(|p| std::iter::once(p.root).chain(p.former_roots)).map(|p| same_key(&text(&p))).collect();
        let (contested, mut sources): (Vec<String>, Vec<String>) = std::iter::once(&project.root)
            .chain(&project.former_roots)
            .map(|p| text(p))
            .filter(|p| *p != to && !Path::new(p).is_dir())
            .partition(|p| *p != root && others.contains(&same_key(p)));
        sources.sort();
        sources.dedup();
        plan.sources = sources;
        plan.contested = contested;

        let mut chats = Vec::new();
        let (mut running, mut worktrees) = (0, 0);
        for info in self.list().await {
            let dir = text(&info.meta.project_dir());
            if plan.sources.iter().any(|s| under(&dir, s)) {
                plan.in_subfolders += 1;
            }
            let at = |folders: &[String]| folders.iter().any(|s| same_key(s) == same_key(&dir));
            // The project a chat names decides; only an older chat that names none goes by its folder.
            match &info.meta.project {
                Some(of) if of != id => continue,
                Some(_) if same_key(&dir) != same_key(&plan.to) && !Path::new(&dir).is_dir() => {}
                None if at(&plan.sources) => {}
                None => {
                    plan.skipped_chats += usize::from(at(&plan.contested));
                    continue;
                }
                Some(_) => continue,
            }
            if info.state == State::Running || info.pending > 0 {
                running += 1;
            }
            if info.meta.worktree.as_ref().is_some_and(|w| !w.removed) {
                worktrees += 1;
            }
            match self.session_source(&info.meta) {
                Ok(SessionSource::Found(_)) => plan.copies += 1,
                Ok(SessionSource::Absent) => plan.starts_over.push(info.meta.title.clone()),
                Ok(SessionSource::Nothing) => {}
                Err(_) => plan.unchecked.push(info.meta.title.clone()),
            }
            chats.push(info);
        }
        plan.chats = chats.len();
        if running > 0 {
            plan.blockers.push(Blocker::Running(running));
        }
        if worktrees > 0 {
            plan.blockers.push(Blocker::Worktree(worktrees));
        }
        for realm in self.all_realms() {
            for source in &plan.sources {
                plan.notes += realm.memory.as_ref().map_or(0, |m| m.count_project(source));
                plan.skills += realm.skills.as_ref().map_or(0, |s| s.count_project(source));
                plan.leftover += realm.memory.as_ref().map_or(0, |m| m.count_deleted_project(source));
                plan.leftover += realm.skills.as_ref().map_or(0, |s| s.count_deleted_project(source));
            }
        }
        plan.leftover += self.defaults.count_of(&plan.sources);
        plan.trusted = self.trust_accounts().iter().flat_map(|a| plan.sources.iter().filter(move |s| self.trust.has(a.as_deref(), s))).count();
        if let Some((store, _)) = self.sched() {
            plan.scheduled = store.tasks().into_iter().filter(|t| plan.sources.contains(&t.def.cwd)).count();
        }
        Ok((plan, chats))
    }

    /// Moves the project `id` to the folder `to`; refused when the preview names a blocker.
    pub async fn move_root(&self, id: &ProjectId, to: &str) -> Result<MoveReport, String> {
        static MOVE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
        let _one_at_a_time = MOVE.lock().await;
        let (plan, chats) = self.move_preview(id, to).await?;
        if !plan.blockers.is_empty() {
            return Err(format!("the project cannot be moved: {:?}", plan.blockers));
        }
        let target = PathBuf::from(&plan.to);
        self.projects.move_root(id, &target)?;
        let mut report = MoveReport::default();
        // One write: the old file, which 0.1.9 to 0.1.12 read, gets the entry and loses the old folders' (a new project must not inherit them).
        if let Err(why) = self.defaults.rehome(&plan.sources, &plan.to) {
            report.failed.push((plan.to.clone(), why));
        }
        for info in chats {
            let done = match self.get(&info.meta.sid) {
                Some(handle) => self.move_chat(&handle, &target, &plan.to).await,
                None => Err("the session is gone".into()),
            };
            match done {
                Ok(()) => report.moved += 1,
                Err(why) => report.failed.push((info.meta.title, why)),
            }
        }
        for realm in self.all_realms() {
            for source in &plan.sources {
                if let Some(Err(why)) = realm.memory.as_ref().map(|m| m.rehome(source, &plan.to)) {
                    report.failed.push((source.clone(), format!("its notes could not be moved: {why}")));
                }
                if let Some(Err(why)) = realm.skills.as_ref().map(|s| s.rehome(source, &plan.to)) {
                    report.failed.push((source.clone(), format!("its skills could not be moved: {why}")));
                }
            }
        }
        for account in self.trust_accounts() {
            for source in &plan.sources {
                let account = account.as_deref();
                if self.trust.has(account, source) && !self.trust.forget(account, source) {
                    report.failed.push((source.clone(), "its remembered trust could not be removed".into()));
                }
            }
        }
        Ok(report)
    }

    /// Holds the chat (its program ended), copies the session as the chat is now, and moves it; released when that does not work.
    async fn move_chat(&self, handle: &SessionHandle, target: &Path, to: &str) -> Result<(), String> {
        handle.hold().await?;
        let mut held = Held(handle, false);
        let meta = handle.info().await.ok_or("the session is gone")?.meta;
        if let (SessionSource::Found(config), Some(id)) = (self.session_source(&meta)?, meta.claude_session_id.clone()) {
            let (from, to) = (meta.cwd.to_string_lossy().into_owned(), to.to_owned());
            tokio::task::spawn_blocking(move || crate::handover::copy_session_moved(&config, &from, &to, &id)).await.map_err(|e| e.to_string())??;
        }
        handle.relocate(target.to_path_buf()).await?;
        held.1 = true;
        Ok(())
    }
}
