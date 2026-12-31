//! The sessions of this app: created here, kept on disk (a meta file and a log each), listed for the sidebar.
#[path = "registry_move.rs"]
mod moving;
pub use moving::{Blocker, MovePlan, MoveReport};

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock};

use crate::accounts::{AccountRef, AccountStore};
use crate::claude::env::EnvPlan;
use crate::claude::perm::PermMode;
use crate::claude::process::{claude_bin, is_safe_cwd};
use crate::extract::ExtractConfig;
use crate::mcp::McpGate;
use crate::propose::ProposeConfig;
use crate::providers::ProviderStore;
use crate::random_hex;
use crate::realm::{Realm, Shared};
use crate::sched_store::SchedStore;
use crate::schedule::SystemClock;
use crate::scheduler::{SchedConfig, Scheduler};
use crate::settings::SettingsStore;
use crate::session::{self, Envelope, Info, Meta, SessionHandle, Setup};

/// A model name as `--model` may be given it: letters, digits and `-_.:/[]` (an alias, `opus[1m]` or a full model id), at most 100
/// characters. "default" and a blank name are no name: Claude Code's own default.
pub fn clean_model(name: &str) -> Option<String> {
    let name = name.trim();
    (name != "default" && !name.is_empty() && name.len() <= 100 && name.chars().all(|c| c.is_ascii_alphanumeric() || "-_.:/[]".contains(c))).then(|| name.to_owned())
}

/// What a permission mode may be combined with, as the key of the sentence that says why not (None: allowed). Every mode may be used
/// in every kind of chat, a provider chat included (the person chose that provider, and skipping the checks is asked about first).
/// Only Claude Code's own refusal is repeated here: it will not skip permission checks as root, so it is refused before a chat is made.
#[cfg_attr(not(unix), allow(unused_variables))]
pub fn mode_refusal(mode: PermMode, _provider: bool, _container: bool) -> Option<&'static str> {
    #[cfg(unix)]
    {
        // SAFETY: geteuid only reads the process's own id.
        if mode == PermMode::Bypass && unsafe { libc::geteuid() } == 0 {
            return Some("perm_err_bypass_root");
        }
    }
    None
}

/// See `mode_refusal`; the reason in English.
pub fn check_mode(mode: PermMode, provider: bool, container: bool) -> Result<(), String> {
    match mode_refusal(mode, provider, container) {
        None => Ok(()),
        Some(_) => Err("Claude Code refuses to skip permission checks when it runs as root".into()),
    }
}

/// The most named chats whose `claude` is started when the app starts.
const MAX_WARM: usize = 12;

/// What a chat carried to another account keeps of the old one.
struct Carry {
    model: Option<String>,
    permission_mode: PermMode,
    named: bool,
    source: &'static str,
    handed: Option<session::Handed>,
}

type ModelCache = Mutex<HashMap<String, (std::time::Instant, Vec<crate::codex::engine::CodexModel>)>>;

/// When `Registry::codex_models` last failed, per data folder and account.
fn model_failures() -> &'static Mutex<HashMap<String, std::time::Instant>> {
    static FAILED: std::sync::OnceLock<Mutex<HashMap<String, std::time::Instant>>> = std::sync::OnceLock::new();
    FAILED.get_or_init(|| Mutex::new(HashMap::new()))
}

/// What `Registry::codex_models` kept, per data folder and account.
fn model_cache() -> &'static ModelCache {
    static CACHE: std::sync::OnceLock<ModelCache> = std::sync::OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

pub struct Registry {
    dir: PathBuf,
    bin: String,
    gate: Option<Arc<McpGate>>,
    settings: Arc<SettingsStore>,
    /// What the new-chat form starts with for each project (see `project_defaults`).
    defaults: Arc<crate::project_defaults::DefaultsStore>,
    /// What the person chose to trust in projects' own configuration for new chats (see `project_trust`).
    trust: Arc<crate::project_trust::TrustStore>,
    /// The projects the app knows (see `projects`); nothing reads them yet.
    projects: Arc<crate::projects::ProjectStore>,
    project_costs: Arc<crate::costs::ProjectCosts>,
    /// What the board knows of the chats' worktrees (see `board`).
    board: Arc<crate::board::FactsCache>,
    /// Messages every page should hear (a note changed, an auto-save happened): `{v, kind, data}`.
    pub events: tokio::sync::broadcast::Sender<serde_json::Value>,
    /// The default account's notes, skills and history, and one realm for every extra account. `realm()` is the only way to one:
    /// it never answers with the default account's when an extra account's is asked for.
    default_realm: Arc<Realm>,
    realms: RwLock<HashMap<String, Arc<Realm>>>,
    shared: Shared,
    accounts: Arc<AccountStore>,
    /// Set when the accounts file could not be read, or an account's folders were not safe to open.
    pub accounts_notice: Option<String>,
    /// Set when the schedule file could not be read and was set aside.
    pub sched_notice: Option<String>,
    sched: Option<(Arc<SchedStore>, Arc<Scheduler>)>,
    providers: Arc<ProviderStore>,
    /// One random tag per run of the app (see `container::container_name`).
    instance: String,
    /// Set when the providers file could not be read.
    pub providers_notice: Option<String>,
    sessions: Arc<Mutex<HashMap<String, SessionHandle>>>,
}

pub fn data_dir() -> PathBuf {
    let named = std::env::var_os("TENREC_DATA").or_else(|| std::env::var_os("SWB_APP_DATA")).map(PathBuf::from);
    let home = crate::platform::home_dir().unwrap_or_else(|| PathBuf::from("."));
    data_dir_in(named, &home)
}

fn data_dir_in(named: Option<PathBuf>, home: &Path) -> PathBuf {
    if let Some(dir) = named {
        return dir;
    }
    let share = home.join(".local").join("share");
    let (new, old) = (share.join("tenrec"), share.join("smart-workbench-app"));
    // A folder the app kept under its first name is used where it is: moving it would change the hashes made from its path.
    if !new.exists() && old.is_dir() {
        return old;
    }
    new
}

/// The folder a session of the `claude` CLI was kept for, checked for an import: an absolute, existing folder that is not `/` or the
/// home folder, and whose canonical form makes the same CLI folder name (the CLI finds a session only from the folder it was made in,
/// so a link to the project will not do). Returns the canonical path.
pub fn import_folder(cwd: &str) -> Result<PathBuf, String> {
    let path = Path::new(cwd);
    if !path.is_absolute() {
        return Err("the folder must be an absolute path".into());
    }
    if !is_safe_cwd(path) {
        return Err("that folder does not exist, or is / or the home folder".into());
    }
    let real = crate::platform::canon(path).map_err(|e| e.to_string())?;
    if crate::cli_sessions::encode_dir(&real.to_string_lossy()) != crate::cli_sessions::encode_dir(cwd) {
        return Err("that folder is not where the session was kept".into());
    }
    Ok(real)
}

impl Registry {
    /// Opens the data folder and starts a task for every session found in it (none has a process until its next message).
    pub fn open(dir: PathBuf, bin: Option<String>) -> anyhow::Result<Self> {
        Self::open_with(dir, bin, None)
    }

    /// `mcp_exe` is the program `claude` runs as this app's MCP server (`<exe> mcp`); None leaves history search off.
    pub fn open_with(dir: PathBuf, bin: Option<String>, mcp_exe: Option<PathBuf>) -> anyhow::Result<Self> {
        Self::open_full(dir, bin, mcp_exe, ExtractConfig::default(), ProposeConfig::default(), SchedConfig::default())
    }

    /// As `open_with`, with the auto-save timing given (tests use short waits). Needs a running tokio runtime.
    pub fn open_full(dir: PathBuf, bin: Option<String>, mcp_exe: Option<PathBuf>, extract: ExtractConfig, propose: ProposeConfig, sched: SchedConfig) -> anyhow::Result<Self> {
        crate::private::create_dir(&dir)?;
        if cfg!(windows) {
            crate::worktree::set_no_hooks_dir(dir.join("run").join("no-hooks"))?;
        }
        let gate = mcp_exe.and_then(|exe| {
            let sock = socket_path(&dir)?;
            match McpGate::new(sock, exe, dir.join("run")) {
                Ok(gate) => Some(Arc::new(gate)),
                Err(error) => {
                    tracing::warn!("the MCP gate is off: {error:#}");
                    None
                }
            }
        });
        // Notes and skills handed to a chat live in files only while its process does: any left by a crash are removed.
        if let Ok(entries) = std::fs::read_dir(dir.join("run")) {
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                if name.ends_with(".mem.txt") {
                    let _ = std::fs::remove_file(entry.path());
                } else if name.ends_with(".skills") {
                    let _ = std::fs::remove_dir_all(entry.path());
                }
            }
        }
        let settings = Arc::new(SettingsStore::open(dir.join("settings.json")));
        let instance = random_hex(3);
        // Containers an earlier run of this app left (it was killed): removed, in the background.
        if let Ok(runtime) = crate::claude::container::validate_runtime(settings.get().container_runtime.as_deref().unwrap_or_default()) {
            let hash = crate::claude::container::data_hash(&dir);
            let tag = instance.clone();
            std::thread::spawn(move || crate::claude::container::sweep(&runtime, &hash, &tag));
        }
        let (events, _) = tokio::sync::broadcast::channel(64);
        let sessions: Arc<Mutex<HashMap<String, SessionHandle>>> = Arc::new(Mutex::new(HashMap::new()));
        let bin = bin.unwrap_or_else(claude_bin);
        // Windows: a program with an extension must be an .exe (a `.cmd` or `.bat` goes through the command interpreter's quoting).
        if std::path::Path::new(&bin).extension().is_some() && !crate::platform::runnable_claude(std::path::Path::new(&bin)) {
            anyhow::bail!("the claude program must be a .exe on Windows: {bin}");
        }
        let usage = Arc::new(crate::usage::UsageStore::open(&dir.join("usage.json"), events.clone()));
        let costs = Arc::new(crate::costs::CostStore::open(&dir.join("costs.json"), events.clone()));
        let shared = Shared { bin: bin.clone(), settings: settings.clone(), sessions: sessions.clone(), events: events.clone(), extract, propose, usage, costs };
        // The default account's files are the ones the app always had, in the data folder itself.
        let default_realm = Realm::open(None, &dir, EnvPlan::default(), &shared);
        let (accounts, mut accounts_notice) = AccountStore::open(&dir);
        let accounts = Arc::new(accounts);
        // The numbers of an account that an earlier run removed are not kept.
        shared.usage.retain(&accounts.list().into_iter().map(|a| a.id.as_str().to_owned()).collect());
        let mut realms = HashMap::new();
        for account in accounts.list() {
            if !account.kind.has_realm() {
                // A Codex account has no notes, skills or history of its own here: only its folder is looked at.
                if let Err(error) = crate::accounts::check_dir(&crate::accounts::config_dir(&dir, &account.id), &dir.join("accounts"), crate::accounts::default_home_of(account.kind).as_deref()) {
                    tracing::warn!("the account {} is off: {error}", account.name);
                    accounts_notice = Some(format!("the account \"{}\" is off: {error}", account.name));
                }
                continue;
            }
            match open_account_realm(&dir, &account.id, &shared) {
                Ok(realm) => {
                    realms.insert(account.id.as_str().to_owned(), realm);
                }
                Err(error) => {
                    tracing::warn!("the account {} is off: {error}", account.name);
                    accounts_notice = Some(format!("the account \"{}\" is off: {error}", account.name));
                }
            }
        }
        let (sched, sched_notice) = match SchedStore::open(&dir.join("schedule.sqlite")) {
            Ok((store, notice)) => {
                let store = Arc::new(store);
                let scheduler = Scheduler::new(store.clone(), settings.clone(), events.clone(), bin.clone(), dir.clone(), Arc::new(SystemClock), sched);
                scheduler.spawn_loop();
                (Some((store, scheduler)), notice)
            }
            Err(error) => {
                tracing::warn!("scheduled tasks are off: {error:#}");
                (None, Some(format!("scheduled tasks are off: {error:#}")))
            }
        };
        let (providers, providers_notice) = ProviderStore::open(dir.join("providers.json"));
        let defaults = Arc::new(crate::project_defaults::DefaultsStore::open(dir.join("project_defaults.json")));
        let trust = Arc::new(crate::project_trust::TrustStore::open(dir.join("project_trust.json")));
        let projects = Arc::new(crate::projects::ProjectStore::open(dir.join("projects.json")));
        let project_costs = Arc::new(crate::costs::ProjectCosts::open(&dir.join("project_costs.json"), projects.clone()));
        let registry = Self { dir: dir.clone(), bin, gate, settings, defaults, trust, projects, project_costs, board: Arc::new(crate::board::FactsCache::new()), events, default_realm, realms: RwLock::new(realms), shared, accounts, accounts_notice, sched_notice, sched, providers: Arc::new(providers), providers_notice, instance, sessions };
        let mut metas: Vec<(String, Option<String>, bool)> = Vec::new();
        let mut seen: Vec<crate::projects::Seen> = Vec::new();
        for entry in std::fs::read_dir(&dir)?.flatten() {
            let path = entry.path();
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else { continue };
            let Some(sid) = name.strip_suffix(".meta.json") else { continue };
            let Ok(text) = std::fs::read_to_string(&path) else { continue };
            let Ok(meta) = serde_json::from_str::<Meta>(&text) else { continue };
            if meta.sid != sid {
                continue;
            }
            let log = read_log(&session::log_path(&dir, sid));
            // The chat's own account's realm, or none (a provider chat; an account that is not available). A chat is never given another one.
            let realm = registry.realm_of_meta(&meta);
            let last_used = std::fs::metadata(session::log_path(&dir, sid)).and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis() as u64);
            seen.push(crate::projects::Seen { dir: meta.project_dir(), created: meta.created, last_used });
            metas.push((sid.to_owned(), meta.account.as_ref().map(|a| a.id.clone()), meta.provider.as_ref().is_some_and(|p| !p.login)));
            // The index is brought up to date before the session can emit anything of its own.
            if let Some(index) = realm.as_ref().and_then(|r| r.index.as_ref()) {
                index.catch_up(sid, &meta.cwd.to_string_lossy(), meta.created, log.clone());
            }
            let handle = session::spawn(Setup { costs: Some(registry.shared.costs.clone()), project_costs: Some(registry.project_costs.clone()), meta, bin: registry.bin.clone(), dir: dir.clone(), log, realm, mcp: registry.gate.clone(), providers: Some(registry.providers.clone()), settings: Some(registry.settings.clone()), trust: Some(registry.trust.clone()), instance: registry.instance.clone() });
            registry.sessions.lock().expect("registry lock").insert(sid.to_owned(), handle);
        }
        // Each realm's index keeps only its own account's chats: an entry of another account that got there is removed.
        for realm in registry.all_realms() {
            if let Some(index) = &realm.index {
                index.keep_only(metas.iter().filter(|(_, account, provider)| !provider && *account == realm.account).map(|(sid, _, _)| sid.clone()).collect());
            }
        }
        // The projects file is made once, from what is already there; no chat or settings file is touched.
        registry.projects.seed_if_new(&seen, &registry.defaults.used_folders());
        Ok(registry)
    }

    /// The projects the app knows (see `projects`).
    pub fn projects(&self) -> &crate::projects::ProjectStore {
        &self.projects
    }

    /// What a permission mode may be combined with, checked when the chat is made (and by the host before it is asked for): see
    /// the free function of the same name.
    pub fn check_mode(mode: PermMode, provider: bool, container: bool) -> Result<(), String> {
        check_mode(mode, provider, container)
    }

    /// Starts the `claude` of the chats that have a name (see `Meta::cli_name`), one after the other and at most `MAX_WARM` of them, the
    /// ones a person named first and each group newest first: a chat's name is the address other Claude Code sessions find it by, and
    /// that exists only while its process runs. Nothing is sent to a model. A chat that is left out here starts with its next message.
    pub async fn warm_named(&self) {
        let mut named: Vec<Info> = self.list().await.into_iter().filter(|i| i.meta.cli_name().is_some() && i.meta.provider.is_none() && !i.meta.container).collect();
        named.sort_by_key(|i| (!i.meta.named, std::cmp::Reverse(i.meta.created)));
        if named.len() > MAX_WARM {
            tracing::info!("{} chats have a name; the first {MAX_WARM} are started, the others start with their next message", named.len());
        }
        for info in named.into_iter().take(MAX_WARM) {
            if let Some(handle) = self.get(&info.meta.sid) {
                if let Err(error) = handle.warm().await {
                    tracing::warn!("could not start a named chat: {error}");
                }
            }
            tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        }
    }

    /// The chat's workbench (its contract, pins and guard settings): a new one when it has none.
    pub fn workbench_get(&self, sid: &str) -> Result<crate::workbench::Workbench, &'static str> {
        self.get(sid).ok_or("wb_err_gone")?;
        crate::workbench::store::load(&self.dir, sid)
    }

    /// Changes the chat's workbench and saves it; the new state. One change at a time (a read and a write must not interleave).
    pub fn workbench_apply(&self, sid: &str, op: crate::workbench::Op) -> Result<crate::workbench::Workbench, &'static str> {
        static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _held = LOCK.lock().unwrap_or_else(|p| p.into_inner());
        self.get(sid).ok_or("wb_err_gone")?;
        let mut wb = crate::workbench::store::load(&self.dir, sid)?;
        wb.apply(op)?;
        crate::workbench::store::save(&self.dir, sid, &wb)?;
        Ok(wb)
    }

    /// A change of the chat's team settings (team mode, the lead's effort, how much is delegated, a helper's model or effort): saved in its workbench, then the
    /// chat is told so a running idle `claude` starts again with them. A provider chat that does not use an account's login has no team.
    pub async fn team_apply(&self, sid: &str, op: crate::workbench::Op) -> Result<crate::workbench::Workbench, &'static str> {
        self.team_apply_many(sid, vec![op]).await
    }

    /// Several team changes at once (a card's save button): each is applied in turn, and the chat is told once, at the end, so a running
    /// idle `claude` is ended once and the transcript says the team as it now is. The first change that is refused stops the rest.
    pub async fn team_apply_many(&self, sid: &str, ops: Vec<crate::workbench::Op>) -> Result<crate::workbench::Workbench, &'static str> {
        use crate::workbench::Op;
        if ops.is_empty() || ops.iter().any(|op| !matches!(op, Op::SetTeam { .. } | Op::SetLeadEffort { .. } | Op::SetDelegation { .. } | Op::SetRole { .. })) {
            return Err("team_err_op");
        }
        let handle = self.get(sid).ok_or("wb_err_gone")?;
        if handle.info().await.is_some_and(|i| i.meta.container || i.meta.provider.as_ref().is_some_and(|p| !p.login)) {
            return Err("team_err_provider");
        }
        let mut last = None;
        for op in ops {
            last = Some(self.workbench_apply(sid, op)?);
        }
        let _ = handle.team_changed().await;
        last.ok_or("team_err_op")
    }

    /// A new session in `cwd`; the folder must exist and must not be `/` or the home folder itself.
    pub fn create(&self, cwd: &str, model: Option<String>, provider: Option<&str>) -> Result<SessionHandle, String> {
        self.create_in(cwd, model, provider, false, None)
    }

    /// As `create`; `container` runs the chat's `claude` in a container (needs a provider, and the runtime and image set).
    /// `account` is one of the extra accounts (None: the default one); a chat has an account or a provider, not both.
    pub fn create_in(&self, cwd: &str, model: Option<String>, provider: Option<&str>, container: bool, account: Option<&str>) -> Result<SessionHandle, String> {
        self.create_in_mode(cwd, model, provider, container, account, PermMode::Default)
    }

    /// As `create_in`, with the permission mode the chat's `claude` starts with (fixed for the chat's life; see `check_mode`).
    pub fn create_in_mode(&self, cwd: &str, model: Option<String>, provider: Option<&str>, container: bool, account: Option<&str>, mode: PermMode) -> Result<SessionHandle, String> {
        let path = Path::new(cwd);
        if !path.is_absolute() {
            return Err("the folder must be an absolute path".into());
        }
        if !is_safe_cwd(path) {
            return Err("that folder does not exist, or is / or the home folder".into());
        }
        let real = path.canonicalize().map_err(|e| e.to_string())?;
        let model = model.and_then(|m| clean_model(&m));
        // A chat is bound to its provider here and never changes it. It is kept out of the history index: that index is read by the
        // account's chats (search_history), and what a third party's endpoint wrote must not be carried over to them.
        let bound = match provider.filter(|id| !id.is_empty()) {
            Some(id) => Some(self.providers.get(id).ok_or("no such provider")?.reference()),
            None => None,
        };
        if container {
            let provider = bound.as_ref().ok_or("a container chat needs a provider")?;
            let settings = self.settings.get();
            if settings.container_runtime.is_none() || settings.container_image.is_none() {
                return Err("set the container runtime and image first".into());
            }
            crate::claude::container::project_allowed(&real, &self.dir, crate::platform::home_dir().as_deref(), std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).as_deref()).map_err(str::to_owned)?;
            if crate::providers::is_local_host(&provider.host) {
                return Err("an address on this computer cannot be reached from inside a container".into());
            }
        }
        check_mode(mode, bound.is_some(), container)?;
        let bound_account = self.account_of_new_chat(bound.as_ref(), account, container)?;
        let mut meta = session::new_meta(real, model, bound, container, bound_account);
        meta.permission_mode = mode;
        self.stamp_project(&mut meta);
        let realm = self.realm_of_meta(&meta);
        let text = serde_json::to_string_pretty(&meta).map_err(|e| e.to_string())?;
        crate::private::write(&session::meta_path(&self.dir, &meta.sid), &text).map_err(|e| e.to_string())?;
        let handle = session::spawn(Setup { costs: Some(self.shared.costs.clone()), project_costs: Some(self.project_costs.clone()), meta, bin: self.bin.clone(), dir: self.dir.clone(), log: Vec::new(), realm, mcp: self.gate.clone(), providers: Some(self.providers.clone()), settings: Some(self.settings.clone()), trust: Some(self.trust.clone()), instance: self.instance.clone() });
        self.sessions.lock().expect("registry lock").insert(handle.sid.clone(), handle.clone());
        Ok(handle)
    }

    /// Writes down which project a new chat belongs to; none when the projects file cannot take a new one.
    fn stamp_project(&self, meta: &mut Meta) {
        meta.project = self.projects.ensure(&meta.project_dir());
        if let Some(id) = &meta.project {
            self.projects.set_archived(id, false);
        }
    }

    /// A chat that runs on `codex` in the Codex account `account`, with the sandbox its commands run in (fixed for the chat's life; only the
    /// two the program offers for a chat, never one that skips every check) and the model it asks for (none: the account's default; it can be
    /// changed between turns). It has no provider, container, worktree, permission mode,
    /// notes, skills or history of its own, and nothing about it can start `claude` (see `Actor::claude_bin`).
    pub fn create_codex(&self, cwd: &str, account: &str, sandbox: crate::codex::engine::Sandbox, model: Option<String>, network: bool, approvals: crate::codex::engine::Approvals) -> Result<SessionHandle, String> {
        if model.as_deref().is_some_and(|m| !crate::codex::engine::valid_model(m)) {
            return Err("that is not a model name codex uses".into());
        }
        let path = Path::new(cwd);
        if !path.is_absolute() {
            return Err("the folder must be an absolute path".into());
        }
        if !is_safe_cwd(path) {
            return Err("that folder does not exist, or is / or the home folder".into());
        }
        let real = path.canonicalize().map_err(|e| e.to_string())?;
        let entry = self.accounts.get(account).ok_or("no such account")?;
        // The folder is looked at now, and the program must be there: a chat that could never run is not made.
        self.codex_home(account)?;
        crate::codex::bin(std::env::var_os("PATH").as_deref()).ok_or_else(crate::codex::not_found)?;
        let mut meta = session::new_meta(real, None, None, false, Some(AccountRef { id: entry.id.as_str().to_owned(), name: entry.name }));
        meta.engine = crate::codex::engine::Engine::Codex { thread_id: None, sandbox, model, network, effort: None, approvals };
        self.stamp_project(&mut meta);
        let text = serde_json::to_string_pretty(&meta).map_err(|e| e.to_string())?;
        crate::private::write(&session::meta_path(&self.dir, &meta.sid), &text).map_err(|e| e.to_string())?;
        let handle = session::spawn(Setup { costs: Some(self.shared.costs.clone()), project_costs: Some(self.project_costs.clone()), meta, bin: self.bin.clone(), dir: self.dir.clone(), log: Vec::new(), realm: None, mcp: None, providers: Some(self.providers.clone()), settings: Some(self.settings.clone()), trust: None, instance: self.instance.clone() });
        self.sessions.lock().expect("registry lock").insert(handle.sid.clone(), handle.clone());
        Ok(handle)
    }

    /// A chat made from a session of the `claude` command line program: its conversation (`history`) is written to the chat's log
    /// first, and `claude` is not started now: the first message resumes the session with `--resume`. The folder must be the one
    /// the CLI kept the session under, or the resume cannot find it.
    pub async fn import_cli(&self, cwd: &str, cli_id: &str, title: &str, account: Option<&str>, history: crate::cli_sessions::History) -> Result<SessionHandle, String> {
        self.import_inner(cwd, cli_id, title, account, history, None).await
    }

    async fn import_inner(&self, cwd: &str, cli_id: &str, title: &str, account: Option<&str>, history: crate::cli_sessions::History, carry: Option<Carry>) -> Result<SessionHandle, String> {
        let uuid_like = cli_id.len() == 36 && cli_id.bytes().all(|b| b == b'-' || b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
        if !uuid_like {
            return Err("not a session id".into());
        }
        let real = import_folder(cwd)?;
        // A session carried over to another account has the same id as the chat it came from; only an import is checked.
        for info in self.list().await.into_iter().filter(|_| carry.is_none()) {
            if info.meta.claude_session_id.as_deref() == Some(cli_id) || info.meta.imported_from.as_deref() == Some(cli_id) {
                return Err("that session is already imported".into());
            }
        }
        let bound_account = self.bind_account(account, false, false)?;
        let mut meta = session::new_meta(real, None, None, false, bound_account);
        meta.claude_session_id = Some(cli_id.to_owned());
        meta.imported_from = Some(cli_id.to_owned());
        meta.title = title.chars().take(60).collect();
        let source = carry.as_ref().map_or("claude-cli", |c| c.source);
        if let Some(c) = carry {
            meta.model = c.model;
            meta.permission_mode = c.permission_mode;
            meta.named = c.named;
            meta.handed = c.handed;
        }
        self.stamp_project(&mut meta);
        // The log is written first, then the meta: a chat has a meta only when its log is whole.
        let mut log: Vec<Envelope> = Vec::with_capacity(history.events.len() + 1);
        let first_ts = history.events.first().map_or(meta.created, |e| e.0);
        log.push(Envelope { v: 1, sid: meta.sid.clone(), seq: 1, ts: first_ts, kind: "imported".into(), data: serde_json::json!({"source": source, "total": history.total, "dropped": history.dropped}) });
        for (n, (ts, kind, data)) in history.events.into_iter().enumerate() {
            log.push(Envelope { v: 1, sid: meta.sid.clone(), seq: n as u64 + 2, ts, kind: kind.to_owned(), data });
        }
        let text: String = log.iter().filter_map(|e| serde_json::to_string(e).ok()).collect::<Vec<_>>().join("\n") + "\n";
        let log_file = session::log_path(&self.dir, &meta.sid);
        crate::private::write(&log_file, &text).map_err(|e| e.to_string())?;
        let meta_text = serde_json::to_string_pretty(&meta).map_err(|e| e.to_string());
        let wrote = meta_text.and_then(|t| crate::private::write(&session::meta_path(&self.dir, &meta.sid), &t).map_err(|e| e.to_string()));
        if let Err(error) = wrote {
            let _ = std::fs::remove_file(&log_file);
            return Err(error);
        }
        let realm = self.realm_of_meta(&meta);
        // As when the app starts: the account's history index is brought up to date before the chat can add to it.
        if let Some(index) = realm.as_ref().and_then(|r| r.index.as_ref()) {
            index.catch_up(&meta.sid, &meta.cwd.to_string_lossy(), meta.created, log.clone());
        }
        let handle = session::spawn(Setup { costs: Some(self.shared.costs.clone()), project_costs: Some(self.project_costs.clone()), meta, bin: self.bin.clone(), dir: self.dir.clone(), log, realm, mcp: self.gate.clone(), providers: Some(self.providers.clone()), settings: Some(self.settings.clone()), trust: Some(self.trust.clone()), instance: self.instance.clone() });
        self.sessions.lock().expect("registry lock").insert(handle.sid.clone(), handle.clone());
        Ok(handle)
    }

    /// A new chat of the other kind (Claude or Codex) in the same folder, with the words of this one to be put in its message box: the
    /// sessions themselves cannot be shared. Nothing is sent; the new chat has the rights picked for it (never skipping every check).
    /// `account` is a Codex account when the chat is a Claude one; else a Claude account (None: the default one).
    pub async fn switch_engine(&self, sid: &str, account: Option<&str>, rights: crate::engine_switch::SwitchRights, lang: crate::view::i18n::Lang) -> Result<(SessionHandle, String), String> {
        use crate::engine_switch::SwitchRights;
        let handle = self.get(sid).ok_or("no such chat")?;
        let info = handle.info().await.ok_or("no such chat")?;
        if info.state == session::State::Running || info.pending > 0 {
            return Err("a turn is running or a permission waits in this chat".into());
        }
        let meta = info.meta;
        if meta.provider.is_some() || meta.container || meta.worktree.is_some() {
            return Err("only a plain chat (no gateway, container or worktree) can be switched".into());
        }
        let codex = meta.engine.is_codex();
        match rights {
            SwitchRights::Claude(PermMode::Bypass) => return Err("skipping every check is only chosen in the new chat form".into()),
            SwitchRights::Claude(_) if codex => {}
            SwitchRights::Codex { .. } if !codex => {}
            _ => return Err("those rights are for the other kind of chat".into()),
        }
        let (log, _) = handle.subscribe(0).await.ok_or("no such chat")?;
        let text = crate::engine_switch::handoff_text(&log, &meta.title, if codex { "Codex" } else { "Claude" }, lang).ok_or("this chat has no words to carry yet")?;
        let cwd = meta.cwd.to_string_lossy();
        let account = account.filter(|a| !a.is_empty());
        let new = match rights {
            SwitchRights::Claude(mode) => self.create_in_mode(&cwd, None, None, false, account, mode)?,
            SwitchRights::Codex { sandbox, network, approvals } => self.create_codex(&cwd, account.ok_or("pick a Codex account")?, sandbox, None, network, approvals)?,
        };
        Ok((new, text))
    }

    /// A chat carried on under another account: the chat stays as it is (readable, under its own account) and a new chat of `account`
    /// (None: the default account) is made that shows the same conversation and resumes the same Claude session, whose file is copied
    /// to the other account's folder. Refused for a chat that has not had a turn, one that runs a turn, and provider, container and
    /// worktree chats. Whether the other account can still work is its own matter (its limits and its login).
    pub async fn continue_as(&self, sid: &str, account: Option<&str>) -> Result<SessionHandle, String> {
        let handle = self.get(sid).ok_or("no such chat")?;
        let info = handle.info().await.ok_or("no such chat")?;
        if info.state == session::State::Running || info.pending > 0 {
            return Err("a turn is running or a permission waits in this chat".into());
        }
        let meta = info.meta;
        if meta.provider.is_some() || meta.container || meta.worktree.is_some() {
            return Err("only a plain chat of a login account can be carried to another account".into());
        }
        let csid = meta.claude_session_id.clone().ok_or("this chat has not had a turn yet: make a new chat in the other account instead")?;
        // Read first: a chat whose workbench cannot be read is not carried over (its guard would come out as a default).
        let workbench = crate::workbench::store::load(&self.dir, &meta.sid).map_err(|key| format!("this chat's workbench cannot be read ({key})"))?;
        // One handover at a time: two of them could both pass the check below before either made its chat.
        static HANDOVER: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
        let _one_at_a_time = HANDOVER.lock().await;
        let target = account.filter(|a| !a.is_empty());
        let current = meta.account.as_ref().map(|a| a.id.as_str());
        if target == current {
            return Err("the chat already runs in that account".into());
        }
        self.bind_account(target, false, false)?;
        let home = crate::platform::home_dir();
        let default = crate::accounts::default_config_dir(std::env::var_os("CLAUDE_CONFIG_DIR").map(PathBuf::from).as_deref(), home.as_deref());
        let folder_of = |id: Option<&str>| -> Result<PathBuf, String> {
            match id {
                Some(id) => self.account_login(id).map(|found| found.0),
                None => default.clone().ok_or_else(|| "the default account's folder is not known".to_owned()),
            }
        };
        let (from, to) = (folder_of(current)?, folder_of(target)?);
        let cwd = meta.cwd.to_string_lossy().into_owned();
        // The other account may already carry this session (it was continued there before). Its chat has its own turns, so it is never
        // overwritten, with one exception that is checked: this chat was made from that chat, and that chat's session file is still what it was
        // when this one was made. Then this chat is simply ahead of it, and that chat is brought up to date (a fast-forward).
        let mut existing = None;
        for other in self.list().await {
            if other.meta.sid != meta.sid && other.meta.claude_session_id.as_deref() == Some(csid.as_str()) && other.meta.account.as_ref().map(|a| a.id.as_str()) == target {
                existing = Some(other);
            }
        }
        if let Some(older) = existing {
            return self.fast_forward(&handle, &meta, &workbench, older, (&from, &to), &cwd, &csid).await;
        }
        let parent_hash = crate::handover::fingerprint(&crate::handover::session_path(&from, &cwd, &csid));
        {
            let (cwd, csid, from, to) = (cwd.clone(), csid.clone(), from.clone(), to.clone());
            tokio::task::spawn_blocking(move || crate::handover::copy_session(&from, &to, &cwd, &csid)).await.map_err(|e| e.to_string())??;
        }
        // What the chat showed, taken from the app's own record of it (not from the session file: that one may be too big, and loses
        // images and tool cards). Kept to the tail that fits.
        let (log, _) = handle.subscribe(0).await.ok_or("no such chat")?;
        let mut events: Vec<(u64, &'static str, serde_json::Value)> = Vec::new();
        let mut bytes = 0usize;
        for e in log.iter().rev().filter(|e| e.kind == "user" || e.kind == "claude") {
            let mut data = e.data.clone();
            bytes += data.to_string().len();
            if bytes > (24 << 20) || events.len() >= 5000 {
                break;
            }
            data["imported"] = serde_json::Value::Bool(true);
            events.push((e.ts, if e.kind == "user" { "user" } else { "claude" }, data));
        }
        events.reverse();
        let total = log.iter().filter(|e| e.kind == "user" || e.kind == "claude").count();
        let history = crate::cli_sessions::History { total, dropped: total.saturating_sub(events.len()), events };
        let handed = parent_hash.map(|parent_hash| session::Handed { parent: meta.sid.clone(), parent_hash });
        let carry = Carry { model: meta.model.clone(), permission_mode: meta.permission_mode, named: meta.named, source: "account", handed };
        let made = self.import_inner(&cwd, &csid, &meta.title, target, history, Some(carry)).await?;
        // The guard settings, the contract and the pins go with the conversation: a chat that continues must not come out with a weaker guard.
        if let Err(key) = crate::workbench::store::save(&self.dir, &made.sid, &workbench) {
            let _ = self.delete(&made.sid).await;
            return Err(format!("the chat's workbench could not be carried over ({key}); nothing was made"));
        }
        Ok(made)
    }

    /// Coming back to an account that already has an older chat of this session: that chat is brought up to date with this one and
    /// returned, instead of a second chat being made. Only when this chat was made from it and its session file has not changed since.
    #[allow(clippy::too_many_arguments)]
    async fn fast_forward(&self, src: &SessionHandle, meta: &Meta, workbench: &crate::workbench::Workbench, older: Info, folders: (&Path, &Path), cwd: &str, csid: &str) -> Result<SessionHandle, String> {
        let (from, to) = folders;
        let reopen = "that account already has a chat of this session that is not an earlier state of this one; open it instead";
        let handed = meta.handed.as_ref().filter(|h| h.parent == older.meta.sid).ok_or(reopen)?;
        let target_file = crate::handover::session_path(to, cwd, csid);
        let still = {
            let file = target_file.clone();
            tokio::task::spawn_blocking(move || crate::handover::fingerprint(&file)).await.map_err(|e| e.to_string())?
        };
        if still != Some(handed.parent_hash) {
            return Err("that account's session has changed since this chat was made from it; open its chat instead".into());
        }
        if older.state == session::State::Running || older.pending > 0 {
            return Err("a turn is running or a permission waits in the older chat".into());
        }
        let older_handle = self.get(&older.meta.sid).ok_or("no such chat")?;
        // What this chat made on its own since it was carried over: the events that are not themselves taken over from another chat.
        let (log, _) = src.subscribe(0).await.ok_or("no such chat")?;
        let news: Vec<(u64, String, serde_json::Value)> = log.iter().filter(|e| (e.kind == "user" || e.kind == "claude") && e.data["imported"] != true).map(|e| (e.ts, e.kind.clone(), e.data.clone())).collect();
        // The older chat's process is ended first (it holds the old session in memory), then the file is replaced, then the events are added.
        older_handle.prepare().await?;
        {
            let (cwd, csid, from, to) = (cwd.to_owned(), csid.to_owned(), from.to_owned(), to.to_owned());
            tokio::task::spawn_blocking(move || crate::handover::replace_session(&from, &to, &cwd, &csid)).await.map_err(|e| e.to_string())??;
        }
        let parent_hash = crate::handover::fingerprint(&target_file).ok_or("the session file could not be read after it was placed")?;
        crate::workbench::store::save(&self.dir, &older.meta.sid, workbench).map_err(|key| format!("the chat's workbench could not be carried back ({key})"))?;
        older_handle.absorb(news, session::Handed { parent: meta.sid.clone(), parent_hash }).await?;
        Ok(older_handle)
    }

    /// A new session in its own git worktree: `cwd` must be a git project on a branch with a commit (not a worktree already). The chat's
    /// `cwd` is the new worktree on a new branch `tenrec/<sid>` made from the project's current commit. Returns the session and a note when the
    /// chat starts at the worktree's top because `cwd` was a folder inside the project. Nothing is left behind when it fails.
    pub async fn create_isolated(&self, cwd: &str, model: Option<String>, provider: Option<&str>, account: Option<&str>) -> Result<(SessionHandle, Option<&'static str>), String> {
        self.create_isolated_mode(cwd, model, provider, account, PermMode::Default).await
    }

    /// As `create_isolated`, with the permission mode the chat's `claude` starts with.
    pub async fn create_isolated_mode(&self, cwd: &str, model: Option<String>, provider: Option<&str>, account: Option<&str>, mode: PermMode) -> Result<(SessionHandle, Option<&'static str>), String> {
        let path = Path::new(cwd);
        if !path.is_absolute() {
            return Err("the folder must be an absolute path".into());
        }
        if !is_safe_cwd(path) {
            return Err("that folder does not exist, or is / or the home folder".into());
        }
        let model = model.filter(|m| !m.trim().is_empty() && m.len() <= 100 && m.chars().all(|c| c.is_ascii_alphanumeric() || "-_.:/[]".contains(c)));
        let bound = match provider.filter(|id| !id.is_empty()) {
            Some(id) => Some(self.providers.get(id).ok_or("no such provider")?.reference()),
            None => None,
        };
        check_mode(mode, bound.is_some(), false)?;
        let bound_account = self.account_of_new_chat(bound.as_ref(), account, false)?;
        let source = crate::worktree::inspect_source(path).await?;
        let home = crate::platform::home_dir();
        let root = crate::worktree::resolve_root(self.settings.get().worktree_root.as_deref(), home.as_deref(), &self.dir, &source.repo)?;
        let mut meta = session::new_meta(PathBuf::new(), model, bound, false, bound_account);
        meta.permission_mode = mode;
        let lock = crate::worktree::repo_lock(&source.repo);
        let _guard = lock.lock().await;
        let made = crate::worktree::create(&root, &source.repo, &meta.sid, &source.commit).await?;
        let branch = crate::worktree::branch_for(&meta.sid);
        meta.cwd = made.clone();
        let config_hash = match crate::worktree::fingerprint(&source.repo, &made).await {
            Ok(fingerprint) => fingerprint.hash,
            Err(error) => {
                crate::worktree::rollback(&source.repo, &made, &branch).await;
                return Err(error);
            }
        };
        meta.worktree = Some(crate::worktree::WorktreeRef { repo: source.repo.clone(), branch: branch.clone(), base_branch: source.branch, base_commit: source.commit, removed: false, root: Some(root.clone()), config_hash });
        self.stamp_project(&mut meta);
        let written = serde_json::to_string_pretty(&meta).map_err(|e| e.to_string()).and_then(|text| crate::private::write(&session::meta_path(&self.dir, &meta.sid), &text).map_err(|e| e.to_string()));
        if let Err(error) = written {
            crate::worktree::rollback(&source.repo, &made, &branch).await;
            return Err(error);
        }
        let realm = self.realm_of_meta(&meta);
        let handle = session::spawn(Setup { costs: Some(self.shared.costs.clone()), project_costs: Some(self.project_costs.clone()), meta, bin: self.bin.clone(), dir: self.dir.clone(), log: Vec::new(), realm, mcp: self.gate.clone(), providers: Some(self.providers.clone()), settings: Some(self.settings.clone()), trust: Some(self.trust.clone()), instance: self.instance.clone() });
        self.sessions.lock().expect("registry lock").insert(handle.sid.clone(), handle.clone());
        Ok((handle, source.below_top.then_some("below_top")))
    }

    /// Where a chat's worktree was made: the root it was made under (looked at again, nothing made), else the setting's value now.
    pub fn worktree_root(&self, repo: &Path, stored: Option<&Path>) -> Result<PathBuf, String> {
        let home = crate::platform::home_dir();
        match stored {
            Some(root) => crate::worktree::trusted_root(root, home.as_deref(), &self.dir, repo),
            None => crate::worktree::resolve_root(self.settings.get().worktree_root.as_deref(), home.as_deref(), &self.dir, repo),
        }
    }

    /// Ends every session's process and its children at once (the host is going away).
    pub fn kill_all(&self) {
        for handle in self.sessions.lock().expect("registry lock").values() {
            handle.kill();
        }
        if let Some((_, scheduler)) = &self.sched {
            scheduler.kill_all();
        }
    }

    pub fn providers(&self) -> Arc<ProviderStore> {
        self.providers.clone()
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn sched(&self) -> Option<(Arc<SchedStore>, Arc<Scheduler>)> {
        self.sched.clone()
    }

    /// The notes, skills and history of one account: None is the default account. An extra account that is not open is an error, and
    /// there is no fallback to the default account's: that would hand one account's data to a chat or page of another.
    pub fn realm(&self, account: Option<&str>) -> Result<Arc<Realm>, String> {
        match account {
            None => Ok(self.default_realm.clone()),
            Some(id) => self.realms.read().unwrap_or_else(|p| p.into_inner()).get(id).cloned().ok_or_else(|| "no such account".to_owned()),
        }
    }

    /// Every open realm, the default one first.
    pub fn all_realms(&self) -> Vec<Arc<Realm>> {
        let mut all = vec![self.default_realm.clone()];
        all.extend(self.realms.read().unwrap_or_else(|p| p.into_inner()).values().cloned());
        all
    }

    /// The realm a chat works in: its account's; none for a provider chat (which gets nothing of the account's side of the app) and
    /// for a chat whose account is not open.
    fn realm_of_meta(&self, meta: &Meta) -> Option<Arc<Realm>> {
        // A Codex chat has none, said here and not left to "its account has no realm".
        if meta.engine.is_codex() {
            return None;
        }
        // A chat of a provider that uses an account's login belongs to that account (its realm); any other provider chat has none.
        if meta.provider.as_ref().is_some_and(|p| !p.login) {
            return None;
        }
        self.realm(meta.account.as_ref().map(|a| a.id.as_str())).ok()
    }

    /// The account of a new chat. An ordinary chat has the one it was asked for (and no provider); a chat of a provider that uses an account's
    /// login runs in THAT account (the provider's own; another one asked for is refused) and never in a container.
    fn account_of_new_chat(&self, provider: Option<&crate::providers::ProviderRef>, account: Option<&str>, container: bool) -> Result<Option<AccountRef>, String> {
        let Some(bound) = provider.filter(|p| p.login) else { return self.bind_account(account, provider.is_some(), container) };
        if container {
            return Err("a provider that uses an account's login cannot run in a container".into());
        }
        let login_account = self.providers.get(&bound.id).and_then(|p| p.login_account);
        if let Some(asked) = account.filter(|a| !a.is_empty()) {
            if Some(asked) != login_account.as_deref() {
                return Err("a chat of a provider that uses an account's login runs in that account only".into());
            }
        }
        self.bind_account(login_account.as_deref(), false, false)
    }

    /// The account a new chat is bound to, checked: it must exist and be open, and cannot be mixed with a provider or a container.
    fn bind_account(&self, account: Option<&str>, has_provider: bool, container: bool) -> Result<Option<AccountRef>, String> {
        let Some(id) = account.filter(|id| !id.is_empty()) else { return Ok(None) };
        if has_provider || container {
            return Err("a chat is of an account or of a provider, not both".into());
        }
        let entry = self.accounts.get(id).ok_or("no such account")?;
        // Said before the realm is looked for: a Codex account has none, and "no such account" would be the wrong reason.
        match entry.kind {
            crate::accounts::AccountKind::Claude => {}
            crate::accounts::AccountKind::Codex => return Err("this is a Codex account: in this version a chat runs only in a Claude account".into()),
        }
        if self.realm(Some(id))?.is_retired() {
            return Err("this account is being removed".into());
        }
        Ok(Some(AccountRef { id: entry.id.as_str().to_owned(), name: entry.name }))
    }

    /// The limits `claude` reported for each account (the default one under "").
    pub fn usage(&self) -> &crate::usage::UsageStore {
        &self.shared.usage
    }

    /// What the chats cost, by day, account and provider.
    pub fn project_costs(&self) -> &crate::costs::ProjectCosts {
        &self.project_costs
    }

    pub fn costs(&self) -> &crate::costs::CostStore {
        &self.shared.costs
    }

    /// Asks the program for the account's usage now (`/usage`, which it answers itself; see `usage_cli`) and keeps what it says as the
    /// stream's events are kept. `account` None (or empty) is the default login. Ok(changed); the Err is a word for the page: `busy` (one
    /// is running), `soon` (one ran a minute ago), `failed` (the program did not answer, or the account has no Claude login),
    /// `unreadable` (it answered, and nothing in it was understood: the stored numbers stay).
    pub async fn refresh_usage(&self, account: Option<&str>) -> Result<bool, &'static str> {
        let account = account.filter(|a| !a.is_empty());
        // The account is looked at first: an id that is none must not take a place among the asks that are held.
        let (dir, env) = match account {
            Some(id) => self.account_login(id).map_err(|_| "failed")?,
            None => (crate::accounts::default_claude_cwd(), EnvPlan::default()),
        };
        let now = crate::now_ms();
        let _held = self.shared.usage.begin_probe(account.unwrap_or_default(), now).map_err(|skip| match skip {
            crate::usage::Skip::Busy => "busy",
            crate::usage::Skip::Soon => "soon",
        })?;
        // One program at a time for the whole app: each run starts the program's own start-up hooks, and several accounts asked together
        // would be several of those at once (the person's security software may take notice of the burst).
        static ONE_AT_A_TIME: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);
        let _turn = ONE_AT_A_TIME.acquire().await.map_err(|_| "failed")?;
        let text = crate::usage_cli::ask(&self.bin, &dir, &env).await.map_err(|error| {
            tracing::warn!("the usage could not be asked: {error}");
            "failed"
        })?;
        let info = crate::usage_cli::to_info(&text, crate::now_ms() / 1000, &chrono::Local).ok_or("unreadable")?;
        // The account may have been removed while the program was answering: its numbers must not come back.
        if let Some(id) = account {
            if self.accounts.get(id).is_none() || self.realm(Some(id)).map_or(true, |r| r.is_retired()) {
                return Err("failed");
            }
        }
        Ok(self.shared.usage.record(account, &info, crate::now_ms()))
    }

    pub fn accounts(&self) -> Arc<AccountStore> {
        self.accounts.clone()
    }

    pub fn bin(&self) -> &str {
        &self.bin
    }

    /// Adds an extra account: its folders, its entry in the accounts file and, for a Claude login, its own empty notes, skills and history.
    pub fn add_account(&self, name: &str, kind: crate::accounts::AccountKind) -> Result<crate::accounts::Account, String> {
        let account = self.accounts.add(name, kind, crate::now_ms())?;
        if !kind.has_realm() {
            return Ok(account);
        }
        match open_account_realm(&self.dir, &account.id, &self.shared) {
            Ok(realm) => {
                self.realms.write().unwrap_or_else(|p| p.into_inner()).insert(account.id.as_str().to_owned(), realm);
                Ok(account)
            }
            Err(error) => {
                let _ = self.accounts.remove_entry(account.id.as_str());
                let _ = std::fs::remove_dir(crate::accounts::config_dir(&self.dir, &account.id));
                let _ = std::fs::remove_dir(crate::accounts::stores_dir(&self.dir, &account.id));
                Err(error)
            }
        }
    }

    /// Where an extra account's login lives and the environment its `claude` runs with, after looking at the folder again.
    pub fn account_login(&self, id: &str) -> Result<(PathBuf, EnvPlan), String> {
        let entry = self.accounts.get(id).ok_or("no such account")?;
        match entry.kind {
            crate::accounts::AccountKind::Claude => {}
            crate::accounts::AccountKind::Codex => return Err("this is a Codex account; it has no Claude login".into()),
        }
        let home = crate::platform::home_dir();
        let default = crate::accounts::default_config_dir(std::env::var_os("CLAUDE_CONFIG_DIR").map(PathBuf::from).as_deref(), home.as_deref());
        let real = crate::accounts::check_dir(&crate::accounts::config_dir(&self.dir, &entry.id), &self.dir.join("accounts"), default.as_deref())?;
        let env = crate::claude::env::account_plan(&crate::claude::env::inherited_names(), &real);
        Ok((real, env))
    }

    /// Where a Codex account's login lives (its `CODEX_HOME`), after looking at the folder again. An account of another kind is refused.
    pub fn codex_home(&self, id: &str) -> Result<PathBuf, String> {
        let entry = self.accounts.get(id).ok_or("no such account")?;
        match entry.kind {
            crate::accounts::AccountKind::Codex => {}
            crate::accounts::AccountKind::Claude => return Err("this is not a Codex account".into()),
        }
        crate::accounts::check_dir(&crate::accounts::config_dir(&self.dir, &entry.id), &self.dir.join("accounts"), crate::accounts::default_home_of(entry.kind).as_deref())
    }

    /// The models the program lists for a Codex account (`model/list`): by a short `codex app-server` of its own, with the account's folder as
    /// its `CODEX_HOME`, kept ten minutes per account (a failure is not kept). The list depends on the account.
    /// The model menu of a Claude chat (no program is started for it).
    pub fn claude_menu(&self, meta: &crate::session::Meta) -> crate::claude::models::Menu {
        let shared = !meta.container && meta.provider.as_ref().is_none_or(|p| p.login);
        let list = crate::claude::models::for_chat(&self.dir, meta.account.as_ref().map(|a| a.id.as_str()), &meta.sid, shared);
        crate::claude::models::menu(list.as_deref(), meta.model.as_deref(), meta.effort.as_deref())
    }

    pub async fn codex_models(&self, account: &str) -> Result<Vec<crate::codex::engine::CodexModel>, String> {
        if let Some(list) = self.codex_models_cached(account) {
            return Ok(list);
        }
        let cache = model_cache();
        let key = format!("{}/{account}", self.dir.display());
        // A list that could not be had a moment ago is not asked for again at once (each ask is a program of its own).
        if model_failures().lock().expect("model failure lock").get(&key).is_some_and(|at| at.elapsed() < std::time::Duration::from_secs(60)) {
            return Err("the model list could not be had a moment ago; try again in a minute".into());
        }
        let home = self.codex_home(account)?;
        let bin = crate::codex::bin(std::env::var_os("PATH").as_deref()).ok_or_else(crate::codex::not_found)?;
        let python_off = self.settings.get().python_utf8_off;
        let env = crate::claude::env::with_child_defaults(crate::codex::plan(&crate::claude::env::inherited_names(), &home), &|name| std::env::var_os(name), cfg!(windows), python_off);
        let list = match crate::claude::process::ClaudeProcess::list_codex_models(&bin, &env, &self.dir, std::time::Duration::from_secs(30)).await {
            Ok(list) => list,
            Err(message) => {
                model_failures().lock().expect("model failure lock").insert(key, std::time::Instant::now());
                return Err(message);
            }
        };
        cache.lock().expect("model cache lock").insert(key, (std::time::Instant::now(), list.clone()));
        Ok(list)
    }

    /// The models `codex_models` has kept for the account (no program is started): none when it was not asked for lately.
    pub fn codex_models_cached(&self, account: &str) -> Option<Vec<crate::codex::engine::CodexModel>> {
        let key = format!("{}/{account}", self.dir.display());
        let cache = model_cache().lock().expect("model cache lock");
        cache.get(&key).filter(|(at, _)| at.elapsed() < std::time::Duration::from_secs(600)).map(|(_, list)| list.clone())
    }

    /// A Codex account has no notes or history to take with it: its login is dropped through the program (best effort) and its folder is
    /// removed. Its chats stay readable, as a Claude account's do; a turn can no longer start in them (the folder is looked at at every
    /// turn). Returns what could not be cleaned up.
    async fn delete_codex_account(&self, id: &str) -> Result<Vec<&'static str>, String> {
        let typed = crate::accounts::AccountId::parse(id).ok_or("no such account")?;
        // What was kept of the account's models goes with it (a login to another plan would otherwise show the old list).
        let key = format!("{}/{id}", self.dir.display());
        model_cache().lock().expect("model cache lock").remove(&key);
        model_failures().lock().expect("model failure lock").remove(&key);
        // As for a Claude account: not while a turn runs in one of its chats (its login and conversation would go from under the program).
        // A turn that starts in the moments between this look and the removal finds its folder gone at its next start; not closed further.
        if self.list().await.iter().any(|info| info.state == crate::session::State::Running && info.meta.account.as_ref().is_some_and(|a| a.id == id)) {
            return Err("a turn is running in a chat of this account; stop it first".into());
        }
        let mut warnings = Vec::new();
        let path_var = std::env::var_os("PATH");
        match (self.codex_home(id), crate::codex::bin(path_var.as_deref()).and_then(|b| b.to_str().map(str::to_owned))) {
            (Ok(home), Some(bin)) => {
                let env = crate::codex::plan(&crate::claude::env::inherited_names(), &home);
                if crate::codex::logout(&bin, &home, &env).await.is_err() {
                    warnings.push("logout_failed");
                }
            }
            _ => warnings.push("logout_failed"),
        }
        self.accounts.remove_entry(id)?;
        self.shared.usage.forget(id);
        self.shared.costs.forget(id);
        self.project_costs.forget_account(id);
        let default = crate::accounts::default_home_of(crate::accounts::AccountKind::Codex);
        // Looked at again: only the real, private folder this app made is removed, never what a link points to.
        match crate::accounts::check_dir(&crate::accounts::config_dir(&self.dir, &typed), &self.dir.join("accounts"), default.as_deref()) {
            Ok(real) => {
                if std::fs::remove_dir_all(&real).is_err() {
                    warnings.push("folder_left");
                }
            }
            Err(_) => warnings.push("folder_left"),
        }
        Ok(warnings)
    }

    /// Removes an extra account together with its notes, skills, history and login. Its chats stay readable but can no longer be
    /// started (they are told to make a new chat). Refused while one of them is running a turn. Returns what could not be cleaned up.
    pub async fn delete_account(&self, id: &str) -> Result<Vec<&'static str>, String> {
        let typed = crate::accounts::AccountId::parse(id).ok_or("no such account")?;
        let entry = self.accounts.get(id).ok_or("no such account")?;
        if entry.kind == crate::accounts::AccountKind::Codex {
            return self.delete_codex_account(id).await;
        }
        let realm = self.realms.read().unwrap_or_else(|p| p.into_inner()).get(id).cloned();
        // Retired before anything is looked at: a chat that starts from now on, and every worker, is refused by the flag, which the
        // chats of the account (they hold the realm) and its workers see; taking the realm out of the map would not reach them.
        if let Some(realm) = &realm {
            realm.set_retired(true);
        }
        let bound: Vec<Info> = self.list().await.into_iter().filter(|i| i.meta.account.as_ref().map(|a| a.id.as_str()) == Some(id)).collect();
        if bound.iter().any(|i| i.state == session::State::Running) {
            if let Some(realm) = &realm {
                realm.set_retired(false);
            }
            return Err("a turn is running in a chat of this account; stop it first".into());
        }
        self.realms.write().unwrap_or_else(|p| p.into_inner()).remove(id);
        for info in &bound {
            if let Some(handle) = self.get(&info.meta.sid) {
                handle.stop();
            }
        }
        // The processes are given a moment to end before their folder is taken away (a dying `claude` may still write there). A chat
        // that never started one stays idle, so this ends by its time limit.
        for _ in 0..30 {
            let mut all_ended = true;
            for info in &bound {
                if let Some(now) = match self.get(&info.meta.sid) {
                    Some(handle) => handle.info().await,
                    None => None,
                } {
                    all_ended &= matches!(now.state, session::State::Exited { .. });
                }
            }
            if all_ended {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
        if let Some(index) = realm.as_ref().and_then(|r| r.index.as_ref()) {
            index.flush();
        }
        let mut warnings = Vec::new();
        match self.account_login(id) {
            Ok((dir, env)) => {
                if crate::accounts::logout(&self.bin, &dir, &env).await.is_err() {
                    warnings.push("logout_failed");
                }
            }
            Err(_) => warnings.push("logout_failed"),
        }
        if let Err(error) = self.accounts.remove_entry(id) {
            if let Some(realm) = realm {
                realm.set_retired(false);
                self.realms.write().unwrap_or_else(|p| p.into_inner()).insert(id.to_owned(), realm);
            }
            return Err(error);
        }
        drop(realm);
        self.shared.usage.forget(id);
        self.shared.costs.forget(id);
        self.project_costs.forget_account(id);
        let home = crate::platform::home_dir();
        let default = crate::accounts::default_config_dir(std::env::var_os("CLAUDE_CONFIG_DIR").map(PathBuf::from).as_deref(), home.as_deref());
        for (parent, leaf) in [("accounts", crate::accounts::config_dir(&self.dir, &typed)), ("stores", crate::accounts::stores_dir(&self.dir, &typed))] {
            // Looked at again: only the real, private folder this app made is removed, never what a link points to.
            match crate::accounts::check_dir(&leaf, &self.dir.join(parent), default.as_deref()) {
                Ok(real) => {
                    if std::fs::remove_dir_all(&real).is_err() {
                        warnings.push("folder_left");
                    }
                }
                Err(_) => warnings.push("folder_left"),
            }
        }
        Ok(warnings)
    }

    pub fn settings(&self) -> Arc<SettingsStore> {
        self.settings.clone()
    }

    pub fn gate(&self) -> Option<Arc<McpGate>> {
        self.gate.clone()
    }

    /// Remembers what a chat made from the new-chat form was made with, for the next form of the same project. Not for a chat on a provider
    /// or in a container (not put on a third party or in a box by what was chosen last time), and never the mode that skips every check.
    /// `asked` is the folder the form was made for (a worktree chat may have been made from a subfolder of its repository: the next form for
    /// that subfolder must find it); without it, or when it is not a folder that is there, the chat's project is used.
    pub fn remember_defaults(&self, meta: &Meta, asked: Option<&str>) {
        // Nor a Codex chat: it has no model or permission mode to remember, and a Claude form must not be filled from it.
        if meta.provider.is_some() || meta.container || meta.engine.is_codex() {
            return;
        }
        let asked = asked.map(std::path::Path::new).filter(|p| p.is_absolute()).and_then(crate::project_defaults::key_of);
        let key = asked.or_else(|| crate::project_defaults::key_of(&meta.project_dir())).unwrap_or_else(|| meta.project_key());
        let used = crate::now_ms();
        let entry = crate::project_defaults::Entry {
            model: meta.model.clone(),
            account: meta.account.as_ref().map(|a| a.id.clone()),
            permission: Some(meta.permission_mode.name().to_owned()),
            worktree: meta.worktree.is_some(),
            used,
        }
        .cleaned();
        self.defaults.record_at(&key, entry.clone(), used);
        // Only the chat's own project is made. A worktree chat made from a subfolder stays in the old file alone: a project made for
        // that subfolder would be an empty row in the sidebar.
        self.projects.ensure(&meta.project_dir());
        if let Some(id) = self.projects.resolve(std::path::Path::new(&key)) {
            self.projects.set_defaults(&id, entry);
        }
    }

    /// The folders the person made chats in lately, newest first, for the new-chat form (see `view::new_form::recent_projects`): worked out from
    /// the chats' own records, so chats that were imported or continued in another account count too; a folder that is gone is left out.
    pub async fn recent_projects(&self) -> Vec<String> {
        let chats: Vec<(String, u64)> = self.list().await.into_iter().map(|info| (info.meta.project_key(), info.meta.created)).collect();
        crate::view::new_form::recent_projects(chats, crate::view::new_form::RECENT, |folder| std::path::Path::new(folder).is_dir())
    }

    /// What the form starts with for the folder `cwd` (see `project_defaults::form_json`); `found: false` for a folder that is not there, not
    /// absolute, or never made a chat from the form.
    /// `account` is the account the form has selected, for the trust it reports (`Some(None)` is the default account); without it, the account the
    /// remembered settings name.
    pub fn project_defaults(&self, cwd: &str, account: Option<Option<&str>>) -> serde_json::Value {
        let path = std::path::Path::new(cwd);
        let key = path.is_absolute().then(|| crate::project_defaults::key_of(path)).flatten();
        let entry = key
            .and_then(|key| crate::project_defaults::newer(self.projects.defaults_of(path), self.defaults.get(&key)))
            .map(crate::project_defaults::Entry::cleaned);
        // Whether a trust is remembered for the folder, for the account the form has selected.
        let account = account.unwrap_or_else(|| entry.as_ref().and_then(|e| e.account.as_deref()));
        let trusted = self.trusted(cwd, account);
        crate::project_defaults::form_json(cwd, entry, |id| self.accounts.get(id).is_some_and(|a| a.kind.has_realm()), trusted)
    }

    /// Whether a trust is remembered for the project folder `cwd` as the account `account` (None: the default one).
    pub fn trusted(&self, cwd: &str, account: Option<&str>) -> bool {
        let path = std::path::Path::new(cwd);
        path.is_absolute() && crate::project_defaults::key_of(path).is_some_and(|key| self.trust.has(account, &key))
    }

    /// New-chat defaults set on the project's own page. Written to both files, like the ones a new chat leaves (0.1.10 reads only the
    /// old one). False when the folder is not there.
    pub fn set_project_defaults(&self, dir: &str, mut entry: crate::project_defaults::Entry) -> bool {
        let path = std::path::Path::new(dir);
        let Some(key) = path.is_absolute().then(|| crate::project_defaults::key_of(path)).flatten() else { return false };
        // The account is chosen on the new-chat form: the remembered one is kept, also when it is not usable right now.
        entry.account = crate::project_defaults::newer(self.projects.defaults_of(path), self.defaults.get(&key)).and_then(|e| e.account);
        entry.used = crate::now_ms();
        let entry = entry.cleaned();
        self.defaults.record_at(&key, entry.clone(), entry.used);
        if let Some(id) = self.projects.ensure(path) {
            self.projects.set_defaults(&id, entry);
        }
        true
    }

    /// Forgets what was trusted for the project folder `cwd` as the account `account` (None: the default one): new chats there ask again.
    /// Chats already made keep what they were told.
    pub fn forget_trust(&self, cwd: &str, account: Option<&str>) -> bool {
        let path = std::path::Path::new(cwd);
        path.is_absolute() && crate::project_defaults::key_of(path).is_some_and(|key| self.trust.forget(account, &key))
    }

    pub fn get(&self, sid: &str) -> Option<SessionHandle> {
        self.sessions.lock().expect("registry lock").get(sid).cloned()
    }

    /// Every session, newest first.
    /// Deletes a chat for good (see `SessionHandle::remove`); the history index of its account forgets it too.
    pub async fn delete(&self, sid: &str) -> Result<(), String> {
        let handle = self.get(sid).ok_or("no such session")?;
        let meta = handle.info().await.ok_or("the session is gone")?.meta;
        handle.remove().await?;
        crate::workbench::store::remove(&self.dir, sid);
        crate::attachments::remove_all(&self.dir, sid);
        self.sessions.lock().expect("registry lock").remove(sid);
        if let Some(index) = self.realm_of_meta(&meta).and_then(|r| r.index.clone()) {
            let account = meta.account.as_ref().map(|a| a.id.clone());
            let keep: std::collections::HashSet<String> = self.list().await.into_iter().filter(|i| i.meta.provider.is_none() && i.meta.account.as_ref().map(|a| a.id.clone()) == account).map(|i| i.meta.sid).collect();
            index.keep_only(keep);
        }
        Ok(())
    }

    /// The lines of the board, one for every chat that is listed (an archived chat only while it works or waits). Answers at once from what
    /// the chats and the cache hold; a worktree whose facts are old is looked at in the background (a few at a time, never while the board
    /// is not being asked for), and the next call shows what was found. `force`: look again at every worktree (not oftener than every few
    /// seconds for one chat).
    pub async fn board(self: &Arc<Self>, force: bool) -> Vec<crate::board::Row> {
        use crate::board::{row, Key, Now};
        let now = crate::now_ms();
        self.board.asked(now);
        let handles: Vec<SessionHandle> = self.sessions.lock().expect("registry lock").values().cloned().collect();
        // Asked together: a chat that is busy writing its log answers late, and then its last answer stands in.
        let answers = futures_util::future::join_all(handles.iter().map(|h| async {
            match tokio::time::timeout(crate::board::SNAP_WAIT, h.board()).await {
                Ok(Some(snap)) => {
                    self.board.remember(&snap);
                    Some((h.clone(), snap))
                }
                Ok(None) => None,
                Err(_) => self.board.recall(&h.sid).map(|snap| (h.clone(), snap)),
            }
        }))
        .await;
        let known: std::collections::HashSet<String> = handles.iter().map(|h| h.sid.clone()).collect();
        self.board.keep_only(&known);
        let mut rows = Vec::new();
        for (handle, snap) in answers.into_iter().flatten() {
            let meta = &snap.info.meta;
            let running = matches!(snap.info.state, session::State::Running);
            let shown = crate::view::panels::listed(&crate::view::panels::Mark { account: meta.account.as_ref().map(|a| a.id.clone()), running, pending: snap.info.pending, archived: meta.archived, shared: meta.engine.is_codex() }, false, false);
            // Only a chat that is shown is looked at (a hidden archived chat costs no git).
            if let Some(wt) = meta.worktree.as_ref().filter(|w| !w.removed && shown) {
                let key = Key { config_hash: wt.config_hash.clone(), removed: false, cwd: meta.cwd.clone() };
                let n = Now { at: now, running, last_ts: snap.counters.last_ts, key: &key };
                if let Some(flight) = self.board.begin(&meta.sid, &n, force) {
                    tokio::spawn(look_at(self.clone(), handle.clone(), meta.clone(), key.clone(), running, snap.counters.last_ts, flight));
                }
            }
            if shown {
                let wt = self.board.view(&meta.sid, now);
                rows.push(row(&snap, wt, now));
            }
        }
        rows.sort_by(|a, b| b.created.cmp(&a.created).then_with(|| a.sid.cmp(&b.sid)));
        rows
    }

    /// One look at a worktree (see `board`): the same steps as the check a person asks for in the chat, in the same order (removed, root,
    /// `verify` with the settings check, `facts`), and never without the project's lock: a merge or a removal under way is not disturbed.
    async fn look(&self, meta: &Meta) -> crate::board::Outcome {
        use crate::board::{Last, Merge, Outcome, WtRow};
        let failed = || Outcome::Done(WtRow::of(Merge::Failed), Last::Failed);
        let Some(wt) = meta.worktree.as_ref().filter(|w| !w.removed) else { return failed() };
        let lock = crate::worktree::repo_lock(&wt.repo);
        let Ok(_guard) = lock.try_lock() else { return Outcome::Busy };
        let Ok(root) = self.worktree_root(&wt.repo, wt.root.as_deref()) else { return failed() };
        match crate::worktree::verify(meta, &root, true).await {
            Ok(owned) => match crate::worktree::facts(&owned).await {
                Ok(facts) => Outcome::Done(WtRow::from_facts(&facts), Last::Facts),
                Err(_) => failed(),
            },
            Err(code) if code == "not_owned" => {
                if crate::worktree::can_forget(meta, &root).await {
                    Outcome::Done(WtRow::of(Merge::Gone), Last::Facts)
                } else {
                    Outcome::Done(WtRow::of(Merge::UnsafeOwner), Last::Unsafe)
                }
            }
            Err(code) if code == "config_changed" => Outcome::Done(WtRow::of(Merge::UnsafeConfig), Last::Unsafe),
            Err(_) => failed(),
        }
    }

    pub async fn list(&self) -> Vec<Info> {
        let handles: Vec<SessionHandle> = self.sessions.lock().expect("registry lock").values().cloned().collect();
        let mut all = Vec::new();
        for handle in handles {
            if let Some(info) = handle.info().await {
                all.push(info);
            }
        }
        all.sort_by_key(|s| std::cmp::Reverse(s.meta.created));
        all
    }
}

/// The background look at one worktree: waits its turn (a few at a time), gives up when the board is no longer asked for, stops after a
/// while, and keeps what it found only if the chat is still the one it looked at (not removed, same settings hash).
async fn look_at(registry: Arc<Registry>, handle: SessionHandle, meta: Meta, key: crate::board::Key, running: bool, last_ts: u64, flight: crate::board::Flight) {
    use crate::board::{Last, Merge, Now, Outcome, WtRow};
    let _flight = flight;
    let cache = registry.board.clone();
    // First the turn in the project's own line (so a project's chats do not take every permit while they wait), then a permit.
    let Some(repo) = meta.worktree.as_ref().map(|w| w.repo.clone()) else { return };
    let gate = cache.gate(&repo);
    let _turn = gate.lock().await;
    let Ok(_permit) = cache.permits.acquire().await else { return };
    if cache.abandoned(crate::now_ms()) {
        return;
    }
    let outcome = match tokio::time::timeout(crate::board::REFRESH_LIMIT, registry.look(&meta)).await {
        Ok(outcome) => outcome,
        Err(_) => Outcome::Done(WtRow::of(Merge::Failed), Last::Failed),
    };
    let same = handle.info().await.is_some_and(|i| i.meta.cwd == key.cwd && i.meta.worktree.as_ref().is_some_and(|w| !w.removed && w.config_hash == key.config_hash));
    if same {
        cache.finish(&meta.sid, &Now { at: crate::now_ms(), running, last_ts, key: &key }, outcome);
    }
}

/// Opens one extra account's realm after looking at both of its folders again: they must be the private, real folders this app made.
fn open_account_realm(data: &Path, id: &crate::accounts::AccountId, shared: &Shared) -> Result<Arc<Realm>, String> {
    let home = crate::platform::home_dir();
    let default = crate::accounts::default_config_dir(std::env::var_os("CLAUDE_CONFIG_DIR").map(PathBuf::from).as_deref(), home.as_deref());
    let config = crate::accounts::check_dir(&crate::accounts::config_dir(data, id), &data.join("accounts"), default.as_deref())?;
    let stores = crate::accounts::check_dir(&crate::accounts::stores_dir(data, id), &data.join("stores"), default.as_deref())?;
    let env = crate::claude::env::account_plan(&crate::claude::env::inherited_names(), &config);
    Ok(Realm::open(Some(id.as_str().to_owned()), &stores, env, shared))
}

/// Where the MCP socket goes: the data folder when its path fits a Unix socket (108 bytes), else the user's runtime folder.
fn socket_path(dir: &Path) -> Option<PathBuf> {
    // Windows: a named pipe with a new random name each run, open to this user and the system only (see `mcp_host`).
    if cfg!(windows) {
        return Some(PathBuf::from(format!(r"\\.\pipe\tenrec-{}", crate::random_hex(16))));
    }
    let here = dir.join("mcp.sock");
    if here.as_os_str().len() <= 100 {
        return Some(here);
    }
    let runtime = PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR")?);
    // The same data folder always gets the same name, so runs do not leave a socket each.
    let hash = dir.to_string_lossy().bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3));
    let there = runtime.join(format!("tenrec-{hash:016x}.sock"));
    (there.as_os_str().len() <= 100).then_some(there)
}

/// The events of a chat's log, one per line. A line that cannot be read (a write cut short can leave half a line, even in the middle of a
/// letter) is skipped and every other line is kept; one bad line never costs the chat its history.
fn read_log(path: &Path) -> Vec<Envelope> {
    let Ok(bytes) = std::fs::read(path) else { return Vec::new() };
    bytes.split(|b| *b == b'\n').filter_map(|raw| log_event(&String::from_utf8_lossy(raw))).collect()
}

/// One log line as an event. A torn tail that the next event was written straight after is not a line of its own: the event after it is
/// found by where an event begins (`{"v":`, the first field of an event; inside the text of one it is escaped).
fn log_event(line: &str) -> Option<Envelope> {
    if let Ok(event) = serde_json::from_str::<Envelope>(line) {
        return Some(event);
    }
    line.rmatch_indices("{\"v\":").find_map(|(at, _)| serde_json::from_str::<Envelope>(&line[at..]).ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn log_line(seq: u64, text: &str) -> String {
        serde_json::to_string(&session::Envelope { v: 1, sid: "s".into(), seq, ts: 1, kind: "user".into(), data: serde_json::json!({"text": text}) }).unwrap()
    }

    fn seqs(path: &Path) -> Vec<u64> {
        read_log(path).iter().map(|e| e.seq).collect()
    }

    #[test]
    fn a_torn_utf8_tail_keeps_every_good_line() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("s.jsonl");
        let mut bytes = format!("{}\n{}\n", log_line(1, "a"), log_line(2, "한글")).into_bytes();
        let torn = log_line(3, "한글");
        // Cut in the middle of the first Korean letter: the tail is not valid UTF-8.
        bytes.extend_from_slice(&torn.as_bytes()[..torn.find('한').unwrap() + 1]);
        std::fs::write(&path, bytes).unwrap();
        assert_eq!(seqs(&path), [1, 2]);
    }

    #[test]
    fn a_glued_line_keeps_the_event_after_it() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("s.jsonl");
        let torn = log_line(2, "한글");
        let torn = &torn[..torn.find('한').unwrap() + 3];
        std::fs::write(&path, format!("{}\n{torn}{}\n{}\n", log_line(1, "a"), log_line(3, "c"), log_line(4, "d"))).unwrap();
        assert_eq!(seqs(&path), [1, 3, 4]);
    }

    #[test]
    fn unparsable_lines_in_the_middle_are_skipped() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("s.jsonl");
        std::fs::write(&path, format!("{}\nnot json\n\n{{\"v\":1}}\n{}\n", log_line(1, "a"), log_line(2, "b"))).unwrap();
        assert_eq!(seqs(&path), [1, 2]);
        assert!(read_log(&dir.path().join("missing.jsonl")).is_empty());
    }

    #[test]
    fn the_data_folder_is_named_tenrec_and_a_folder_of_the_first_name_is_kept_where_it_is() {
        let home = tempfile::tempdir().unwrap();
        let share = home.path().join(".local").join("share");
        assert_eq!(data_dir_in(None, home.path()), share.join("tenrec"), "nothing exists yet: the new name");
        std::fs::create_dir_all(share.join("smart-workbench-app")).unwrap();
        assert_eq!(data_dir_in(None, home.path()), share.join("smart-workbench-app"), "a folder of the first name is used, not moved");
        std::fs::create_dir_all(share.join("tenrec")).unwrap();
        assert_eq!(data_dir_in(None, home.path()), share.join("tenrec"), "once the new one exists it wins");
        assert_eq!(data_dir_in(Some(PathBuf::from("/chosen")), home.path()), PathBuf::from("/chosen"), "a folder named by the person always wins");
    }
}
