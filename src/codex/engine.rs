//! What a chat that runs on `codex` (instead of `claude`) is: its kind kept in the chat's file, and the driver of one turn, which talks to
//! `codex app-server` and turns what it says into the lines a Claude chat's log holds, so the one transcript and the one list of changed
//! files show both kinds of chat.
//!
//! Measured with codex-cli 0.156.1. One `codex app-server` process (JSON-RPC, one JSON object per line on stdin and stdout) runs one turn
//! and is ended by closing its stdin (exit 0): `initialize`, then the notification `initialized`, then `thread/start` or `thread/resume`
//! (both take the sandbox, which `resume` does apply, and `excludeTurns`, without which `resume` answers with the whole history in one line),
//! then `turn/start` with the person's message. `fileChange` items carry the diff of every file (`codex exec --json` carries none); a file
//! written by a shell command is no `fileChange` and has no diff in either. The thread's token usage is cumulative and is sent again at
//! `resume` under the earlier turn's id, so a turn's use is the sum of the `last` of the updates that carry its own id.
//!
//! The end of a turn is the one unreliable thing: `thread/status/changed` to `idle` comes first and `turn/completed` comes only when the
//! server next receives a request (40 s of silence brought nothing; any request brought it with its answer). So at `idle` the driver sends a
//! harmless request, waits a short grace for `turn/completed`, and ends the turn without it when it does not come. Either way the turn's
//! result is written and stdin is closed, and the chat is busy until the program has exited (see `Actor::codex_exited`).
//!
//! The driver does no input or output: it is given lines and the time and says what to show, what to write and when to look again.
//! Nothing here starts a program, and nothing here can name `claude`.
use std::collections::{BTreeMap, HashMap, HashSet};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// How far a Codex chat's commands may reach. There is no third kind: skipping every check is not offered, and a stored name that is none
/// of these is an error, never another sandbox.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Sandbox {
    /// Reads only: nothing is written anywhere (the safe start, and what a chat made before a choice existed would get).
    #[default]
    #[serde(rename = "read-only")]
    ReadOnly,
    /// May write in the chat's folder (and the program's own temporary places), nowhere else.
    #[serde(rename = "workspace-write")]
    WorkspaceWrite,
}

impl Sandbox {
    /// The modes in the order a picker lists them.
    pub const ALL: [Sandbox; 2] = [Sandbox::ReadOnly, Sandbox::WorkspaceWrite];

    /// The program's name for it.
    pub fn name(self) -> &'static str {
        match self {
            Sandbox::ReadOnly => "read-only",
            Sandbox::WorkspaceWrite => "workspace-write",
        }
    }

    /// Exactly one of the two names.
    pub fn parse(text: &str) -> Option<Sandbox> {
        Sandbox::ALL.into_iter().find(|s| s.name() == text)
    }
}

/// Whether the program may ask this app before it runs something outside the chat's sandbox. `never` (the start): it never asks, and what
/// the sandbox forbids simply fails. `on-request`: it asks, and the person answers in the window: an accepted question runs that one command
/// or change **without the sandbox** (measured: writes and the network are then not limited), so it is chosen when the chat is made.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Approvals {
    #[default]
    #[serde(rename = "never")]
    Never,
    #[serde(rename = "on-request")]
    OnRequest,
}

impl Approvals {
    /// The program's name for it.
    pub fn name(self) -> &'static str {
        match self {
            Approvals::Never => "never",
            Approvals::OnRequest => "on-request",
        }
    }

    pub fn is_never(&self) -> bool {
        *self == Approvals::Never
    }
}

/// What a question of the program is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AskKind {
    /// A shell command to run outside the sandbox.
    Command,
    /// A change of files the sandbox would not let it make.
    FileChange,
}

/// A question of the program that the person answers: what is to be done, told from the program's own request and its earlier item.
#[derive(Debug, Clone, PartialEq)]
pub struct CodexAsk {
    /// This app's name for the question (the program's own id is kept in the driver).
    pub key: String,
    pub kind: AskKind,
    pub command: Option<String>,
    pub cwd: Option<String>,
    pub reason: Option<String>,
    /// The files of a change, and the start of its diff.
    pub paths: Vec<String>,
    pub diff: String,
}

/// The program a chat runs on, fixed when the chat is made. A chat file without the field is a Claude chat, and a Claude chat's file never
/// gets one (so an older app reads it as before).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "program", rename_all = "lowercase")]
pub enum Engine {
    #[default]
    Claude,
    Codex {
        /// The program's id of the conversation, known after the first turn began. Checked by `valid_thread` before it is ever passed on.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        thread_id: Option<String>,
        sandbox: Sandbox,
        /// The model the chat asked for, from the program's own list (`model/list`); none is the account's own default, and the program
        /// is then not told one. The program keeps the model it was last given for the conversation, so going back to the default means
        /// naming the default model (the window does). Checked by `valid_model` before it is ever sent.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        model: Option<String>,
        /// Whether the commands may reach the network (chosen when the chat is made, like the sandbox; off is the safe start). Measured:
        /// off makes `curl` fail to resolve a host in both sandboxes, on makes it work, and a read-only chat stays unable to write.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        network: bool,
        /// The reasoning effort the chat asks for (from the model's list; none: the model's own default and the program is not told one).
        /// Like the model it is kept by the program for the conversation, so the default is named too once there is one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        effort: Option<String>,
        /// Whether the program may ask for something outside the sandbox (chosen when the chat is made; never is the start).
        #[serde(default, skip_serializing_if = "Approvals::is_never")]
        approvals: Approvals,
    },
}

impl Engine {
    pub fn is_claude(&self) -> bool {
        matches!(self, Engine::Claude)
    }

    pub fn is_codex(&self) -> bool {
        matches!(self, Engine::Codex { .. })
    }
}

/// A thread id as the program makes them (letters, digits and `-`, at most 64, and not starting with `-`): anything else is never sent.
pub fn valid_thread(id: &str) -> bool {
    (1..=64).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') && id.as_bytes()[0] != b'-'
}

/// A model name as the program lists them (ASCII letters, digits and `-`, `.`, `_`, at most 64, starting with a letter or digit): anything
/// else is never sent. The name only ever goes through the protocol, never a command line.
pub fn valid_model(name: &str) -> bool {
    (1..=64).contains(&name.len()) && name.as_bytes()[0].is_ascii_alphanumeric() && name.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_'))
}

/// A reasoning effort as the program names them (`low`, `medium`, `high`, `xhigh`, `max`, `ultra`...: lowercase letters, 2 to 12): any other
/// word is never sent. Which of them a model takes is the program's list (`CodexModel::efforts`), which grows with its models.
pub fn valid_effort(name: &str) -> bool {
    (2..=12).contains(&name.len()) && name.bytes().all(|b| b.is_ascii_lowercase())
}

/// One model of the program's list (what `model/list` gives for the account).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodexModel {
    pub id: String,
    pub label: String,
    /// The account's default (the one a chat with no model uses).
    pub default: bool,
    /// The reasoning efforts the model takes, and the one it uses when none is asked for (empty / none when the list does not say).
    pub efforts: Vec<String>,
    pub default_effort: Option<String>,
}

/// The lines that ask the program for its models: the start, then `model/list` (id 2).
pub fn list_requests() -> Vec<String> {
    vec![
        request(ID_INITIALIZE, "initialize", json!({"clientInfo": {"name": CLIENT_NAME, "title": CLIENT_NAME, "version": env!("CARGO_PKG_VERSION")}})),
        json!({"method": "initialized"}).to_string(),
        request(2, "model/list", json!({})),
    ]
}

/// What one line of the program's answer says about the models: `None` for a line that is not the answer to `model/list`, `Some(Err)` when
/// the program refused it, else the models it lists (the hidden ones and names that are not valid left out, the default first).
pub fn read_list(line: &str) -> Option<Result<Vec<CodexModel>, String>> {
    let value: Value = serde_json::from_str(line.trim()).ok()?;
    if value.get("method").is_some() || value["id"].as_u64() != Some(2) {
        return None;
    }
    if let Some(error) = value.get("error").filter(|e| !e.is_null()) {
        return Some(Err(error["message"].as_str().map(clean).filter(|m| !m.is_empty()).unwrap_or_else(|| "codex refused the request".to_owned())));
    }
    let mut models: Vec<CodexModel> = value["result"]["data"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|m| m["hidden"] != true)
        .filter_map(|m| {
            let id = m["model"].as_str().or_else(|| m["id"].as_str()).filter(|id| valid_model(id))?;
            let label: String = m["displayName"].as_str().map(clean).filter(|l| !l.is_empty()).unwrap_or_else(|| id.to_owned()).chars().take(60).collect();
            let efforts: Vec<String> = m["supportedReasoningEfforts"].as_array().into_iter().flatten().filter_map(|e| e["reasoningEffort"].as_str().or_else(|| e.as_str())).filter(|e| valid_effort(e)).map(str::to_owned).collect();
            let default_effort = m["defaultReasoningEffort"].as_str().filter(|e| valid_effort(e)).map(str::to_owned);
            Some(CodexModel { id: id.to_owned(), label, default: m["isDefault"] == true, efforts, default_effort })
        })
        .collect();
    models.sort_by_key(|m| !m.default);
    Some(Ok(models))
}

/// The command line of one turn (after the program's name). Nothing about the chat is in it: the folder, the sandbox, the thread and the
/// message all go through the protocol.
pub fn app_server_args() -> Vec<String> {
    vec!["app-server".to_owned()]
}

/// The waits of a turn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Timing {
    /// After `idle`, how long `turn/completed` is waited for before the turn is ended without it.
    pub grace: Duration,
    /// How long the three answers of the start (`initialize`, the thread, `turn/start`) may take (the program starts its MCP servers first).
    pub handshake: Duration,
    /// After the turn's result, how long the program may take to exit once its stdin is closed.
    pub exit: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        Self { grace: Duration::from_secs(2), handshake: Duration::from_secs(60), exit: Duration::from_secs(5) }
    }
}

/// What the program is told of this app (it ends up in the program's own user agent): a plain name, no product or person.
const CLIENT_NAME: &str = "app-client";
const ID_INITIALIZE: u64 = 1;
const ID_THREAD: u64 = 2;
const ID_TURN: u64 = 3;
const ID_FLUSH: u64 = 4;

/// The most of a command's output kept in a card.
const OUTPUT_CHARS: usize = 30_000;
/// The most of an error's words kept.
const ERROR_CHARS: usize = 2000;
/// A file's diff bigger than this is not turned into lines (the file is still listed).
const MAX_DIFF_BYTES: usize = 8 * 1024 * 1024;

/// How long streamed pieces (the answer's words, a command's output, a reasoning summary) are held to be given out together, and how much
/// of them at most: a program that talks fast is not a flood of events for the chat's window (and a slow reader of its stream may lose
/// what the log keeps).
const LIVE_HOLD: Duration = Duration::from_millis(150);
const LIVE_BYTES: usize = 2048;

/// What a streamed piece is part of.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Live {
    Text,
    Think,
    /// The output of the command whose card has this id.
    Out(String),
}

/// What an item of the turn said it is, kept for the question about it.
#[derive(Debug, Clone, Default)]
struct Seen {
    command: Option<String>,
    cwd: Option<String>,
    paths: Vec<String>,
    diff: String,
    /// Something of it could not be shown whole (too long, a control character, too many files): it is never asked about.
    unshowable: bool,
}

/// The longest command, folder or path a question shows, and the most files and diff it tells. What the person is asked to allow is shown
/// whole or not asked at all: a longer one, or one with a control character (which a window would show as something else), is declined.
const ASK_TEXT: usize = 2000;
const ASK_FILES: usize = 20;
const ASK_DIFF: usize = 4000;

/// Text that can be shown as it is: not too long, no control character but a line break and a tab, and no invisible one (a right-to-left
/// override, a zero-width space: the same test the window uses to write such a character out, so a page that does not is no worse off).
fn showable(text: &str) -> bool {
    text.chars().count() <= ASK_TEXT && !text.chars().any(|c| c.is_control() && c != '\n' && c != '\t') && crate::workbench::risk::reveal_invisible(text) == text
}

/// How many questions may wait at once, and how many items are remembered for them.
const MAX_ASKS: usize = 16;
const MAX_SEEN: usize = 64;

/// Streamed pieces of one kind, held until they are given out together.
#[derive(Debug)]
struct Held {
    live: Live,
    text: String,
    since: Instant,
}

/// What the driver gives the chat.
#[derive(Debug, Clone, PartialEq)]
pub enum Out {
    /// The conversation's id, to be kept in the chat's file.
    Thread(String),
    /// A line in the shape of a Claude chat's log (`protocol::parse_line` reads it).
    Line(String),
    /// The program asks something and waits for the answer (`Driver::answer`).
    Ask(CodexAsk),
    /// A question is no longer waiting (it was answered elsewhere, or the turn ended).
    AskGone(String),
}

/// What one input (or the clock) makes the driver do.
#[derive(Debug, Default, PartialEq)]
pub struct Step {
    /// To show, in order.
    pub outs: Vec<Out>,
    /// To write to the program's stdin, in order, one JSON object each.
    pub write: Vec<String>,
    /// Close stdin after the writes (the turn has its result; the program ends on it).
    pub close: bool,
    /// When to call `tick` if nothing comes before.
    pub deadline: Option<Instant>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    /// `initialize` is sent.
    Init,
    /// The thread's request is sent.
    Thread,
    /// `turn/start` is sent.
    TurnStart,
    Running,
    /// The thread went idle: `turn/completed` is waited for until the time.
    Draining(Instant),
    /// The result is made; nothing more is looked at.
    Done,
}

#[derive(Debug, Default, Clone, Copy)]
struct Usage {
    input: u64,
    cached: u64,
    output: u64,
}

/// One line the program sent, by what it is.
enum Incoming {
    Response { id: u64, result: Value, error: Option<(i64, String)> },
    /// The program asks something of this app.
    Request { id: Value, method: String, params: Value },
    Note { method: String, params: Value },
    Other,
}

fn classify(line: &str) -> Incoming {
    let Ok(mut value) = serde_json::from_str::<Value>(line.trim()) else { return Incoming::Other };
    let method = value["method"].as_str().map(str::to_owned);
    match (method, value.get("id").cloned()) {
        (Some(method), Some(id)) => Incoming::Request { id, method, params: value["params"].take() },
        (Some(method), None) => Incoming::Note { method, params: value["params"].take() },
        (None, Some(id)) => {
            let Some(id) = id.as_u64() else { return Incoming::Other };
            let error = value.get("error").filter(|e| !e.is_null()).map(|e| (e["code"].as_i64().unwrap_or(0), e["message"].as_str().map(clean).unwrap_or_default()));
            Incoming::Response { id, result: value["result"].take(), error }
        }
        (None, None) => Incoming::Other,
    }
}

fn request(id: u64, method: &str, params: Value) -> String {
    json!({"id": id, "method": method, "params": params}).to_string()
}

/// Drives one turn: the program's start, the turn's items, its end.
pub struct Driver {
    turn: u64,
    cwd: String,
    sandbox: Sandbox,
    thread: Option<String>,
    prompt: String,
    model: Option<String>,
    network: bool,
    effort: Option<String>,
    approvals: Approvals,
    /// The questions that wait for an answer: this app's key and the program's own request id.
    asks: Vec<(String, Value)>,
    ask_seq: u32,
    /// What the commands and changes of this turn are, as their items told (a change's question carries no files of its own).
    seen: HashMap<String, Seen>,
    /// Pictures this turn's message carries: files the app saved itself (never a path a person gave), told to the program by path.
    images: Vec<String>,
    timing: Timing,
    phase: Phase,
    began: Instant,
    handshake_by: Instant,
    thread_id: Option<String>,
    turn_id: Option<String>,
    /// The turn itself has begun (an idle before that is the thread's own, from when it was opened).
    started: bool,
    shown: HashSet<String>,
    last_text: Option<String>,
    final_text: Option<String>,
    last_error: Option<String>,
    /// The latest report of any kind, retried or not: the words for a system error that comes with none of its own.
    last_note: Option<String>,
    /// The thread went to `systemError`: the turn is over, and its words may still come (the program holds them like `turn/completed`).
    system_error: bool,
    usage: Usage,
    last_total: Option<u64>,
    ignored: BTreeMap<String, u32>,
    held: Option<Held>,
    /// What each command said, as it came (at most `OUTPUT_CHARS` of it): the card's output when its completed item has none.
    said: HashMap<String, String>,
    /// A reasoning summary is being streamed, and has text already (a new part then starts after a blank line).
    think: Option<bool>,
}

impl Driver {
    /// `turn` is any number that differs between the turns of a chat (item ids may start again, so it is part of every id this makes);
    /// `thread` is the conversation to continue (checked here) or none for a first turn.
    pub fn new(turn: u64, cwd: &str, sandbox: Sandbox, thread: Option<&str>, prompt: String, timing: Timing) -> Result<Self, String> {
        if let Some(id) = thread {
            if !valid_thread(id) {
                return Err("the conversation's id is not one the program makes".into());
            }
        }
        let now = Instant::now();
        Ok(Self {
            turn,
            cwd: cwd.to_owned(),
            sandbox,
            thread: thread.map(str::to_owned),
            prompt,
            model: None,
            network: false,
            effort: None,
            approvals: Approvals::Never,
            asks: Vec::new(),
            ask_seq: 0,
            seen: HashMap::new(),
            images: Vec::new(),
            timing,
            phase: Phase::Init,
            began: now,
            handshake_by: now,
            thread_id: None,
            turn_id: None,
            started: false,
            shown: HashSet::new(),
            last_text: None,
            final_text: None,
            last_error: None,
            last_note: None,
            system_error: false,
            usage: Usage::default(),
            last_total: None,
            ignored: BTreeMap::new(),
            held: None,
            said: HashMap::new(),
            think: None,
        })
    }

    /// The model the turn asks for (none: the program is not told one). Refused here when it is not a name the program makes.
    pub fn with_model(mut self, model: Option<&str>) -> Result<Self, String> {
        if let Some(name) = model {
            if !valid_model(name) {
                return Err("the model is not a name the program makes".into());
            }
        }
        self.model = model.map(str::to_owned);
        Ok(self)
    }

    /// Whether the program may ask for something outside the sandbox (it then says so before it does it).
    pub fn with_approvals(mut self, approvals: Approvals) -> Self {
        self.approvals = approvals;
        self
    }

    /// The person's answer to a question (`CodexAsk::key`): one line to the program, yes or no and nothing else (no "for the session", no
    /// rule to remember: the program's other answers are never sent). Nothing for a question that is not waiting.
    pub fn answer(&mut self, key: &str, accept: bool, _now: Instant) -> Step {
        let mut step = Step::default();
        if self.phase != Phase::Done {
            if let Some(at) = self.asks.iter().position(|(k, _)| k == key) {
                let (_, id) = self.asks.remove(at);
                step.write.push(json!({"id": id, "result": {"decision": if accept { "accept" } else { "decline" }}}).to_string());
            }
        }
        step.deadline = self.deadline();
        step
    }

    /// The pictures of the message, as the files the app saved for them. A path that is not plain text (or holds a control character) is refused.
    pub fn with_images(mut self, images: &[std::path::PathBuf]) -> Result<Self, String> {
        let mut list = Vec::new();
        for path in images {
            match path.to_str().filter(|p| !p.is_empty() && !p.chars().any(char::is_control)) {
                Some(text) => list.push(text.to_owned()),
                None => return Err("a picture's path is not plain text".into()),
            }
        }
        self.images = list;
        Ok(self)
    }

    /// The reasoning effort the turn asks for (none: the program is not told one). Refused here when it is not a word the program makes.
    pub fn with_effort(mut self, effort: Option<&str>) -> Result<Self, String> {
        if effort.is_some_and(|e| !valid_effort(e)) {
            return Err("the reasoning effort is not a word the program makes".into());
        }
        self.effort = effort.map(str::to_owned);
        Ok(self)
    }

    /// Whether the commands of the turn may reach the network.
    pub fn with_network(mut self, network: bool) -> Self {
        self.network = network;
        self
    }

    /// Whether the turn's result has been made.
    pub fn ended(&self) -> bool {
        self.phase == Phase::Done
    }

    /// The first write of the turn.
    pub fn start(&mut self, now: Instant) -> Step {
        self.began = now;
        self.handshake_by = now + self.timing.handshake;
        self.phase = Phase::Init;
        let params = json!({"clientInfo": {"name": CLIENT_NAME, "title": CLIENT_NAME, "version": env!("CARGO_PKG_VERSION")}});
        let mut step = Step { write: vec![request(ID_INITIALIZE, "initialize", params)], ..Step::default() };
        step.deadline = self.deadline();
        step
    }

    fn deadline(&self) -> Option<Instant> {
        let phase = match self.phase {
            Phase::Init | Phase::Thread | Phase::TurnStart => Some(self.handshake_by),
            Phase::Draining(until) => Some(until),
            Phase::Running | Phase::Done => None,
        };
        let held = self.held.as_ref().map(|h| h.since + LIVE_HOLD);
        match (phase, held) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        }
    }

    /// A streamed piece of `live`: held with the ones before it of the same kind, given out when enough came, when something else comes
    /// (`flush`) or when `LIVE_HOLD` has passed (`tick`).
    fn stream(&mut self, live: Live, text: &str, now: Instant, step: &mut Step) {
        if text.is_empty() {
            return;
        }
        if self.held.as_ref().is_some_and(|h| h.live != live) {
            self.flush(step);
        }
        let held = self.held.get_or_insert_with(|| Held { live, text: String::new(), since: now });
        held.text.push_str(text);
        if held.text.len() >= LIVE_BYTES {
            self.flush(step);
        }
    }

    /// What is held, as the line that tells it (these lines are not kept in the chat's log: only what the finished item says is).
    fn flush(&mut self, step: &mut Step) {
        let Some(held) = self.held.take() else { return };
        let event = match held.live {
            Live::Text => json!({"type": "content_block_delta", "delta": {"type": "text_delta", "text": held.text}}),
            Live::Think => json!({"type": "content_block_delta", "delta": {"type": "thinking_delta", "thinking": held.text}}),
            Live::Out(id) => json!({"type": "tool_output_delta", "tool_use_id": id, "text": held.text}),
        };
        step.outs.push(Out::Line(json!({"type": "stream_event", "event": event, "parent_tool_use_id": null, "engine": "codex"}).to_string()));
    }

    pub fn feed(&mut self, line: &str, now: Instant) -> Step {
        let mut step = Step::default();
        if self.phase != Phase::Done {
            match classify(line) {
                Incoming::Response { id, result, error } => self.response(id, result, error, &mut step),
                Incoming::Request { id, method, params } => self.server_request(id, &method, &params, &mut step),
                Incoming::Note { method, params } => self.note(&method, &params, now, &mut step),
                Incoming::Other => {}
            }
        }
        step.deadline = self.deadline();
        step
    }

    /// The clock reached the deadline the last step gave.
    pub fn tick(&mut self, now: Instant) -> Step {
        let mut step = Step::default();
        if self.held.as_ref().is_some_and(|h| now >= h.since + LIVE_HOLD) {
            self.flush(&mut step);
        }
        match self.phase {
            Phase::Draining(until) if now >= until => {
                // `idle` and no `turn/completed`: the turn is over; an error the program reported and did not retry is how it went.
                match self.last_error.clone() {
                    Some(words) => self.end_failed(&mut step, words),
                    None if self.system_error => {
                        let words = self.last_note.clone().unwrap_or_else(|| "codex reported a system error".to_owned());
                        self.end_failed(&mut step, words);
                    }
                    None => self.end_ok(&mut step),
                }
            }
            Phase::Init | Phase::Thread | Phase::TurnStart if now >= self.handshake_by => {
                self.end_error(&mut step, "error", "codex app-server did not answer in time; this codex may be too old for it, update it".to_owned());
            }
            _ => {}
        }
        step.deadline = self.deadline();
        step
    }

    /// The program ended (`code` None: this app ended it, `stopped`). Gives the error result of a turn that never finished; nothing for one
    /// that did.
    pub fn finish(&mut self, code: Option<i32>, stopped: bool, stderr_tail: &str) -> Vec<Out> {
        if self.phase == Phase::Done {
            return Vec::new();
        }
        let before_turn = matches!(self.phase, Phase::Init | Phase::Thread | Phase::TurnStart);
        let mut step = Step::default();
        if stopped {
            self.end_error(&mut step, "error_during_execution", "stopped".to_owned());
            return step.outs;
        }
        let said = self.last_error.clone().unwrap_or_else(|| clean(stderr_tail.trim().chars().rev().take(500).collect::<Vec<_>>().into_iter().rev().collect::<String>().as_str()));
        let status = code.map_or_else(|| "no code".to_owned(), |c| format!("code {c}"));
        let what = if before_turn { "codex app-server ended before the turn started (this codex may be too old for it, update it)" } else { "codex ended without finishing the turn" };
        let message = if said.is_empty() { format!("{what} ({status})") } else { format!("{what} ({status}): {said}") };
        self.end_error(&mut step, "error", message);
        step.outs
    }

    /// What was left out, once: the kinds of things the program reported that this chat does not show (no words of theirs).
    pub fn ignored_note(&self) -> Option<String> {
        if self.ignored.is_empty() {
            return None;
        }
        let list: Vec<String> = self.ignored.iter().map(|(kind, n)| format!("{kind}×{n}")).collect();
        Some(format!("codex: not shown: {}", list.join(", ")))
    }

    fn skip(&mut self, kind: &str) {
        let kind: String = kind.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-' | '/' | ':')).take(60).collect();
        if !kind.is_empty() {
            *self.ignored.entry(kind).or_default() += 1;
        }
    }

    fn response(&mut self, id: u64, result: Value, error: Option<(i64, String)>, step: &mut Step) {
        let expected = match self.phase {
            Phase::Init => ID_INITIALIZE,
            Phase::Thread => ID_THREAD,
            Phase::TurnStart => ID_TURN,
            _ => return,
        };
        if id != expected {
            return;
        }
        if let Some((code, words)) = error {
            let message = match (id, code) {
                (_, -32601) => format!("this codex build has no usable app-server (update codex): {words}"),
                (ID_THREAD, _) => format!("codex could not open the conversation: {words}"),
                _ => format!("codex app-server refused the request: {words}"),
            };
            self.end_error(step, "error", message);
            return;
        }
        match id {
            ID_INITIALIZE => {
                step.write.push(json!({"method": "initialized"}).to_string());
                let mut params = json!({
                    "cwd": self.cwd, "approvalPolicy": self.approvals.name(), "sandbox": self.sandbox.name(),
                    // The account's own settings must not widen the sandbox the chat was made with.
                    "config": {"sandbox_workspace_write": {"network_access": self.network, "writable_roots": []}},
                });
                if let Some(model) = &self.model {
                    params["model"] = json!(model);
                }
                let method = match &self.thread {
                    Some(id) => {
                        params["threadId"] = json!(id);
                        // Without it the answer holds the whole history of the thread in one line.
                        params["excludeTurns"] = json!(true);
                        "thread/resume"
                    }
                    None => "thread/start",
                };
                step.write.push(request(ID_THREAD, method, params));
                self.phase = Phase::Thread;
            }
            ID_THREAD => {
                let Some(thread) = result["thread"]["id"].as_str().filter(|id| valid_thread(id)).map(str::to_owned) else {
                    self.end_error(step, "error", "codex gave a conversation id this app does not accept".to_owned());
                    return;
                };
                step.outs.push(Out::Thread(thread.clone()));
                step.outs.push(Out::Line(json!({"type": "system", "subtype": "init", "model": "codex", "cwd": self.cwd, "engine": "codex"}).to_string()));
                // The pictures first, then the words (none when there are none: a message of pictures alone is asked about as it is).
                let mut input: Vec<Value> = self.images.iter().map(|path| json!({"type": "localImage", "path": path})).collect();
                if !self.prompt.is_empty() {
                    input.push(json!({"type": "text", "text": self.prompt}));
                }
                let mut turn = json!({"threadId": thread, "input": input});
                if let Some(model) = &self.model {
                    turn["model"] = json!(model);
                }
                // The effort asked for, and the summaries of the reasoning (what the window shows of it; the program keeps no summary for
                // the conversation, so it is asked for at every turn).
                turn["summary"] = json!("auto");
                if let Some(effort) = &self.effort {
                    turn["effort"] = json!(effort);
                }
                // A read-only chat's network is the turn's own policy (the thread's config above is for the workspace-write one): still no writes.
                if self.network && self.sandbox == Sandbox::ReadOnly {
                    turn["sandboxPolicy"] = json!({"type": "readOnly", "networkAccess": true});
                }
                step.write.push(request(ID_TURN, "turn/start", turn));
                self.thread_id = Some(thread);
                self.phase = Phase::TurnStart;
            }
            _ => {
                if self.turn_id.is_none() {
                    self.turn_id = result["turn"]["id"].as_str().map(str::to_owned);
                }
                self.phase = Phase::Running;
            }
        }
    }

    /// What this app answers when the program asks it something. A chat made to ask shows the two questions it can answer (a command or a
    /// change outside the sandbox) to the person, and answers only when told; everything else, and every question of a chat that never asks
    /// (the policy `never`: none is expected), is declined at once: never yes unasked, and never no answer, which would leave the turn waiting.
    fn server_request(&mut self, id: Value, method: &str, params: &Value, step: &mut Step) {
        let kind = match method {
            "item/commandExecution/requestApproval" => Some(AskKind::Command),
            "item/fileChange/requestApproval" => Some(AskKind::FileChange),
            _ => None,
        };
        // A chat made to ask: the person is told what is to be done and answers. What cannot be told (no command, no file) or is not this
        // turn's, or comes when too many wait, is declined at once: nothing is allowed that was not shown.
        if let (Some(kind), Approvals::OnRequest) = (kind, self.approvals) {
            if self.live() && self.mine(params) && self.asks.len() < MAX_ASKS {
                if let Some(ask) = self.ask_about(kind, params) {
                    self.asks.push((ask.key.clone(), id));
                    step.outs.push(Out::Ask(ask));
                    return;
                }
            }
        }
        let reply = match method {
            "item/commandExecution/requestApproval" | "item/fileChange/requestApproval" => json!({"id": id, "result": {"decision": "decline"}}),
            "mcpServer/elicitation/request" => json!({"id": id, "result": {"action": "decline"}}),
            "applyPatchApproval" | "execCommandApproval" => json!({"id": id, "result": {"decision": "denied"}}),
            _ => json!({"id": id, "error": {"code": -32601, "message": "not supported by this client"}}),
        };
        step.write.push(reply.to_string());
        self.skip(&format!("asked:{method}"));
    }

    /// The question for the person, made from the program's request and what its item said; none when it cannot be told what is to be done.
    fn ask_about(&mut self, kind: AskKind, params: &Value) -> Option<CodexAsk> {
        let seen = params["itemId"].as_str().and_then(|id| self.seen.get(id)).cloned().unwrap_or_default();
        // The program's words about why are only words; but what would run (the command, the folder) is shown as it is or not asked about.
        let text = |v: &Value| v.as_str().map(clean).filter(|t| !t.is_empty());
        let exact = |v: &Value| v.as_str().filter(|t| !t.is_empty()).map(str::to_owned);
        let (own_command, own_cwd) = (exact(&params["command"]), exact(&params["cwd"]));
        if seen.unshowable || own_command.iter().chain(own_cwd.iter()).any(|t| !showable(t)) {
            return None;
        }
        // Whatever else the request asks for (a root to write in for the session, more permissions, a network approval) is not shown here, so
        // a request that carries any of it is not asked about: only "this one command or change" is ever allowed.
        if ["grantRoot", "networkApprovalContext", "additionalPermissions", "additionalPermissionProfile"].iter().any(|key| params.get(*key).is_some_and(|v| !v.is_null())) {
            return None;
        }
        let command = own_command.or(seen.command);
        let cwd = own_cwd.or(seen.cwd);
        match kind {
            AskKind::Command if command.is_none() => return None,
            AskKind::FileChange if seen.paths.is_empty() => return None,
            _ => {}
        }
        self.ask_seq += 1;
        Some(CodexAsk { key: format!("cxa{}_{}", self.turn, self.ask_seq), kind, command, cwd, reason: text(&params["reason"]), paths: seen.paths, diff: seen.diff })
    }

    /// Whether a notification is about this turn's thread (and, when it names one, this turn).
    fn mine(&self, params: &Value) -> bool {
        let thread_ok = match (params["threadId"].as_str(), &self.thread_id) {
            (Some(a), Some(b)) => a == b,
            (Some(_), None) => false,
            (None, _) => true,
        };
        let turn_ok = match params["turnId"].as_str() {
            Some(id) => self.turn_id.as_deref() == Some(id),
            None => true,
        };
        thread_ok && turn_ok
    }

    fn live(&self) -> bool {
        matches!(self.phase, Phase::TurnStart | Phase::Running | Phase::Draining(_))
    }

    fn note(&mut self, method: &str, params: &Value, now: Instant, step: &mut Step) {
        // What was held goes out before anything that is not another piece of it.
        if !matches!(method, "item/agentMessage/delta" | "item/commandExecution/outputDelta" | "item/reasoning/summaryTextDelta") {
            self.flush(step);
        }
        match method {
            "serverRequest/resolved" => {
                // The program has the answer (or the question is over): it is no longer waiting here.
                if let Some(at) = self.asks.iter().position(|(_, id)| *id == params["requestId"]) {
                    let (key, _) = self.asks.remove(at);
                    step.outs.push(Out::AskGone(key));
                }
            }
            "item/agentMessage/delta" => {
                if self.live() && self.mine(params) {
                    self.stream(Live::Text, params["delta"].as_str().unwrap_or_default(), now, step);
                }
            }
            "item/commandExecution/outputDelta" => {
                if self.live() && self.mine(params) {
                    if let (Some(id), Some(text)) = (self.card_id(params["itemId"].as_str().unwrap_or_default()), params["delta"].as_str()) {
                        let said = self.said.entry(id.clone()).or_default();
                        // Past the limit nothing more is given out (the finished card is cut there too).
                        if said.len() < OUTPUT_CHARS {
                            said.push_str(text);
                            self.stream(Live::Out(id), text, now, step);
                        }
                    }
                }
            }
            "item/reasoning/summaryPartAdded" => {
                if self.live() && self.mine(params) {
                    if let Some(has_text) = self.think {
                        if has_text {
                            self.stream(Live::Think, "\n\n", now, step);
                        }
                    }
                }
            }
            "item/reasoning/summaryTextDelta" => {
                if self.live() && self.mine(params) {
                    let text = params["delta"].as_str().unwrap_or_default().to_owned();
                    if let Some(has_text) = self.think.as_mut().filter(|_| !text.is_empty()) {
                        // The block is opened with its first words (a reasoning with no summary leaves no empty block in the chat).
                        if !*has_text {
                            *has_text = true;
                            // What was held (another kind of piece) goes out before the block opens.
                            self.flush(step);
                            step.outs.push(Out::Line(json!({"type": "stream_event", "event": {"type": "content_block_start", "content_block": {"type": "thinking"}}, "parent_tool_use_id": null, "engine": "codex"}).to_string()));
                        }
                        self.stream(Live::Think, &text, now, step);
                    }
                }
            }
            "turn/started" => {
                let id = params["turn"]["id"].as_str();
                let thread_ok = self.thread_id.as_deref().is_some_and(|t| params["threadId"].as_str() == Some(t));
                if self.live() && thread_ok && (self.turn_id.is_none() || self.turn_id.as_deref() == id) {
                    self.turn_id = id.map(str::to_owned);
                    self.started = true;
                }
            }
            "thread/status/changed" => {
                if !self.live() || !self.mine(params) {
                    return;
                }
                match params["status"]["type"].as_str() {
                    Some("active") if matches!(self.phase, Phase::TurnStart | Phase::Running) => self.started = true,
                    Some("idle") if self.started && matches!(self.phase, Phase::TurnStart | Phase::Running) => {
                        // `turn/completed` waits in the program until its next request: this one is only to ask for it.
                        step.write.push(request(ID_FLUSH, "thread/loaded/list", json!({})));
                        self.phase = Phase::Draining(now + self.timing.grace);
                    }
                    Some("systemError") if (self.started || self.phase == Phase::Running) && matches!(self.phase, Phase::TurnStart | Phase::Running) => {
                        // Its words (the `error` report, or `turn/completed` with the error) come late, like `turn/completed` after an idle: they are asked for and waited for.
                        step.write.push(request(ID_FLUSH, "thread/loaded/list", json!({})));
                        self.system_error = true;
                        self.phase = Phase::Draining(now + self.timing.grace);
                    }
                    _ => {}
                }
            }
            "turn/completed" => {
                // Only this turn's own end: the id of the turn is in `turn`, not beside it.
                let own = params["turn"]["id"].as_str().is_some_and(|id| self.turn_id.as_deref() == Some(id)) && self.thread_id.as_deref().is_some_and(|t| params["threadId"].as_str() == Some(t));
                if !self.live() || !own {
                    return;
                }
                match params["turn"]["status"].as_str() {
                    Some("completed") => self.end_ok(step),
                    Some("interrupted") => self.end_error(step, "error_during_execution", "interrupted".to_owned()),
                    Some("failed") => {
                        let said = params["turn"]["error"]["message"].as_str().map(words).filter(|m| !m.is_empty()).or_else(|| self.last_error.clone());
                        self.end_failed(step, said.unwrap_or_else(|| "codex reported an error".to_owned()));
                    }
                    _ => {}
                }
            }
            "item/started" | "item/completed" => {
                if self.live() && self.mine(params) {
                    self.item(&params["item"], method == "item/completed", step);
                }
            }
            "thread/tokenUsage/updated" => {
                // Sent again at `resume` under the earlier turn's id: only this turn's own are added.
                if self.live() && self.turn_id.is_some() && params["turnId"].as_str() == self.turn_id.as_deref() && self.mine(params) {
                    let usage = &params["tokenUsage"];
                    let total = usage["total"]["totalTokens"].as_u64();
                    if total.is_none() || total != self.last_total {
                        let number = |key: &str| usage["last"][key].as_u64().unwrap_or(0);
                        self.usage.input += number("inputTokens");
                        self.usage.cached += number("cachedInputTokens");
                        self.usage.output += number("outputTokens");
                    }
                    self.last_total = total;
                }
            }
            "error" => {
                // A report the program makes while it goes on (a reconnect it will retry): not the end, kept for the case the end never comes.
                if let Some(said) = params["error"]["message"].as_str().or_else(|| params["message"].as_str()).map(words).filter(|m| !m.is_empty()) {
                    if params["willRetry"] != true {
                        self.last_error = Some(said.clone());
                    }
                    self.last_note = Some(said);
                }
            }
            // Said all the time and of no use to the chat: not even counted.
            m if m.starts_with("mcpServer/")
                || m.starts_with("account/")
                || m.starts_with("remoteControl/")
                || m.starts_with("thread/goal/")
                || m.starts_with("item/reasoning/")
                || matches!(m, "deprecationNotice" | "thread/started" | "turn/diff/updated") => {}
            other => self.skip(other),
        }
    }

    fn id(&self, item: &Value) -> Option<String> {
        self.card_id(item["id"].as_str()?)
    }

    /// The id of an item's card in the chat: the program's id, made safe, with this turn's number in front.
    fn card_id(&self, raw: &str) -> Option<String> {
        let safe: String = raw.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' }).take(64).collect();
        (!safe.is_empty()).then(|| format!("cx{}_{safe}", self.turn))
    }

    fn item(&mut self, item: &Value, done: bool, step: &mut Step) {
        let kind = item["type"].as_str().unwrap_or_default();
        match kind {
            "agentMessage" => {
                let text = item["text"].as_str().unwrap_or_default();
                if !done || text.trim().is_empty() {
                    return;
                }
                self.last_text = Some(text.to_owned());
                if item["phase"].as_str() == Some("final_answer") {
                    self.final_text = Some(text.to_owned());
                }
                step.outs.push(Out::Line(assistant(json!([{"type": "text", "text": text}]))));
            }
            "commandExecution" => {
                self.remember(item);
                let Some(id) = self.id(item) else { return };
                if self.shown.insert(id.clone()) {
                    let command = item["command"].as_str().unwrap_or_default();
                    step.outs.push(Out::Line(assistant(json!([{"type": "tool_use", "id": id, "name": "Bash", "input": {"command": command}}]))));
                }
                if done {
                    let status = item["status"].as_str().unwrap_or_default();
                    let ok = status == "completed" && item["exitCode"].as_i64().unwrap_or(0) == 0;
                    // The program sometimes finishes a command with no output in the item although it told it as it came.
                    let said = self.said.remove(&id).unwrap_or_default();
                    let whole = item["aggregatedOutput"].as_str().filter(|o| !o.is_empty()).unwrap_or(&said);
                    let output = if status == "declined" { "declined".to_owned() } else { cut(whole, OUTPUT_CHARS) };
                    step.outs.push(Out::Line(user_result(&id, &output, !ok, None)));
                }
            }
            "fileChange" => {
                self.remember(item);
                let Some(base) = self.id(item) else { return };
                let Some(changes) = item["changes"].as_array() else { return };
                let failed = done && item["status"].as_str() != Some("completed");
                for (k, change) in changes.iter().enumerate() {
                    let Some(path) = change["path"].as_str().filter(|p| !p.is_empty()) else { continue };
                    let how = change["kind"]["type"].as_str().unwrap_or("update");
                    let id = format!("{base}_{k}");
                    let add = how == "add";
                    if self.shown.insert(id.clone()) {
                        let name = if add { "Write" } else { "Edit" };
                        step.outs.push(Out::Line(assistant(json!([{"type": "tool_use", "id": id, "name": name, "input": {"file_path": path, "codex_kind": how}}]))));
                    }
                    if done {
                        let structured = if failed { None } else { structured_result(how, path, change["diff"].as_str().unwrap_or_default()) };
                        step.outs.push(Out::Line(user_result(&id, if failed { "not applied" } else { "applied" }, failed, structured)));
                    }
                }
            }
            // A message this app already shows as the person's own.
            "userMessage" => {}
            // A reasoning summary: shown as it is written (the program's own words of it, never its raw reasoning), and kept as a
            // thinking block when it is done.
            "reasoning" => {
                if !done {
                    self.think = Some(false);
                } else {
                    if self.think.take() == Some(true) {
                        step.outs.push(Out::Line(json!({"type": "stream_event", "event": {"type": "content_block_stop"}, "parent_tool_use_id": null, "engine": "codex"}).to_string()));
                    }
                    let summary: Vec<String> = item["summary"].as_array().into_iter().flatten().filter_map(Value::as_str).map(clean).filter(|p| !p.is_empty()).collect();
                    if !summary.is_empty() {
                        step.outs.push(Out::Line(assistant(json!([{"type": "thinking", "thinking": summary.join("\n\n")}]))));
                    }
                }
            }
            // A picture the program made: the file it was saved to is told (the picture itself is not drawn here).
            "imageGeneration" => {
                if done && item["status"].as_str() != Some("failed") {
                    match item["savedPath"].as_str().map(clean).filter(|p| !p.is_empty()) {
                        Some(path) => step.outs.push(Out::Line(assistant(json!([{"type": "text", "text": format!("Generated image: {path}")}])))),
                        None => self.skip("imageGeneration"),
                    }
                }
            }
            other => {
                // Counted once, when the item is done (a started item and its end are one thing).
                if done {
                    self.skip(other);
                }
            }
        }
    }

    fn end_ok(&mut self, step: &mut Step) {
        let cached = self.usage.cached;
        let raw = json!({
            "type": "result", "subtype": "success", "is_error": false, "num_turns": 1,
            "duration_ms": self.began.elapsed().as_millis() as u64,
            "result": self.final_text.clone().or_else(|| self.last_text.clone()).unwrap_or_default(),
            // The transcript adds the input, the cached input and the output up; the program's input already holds the cached part.
            "usage": {"input_tokens": self.usage.input.saturating_sub(cached), "cache_read_input_tokens": cached, "cache_creation_input_tokens": 0, "output_tokens": self.usage.output},
            "engine": "codex",
        });
        self.end(step, raw);
    }

    /// The end of a turn the program reported as failed: a model it refuses shows only so, so the words say which model the chat asked for.
    /// (Not for a start that was not answered, a program that ended, or an account that could not be opened: the model is not their cause.)
    fn end_failed(&mut self, step: &mut Step, message: String) {
        let message = match &self.model {
            Some(model) => format!("{message} (model {model}: pick another model in the chat's header)"),
            None => message,
        };
        self.end_error(step, "error", message);
    }

    fn end_error(&mut self, step: &mut Step, subtype: &str, message: String) {
        let raw = json!({
            "type": "result", "subtype": subtype, "is_error": true, "num_turns": 1,
            "duration_ms": self.began.elapsed().as_millis() as u64, "result": message, "engine": "codex",
        });
        self.end(step, raw);
    }

    /// The turn's one result; stdin is closed after what is written, which is what lets the program exit.
    /// What a command or a change is, for the question that may come about it.
    fn remember(&mut self, item: &Value) {
        let Some(id) = item["id"].as_str() else { return };
        if self.seen.len() >= MAX_SEEN && !self.seen.contains_key(id) {
            return;
        }
        let changes: Vec<&Value> = item["changes"].as_array().into_iter().flatten().collect();
        let all_paths: Vec<&str> = changes.iter().filter_map(|c| c["path"].as_str()).filter(|p| !p.is_empty()).collect();
        let diff = changes.iter().filter_map(|c| c["diff"].as_str()).collect::<Vec<_>>().join("\n");
        let entry = self.seen.entry(id.to_owned()).or_default();
        // Kept exactly as told (never cut or cleaned): what is shown must be what would run.
        let mut unshowable = false;
        for text in [item["command"].as_str(), item["cwd"].as_str()].into_iter().flatten() {
            unshowable |= !showable(text);
        }
        unshowable |= all_paths.len() > ASK_FILES || all_paths.iter().any(|p| !showable(p)) || diff.chars().count() > ASK_DIFF || diff.chars().any(|c| c.is_control() && c != '\n' && c != '\t');
        entry.unshowable |= unshowable;
        if let Some(command) = item["command"].as_str().filter(|c| !c.is_empty()) {
            entry.command = Some(command.to_owned());
        }
        if let Some(cwd) = item["cwd"].as_str().filter(|c| !c.is_empty()) {
            entry.cwd = Some(cwd.to_owned());
        }
        if !all_paths.is_empty() {
            entry.paths = all_paths.iter().map(|p| (*p).to_owned()).collect();
            entry.diff = diff;
        }
    }

    fn end(&mut self, step: &mut Step, raw: Value) {
        self.flush(step);
        // The turn is over: a question that still waits will never be answered (the program is ended).
        for (key, _) in std::mem::take(&mut self.asks) {
            step.outs.push(Out::AskGone(key));
        }
        self.phase = Phase::Done;
        step.outs.push(Out::Line(raw.to_string()));
        step.close = true;
    }
}

/// The program's words for the person: control characters out, at most `ERROR_CHARS`.
fn clean(text: &str) -> String {
    text.chars().filter(|c| !c.is_control() || *c == '\n' || *c == ' ').take(ERROR_CHARS).collect::<String>().trim().to_owned()
}

/// The program's words for the person, and when they are the program's own JSON error (the model's service answers like that) the message in it.
fn words(text: &str) -> String {
    let inner = serde_json::from_str::<Value>(text.trim()).ok().and_then(|v| v["error"]["message"].as_str().or_else(|| v["message"].as_str()).map(str::to_owned));
    clean(inner.as_deref().unwrap_or(text))
}

/// At most `max` characters, cut at a character boundary, with a note when something was left out.
fn cut(text: &str, max: usize) -> String {
    match text.char_indices().nth(max) {
        Some((at, _)) => format!("{}\n… (the rest of the output is not kept)", &text[..at]),
        None => text.to_owned(),
    }
}

/// The hunks of a unified diff as Claude Code's `structuredPatch` holds them (`oldStart`, `oldLines`, `newStart`, `newLines` and the lines
/// with their `+`, `-` or space). None when there is no hunk or a header cannot be read.
fn hunks(diff: &str) -> Option<Vec<Value>> {
    fn header(line: &str) -> Option<[u64; 4]> {
        let rest = line.strip_prefix("@@ -")?;
        let (old, rest) = rest.split_once(" +")?;
        let (new, _) = rest.split_once(" @@")?;
        let pair = |text: &str| -> Option<(u64, u64)> {
            match text.split_once(',') {
                Some((start, count)) => Some((start.parse().ok()?, count.parse().ok()?)),
                None => Some((text.parse().ok()?, 1)),
            }
        };
        let (os, ol) = pair(old)?;
        let (ns, nl) = pair(new)?;
        Some([os, ol, ns, nl])
    }
    let mut out: Vec<Value> = Vec::new();
    let mut open: Option<([u64; 4], Vec<String>)> = None;
    let close = |open: &mut Option<([u64; 4], Vec<String>)>, out: &mut Vec<Value>| {
        if let Some(([os, ol, ns, nl], lines)) = open.take() {
            out.push(json!({"oldStart": os, "oldLines": ol, "newStart": ns, "newLines": nl, "lines": lines}));
        }
    };
    for line in diff.lines() {
        let line = line.strip_suffix('\r').unwrap_or(line);
        if line.starts_with("@@") {
            close(&mut open, &mut out);
            open = Some((header(line)?, Vec::new()));
        } else if let Some((_, lines)) = open.as_mut() {
            lines.push(line.to_owned());
        }
    }
    close(&mut open, &mut out);
    (!out.is_empty()).then_some(out)
}

/// The structured result of one file's change, in the form the transcript and the changed-files list already read for a Claude chat: a
/// created file is its content, a deleted one is its old content as removed lines, an edit is its hunks. None when the diff cannot be read.
fn structured_result(kind: &str, path: &str, diff: &str) -> Option<Value> {
    if diff.len() > MAX_DIFF_BYTES {
        return None;
    }
    match kind {
        "add" => Some(json!({"type": "create", "filePath": path, "content": diff})),
        "delete" => {
            let lines: Vec<String> = diff.lines().map(|l| format!("-{}", l.strip_suffix('\r').unwrap_or(l))).collect();
            let n = lines.len();
            (n > 0).then(|| json!({"type": "update", "filePath": path, "structuredPatch": [{"oldStart": 1, "oldLines": n, "newStart": 0, "newLines": 0, "lines": lines}]}))
        }
        _ => hunks(diff).map(|patch| json!({"type": "update", "filePath": path, "structuredPatch": patch})),
    }
}

fn assistant(content: Value) -> String {
    json!({"type": "assistant", "message": {"role": "assistant", "model": "codex", "content": content}, "parent_tool_use_id": null, "engine": "codex"}).to_string()
}

fn user_result(id: &str, content: &str, is_error: bool, structured: Option<Value>) -> String {
    let mut line = json!({
        "type": "user",
        "message": {"role": "user", "content": [{"type": "tool_result", "tool_use_id": id, "content": content, "is_error": is_error}]},
        "parent_tool_use_id": null, "engine": "codex",
    });
    if let Some(structured) = structured {
        line["tool_use_result"] = structured;
    }
    line.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::claude::protocol::{parse_line, Event};

    const THREAD: &str = "01a247ed-0433-79b0-8b32-c1af2a5a902a";
    const TURN: &str = "01a247ee-2a77-7870-9926-c21e1d324d0f";
    const OLD_TURN: &str = "01a247ed-046a-7502-86ba-b83a8e16a76e";

    fn timing() -> Timing {
        Timing { grace: Duration::from_secs(2), handshake: Duration::from_secs(60), exit: Duration::from_secs(5) }
    }

    fn note(method: &str, params: Value) -> String {
        json!({"method": method, "params": params}).to_string()
    }

    fn response(id: u64, result: Value) -> String {
        json!({"id": id, "result": result}).to_string()
    }

    fn lines(out: &[Out]) -> Vec<Value> {
        out.iter().filter_map(|o| if let Out::Line(l) = o { serde_json::from_str(l).ok() } else { None }).collect()
    }

    fn writes(step: &Step) -> Vec<Value> {
        step.write.iter().map(|w| serde_json::from_str(w).unwrap()).collect()
    }

    /// A driver whose three answers have come (the way the program answered, measured): at `Running`, with what the start made.
    fn running(thread: Option<&str>, at: Instant) -> (Driver, Vec<Out>) {
        let mut d = Driver::new(7, "/w", Sandbox::WorkspaceWrite, thread, "hi there".into(), timing()).unwrap();
        d.start(at);
        let mut outs = Vec::new();
        d.feed(&response(1, json!({"userAgent": "app-client/0.156.1", "codexHome": "/h"})), at);
        let step = d.feed(&response(2, json!({"thread": {"id": THREAD}, "sandbox": {"type": "workspaceWrite"}})), at);
        outs.extend(step.outs);
        let step = d.feed(&response(3, json!({"turn": {"id": TURN, "items": [], "status": "inProgress"}})), at);
        outs.extend(step.outs);
        d.feed(&note("thread/status/changed", json!({"threadId": THREAD, "status": {"type": "active", "activeFlags": []}})), at);
        d.feed(&note("turn/started", json!({"threadId": THREAD, "turn": {"id": TURN, "status": "inProgress"}})), at);
        (d, outs)
    }

    fn item(method: &str, item: Value) -> String {
        note(method, json!({"threadId": THREAD, "turnId": TURN, "item": item}))
    }

    fn idle(at_thread: &str) -> String {
        note("thread/status/changed", json!({"threadId": at_thread, "status": {"type": "idle"}}))
    }

    fn completed(status: &str, error: Value) -> String {
        note("turn/completed", json!({"threadId": THREAD, "turn": {"id": TURN, "items": [], "status": status, "error": error}}))
    }

    fn usage_note(turn: &str, total: u64, input: u64, cached: u64, output: u64) -> String {
        let block = |t: u64, i: u64, c: u64, o: u64| json!({"totalTokens": t, "inputTokens": i, "cachedInputTokens": c, "cacheWriteInputTokens": 0, "outputTokens": o, "reasoningOutputTokens": 0});
        note("thread/tokenUsage/updated", json!({"threadId": THREAD, "turnId": turn, "tokenUsage": {"total": block(total, total, 0, 0), "last": block(input + output, input, cached, output), "modelContextWindow": 258400}}))
    }

    fn results(outs: &[Out]) -> Vec<Value> {
        lines(outs).into_iter().filter(|l| l["type"] == "result").collect()
    }

    #[test]
    fn the_names_are_exactly_the_two_sandboxes_and_a_third_is_an_error() {
        for s in Sandbox::ALL {
            assert_eq!(Sandbox::parse(s.name()), Some(s));
            assert_eq!(serde_json::to_string(&s).unwrap(), format!("\"{}\"", s.name()));
        }
        for bad in ["danger-full-access", "", "Read-Only", "workspace_write", "--dangerously-bypass-approvals-and-sandbox"] {
            assert_eq!(Sandbox::parse(bad), None, "{bad:?}");
            assert!(serde_json::from_str::<Sandbox>(&format!("\"{bad}\"")).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn a_claude_chat_has_no_engine_in_its_file_and_a_codex_chat_round_trips() {
        assert!(Engine::default().is_claude());
        let codex = Engine::Codex { thread_id: Some("abc-1".into()), sandbox: Sandbox::WorkspaceWrite, model: None, network: false, effort: None, approvals: Approvals::Never };
        let text = serde_json::to_string(&codex).unwrap();
        assert_eq!(text, r#"{"program":"codex","thread_id":"abc-1","sandbox":"workspace-write"}"#);
        assert_eq!(serde_json::from_str::<Engine>(&text).unwrap(), codex);
        let fresh = Engine::Codex { thread_id: None, sandbox: Sandbox::ReadOnly, model: None, network: false, effort: None, approvals: Approvals::Never };
        assert_eq!(serde_json::to_string(&fresh).unwrap(), r#"{"program":"codex","sandbox":"read-only"}"#);
        assert!(serde_json::from_str::<Engine>(r#"{"program":"codex","sandbox":"danger-full-access"}"#).is_err());
        assert!(serde_json::from_str::<Engine>(r#"{"program":"other"}"#).is_err());
    }

    #[test]
    fn the_command_line_names_nothing_of_the_chat_and_a_bad_thread_id_is_refused() {
        assert_eq!(app_server_args(), ["app-server"]);
        for bad in ["", "--last", "a b", "x;y", "../x", &"a".repeat(65), "é"] {
            assert!(Driver::new(1, "/w", Sandbox::ReadOnly, Some(bad), "m".into(), timing()).is_err(), "{bad:?}");
        }
        assert!(Driver::new(1, "/w", Sandbox::ReadOnly, Some(THREAD), "m".into(), timing()).is_ok());
        assert!(valid_thread(THREAD));
        assert!(!valid_thread("") && !valid_thread("a/b") && !valid_thread("a b") && !valid_thread("-x") && !valid_thread("--last"));
    }

    #[test]
    fn the_start_asks_in_order_with_the_sandbox_and_the_message_only_in_the_turn_request() {
        let at = Instant::now();
        let mut d = Driver::new(1, "/w", Sandbox::ReadOnly, None, "--last \"quoted\"\nsecond; $(touch x)".into(), timing()).unwrap();
        let first = d.start(at);
        let w = writes(&first);
        assert_eq!((w[0]["id"].clone(), w[0]["method"].clone()), (json!(1), json!("initialize")));
        assert_eq!(w[0]["params"]["clientInfo"]["name"], "app-client", "a plain name, no product and no person");
        assert_eq!(first.deadline, Some(at + Duration::from_secs(60)));
        let second = d.feed(&response(1, json!({})), at);
        let w = writes(&second);
        assert_eq!(w[0], json!({"method": "initialized"}));
        assert_eq!((w[1]["id"].clone(), w[1]["method"].clone()), (json!(2), json!("thread/start")));
        assert_eq!(w[1]["params"]["sandbox"], "read-only");
        assert_eq!(w[1]["params"]["approvalPolicy"], "never");
        assert_eq!(w[1]["params"]["cwd"], "/w");
        assert_eq!(w[1]["params"]["config"]["sandbox_workspace_write"], json!({"network_access": false, "writable_roots": []}), "the account's own settings do not widen it");
        assert!(w[1]["params"].get("threadId").is_none() && !second.write[1].contains("quoted"));
        let third = d.feed(&response(2, json!({"thread": {"id": THREAD}})), at);
        assert_eq!(third.outs[0], Out::Thread(THREAD.into()));
        let w = writes(&third);
        assert_eq!((w[0]["id"].clone(), w[0]["method"].clone()), (json!(3), json!("turn/start")));
        assert_eq!(w[0]["params"]["threadId"], THREAD);
        assert_eq!(w[0]["params"]["input"][0], json!({"type": "text", "text": "--last \"quoted\"\nsecond; $(touch x)"}));
        // One JSON object per line: the message has no raw newline in what is written.
        assert!(third.write.iter().all(|l| !l.contains('\n')));
    }

    #[test]
    fn a_later_turn_resumes_the_thread_without_its_history_and_with_the_sandbox() {
        let at = Instant::now();
        let mut d = Driver::new(2, "/w", Sandbox::WorkspaceWrite, Some(THREAD), "again".into(), timing()).unwrap();
        d.start(at);
        let w = writes(&d.feed(&response(1, json!({})), at));
        assert_eq!(w[1]["method"], "thread/resume");
        assert_eq!(w[1]["params"]["threadId"], THREAD);
        assert_eq!(w[1]["params"]["excludeTurns"], true);
        assert_eq!(w[1]["params"]["sandbox"], "workspace-write", "resume applies the sandbox it is given");
    }

    #[test]
    fn a_turn_with_commands_becomes_cards_and_one_result_with_its_own_usage() {
        let at = Instant::now();
        let (mut d, mut outs) = running(None, at);
        let mut feed = |d: &mut Driver, line: String| outs.extend(d.feed(&line, at).outs);
        // What resume sends again before the turn's answer, under the earlier turn's id: not this turn's.
        feed(&mut d, usage_note(OLD_TURN, 75359, 14000, 0, 100));
        feed(&mut d, item("item/started", json!({"type": "userMessage", "id": "u1", "content": []})));
        feed(&mut d, item("item/completed", json!({"type": "userMessage", "id": "u1", "content": []})));
        feed(&mut d, item("item/completed", json!({"type": "agentMessage", "id": "msg_a", "text": "I’ll read a.txt.\n", "phase": "commentary"})));
        feed(&mut d, item("item/started", json!({"type": "commandExecution", "id": "exec-1", "command": "/bin/bash -lc 'cat a.txt'", "aggregatedOutput": null, "exitCode": null, "status": "inProgress"})));
        feed(&mut d, item("item/completed", json!({"type": "commandExecution", "id": "exec-1", "command": "/bin/bash -lc 'cat a.txt'", "aggregatedOutput": "hello\n", "exitCode": 0, "status": "completed"})));
        feed(&mut d, item("item/started", json!({"type": "commandExecution", "id": "exec-2", "command": "false", "aggregatedOutput": null, "exitCode": null, "status": "inProgress"})));
        feed(&mut d, item("item/completed", json!({"type": "commandExecution", "id": "exec-2", "command": "false", "aggregatedOutput": "", "exitCode": 1, "status": "failed"})));
        feed(&mut d, usage_note(TURN, 14870, 14870, 12032, 137));
        feed(&mut d, usage_note(TURN, 14870, 14870, 12032, 137));
        feed(&mut d, usage_note(TURN, 29770, 14900, 14000, 20));
        feed(&mut d, item("item/completed", json!({"type": "agentMessage", "id": "msg_b", "text": "Read a.txt.", "phase": "final_answer"})));
        feed(&mut d, completed("completed", Value::Null));
        assert!(d.ended());
        let all = lines(&outs);
        assert_eq!(all[0]["subtype"], "init");
        assert_eq!(outs[0], Out::Thread(THREAD.into()));
        let uses: Vec<&Value> = all.iter().filter(|l| l["type"] == "assistant").collect();
        assert_eq!(uses.len(), 4, "a message, two commands and the last message: {all:?}");
        assert_eq!(uses[1]["message"]["content"][0]["input"]["command"], "/bin/bash -lc 'cat a.txt'");
        assert_eq!(uses[1]["message"]["content"][0]["id"], "cx7_exec-1", "the id has the turn's number");
        let tool_results: Vec<&Value> = all.iter().filter(|l| l["type"] == "user").collect();
        assert_eq!(tool_results.len(), 2);
        assert_eq!(tool_results[0]["message"]["content"][0]["content"], "hello\n");
        assert_eq!(tool_results[0]["message"]["content"][0]["is_error"], false);
        assert_eq!(tool_results[1]["message"]["content"][0]["is_error"], true, "a command that failed is an error result");
        let end = results(&outs);
        assert_eq!(end.len(), 1);
        assert_eq!(end[0]["subtype"], "success");
        assert_eq!(end[0]["result"], "Read a.txt.", "the final answer, not the last word said");
        // The earlier turn's update is out and the repeated one counts once: (14870 + 14900) input, 26032 cached, 157 output.
        assert_eq!(end[0]["usage"], json!({"input_tokens": 14870 + 14900 - 26032, "cache_read_input_tokens": 26032, "cache_creation_input_tokens": 0, "output_tokens": 157}));
        assert!(d.ignored_note().is_none(), "the noise of the program is not counted: {:?}", d.ignored_note());
    }

    #[test]
    fn what_is_made_is_read_by_the_one_parser_of_the_chat_log() {
        let at = Instant::now();
        let (mut d, mut outs) = running(None, at);
        outs.extend(d.feed(&item("item/completed", json!({"type": "agentMessage", "id": "m", "text": "done", "phase": "final_answer"})), at).outs);
        outs.extend(d.feed(&completed("completed", Value::Null), at).outs);
        let events: Vec<Event> = outs.iter().filter_map(|o| if let Out::Line(l) = o { Some(parse_line(l)) } else { None }).collect();
        assert!(events.iter().any(|e| matches!(e, Event::Result { subtype, is_error: false, .. } if subtype == "success")), "{events:?}");
        assert!(!events.iter().any(|e| matches!(e, Event::Init { .. })), "a Codex start is not a Claude session");
    }

    #[test]
    fn a_patch_is_a_card_and_a_result_with_hunks_for_each_file() {
        let at = Instant::now();
        let (mut d, mut outs) = running(None, at);
        let changes = json!([
            {"path": "/w/hello.txt", "kind": {"type": "update", "move_path": null}, "diff": "@@ -1 +1,2 @@\n hi\n+there\n"},
            {"path": "/w/new.txt", "kind": {"type": "add"}, "diff": "new\n"},
            {"path": "/w/old.txt", "kind": {"type": "delete"}, "diff": "a\nb\n"},
        ]);
        outs.extend(d.feed(&item("item/started", json!({"type": "fileChange", "id": "exec-p", "changes": changes, "status": "inProgress"})), at).outs);
        outs.extend(d.feed(&item("item/completed", json!({"type": "fileChange", "id": "exec-p", "changes": changes, "status": "completed"})), at).outs);
        let all = lines(&outs);
        let names: Vec<String> = all.iter().filter(|l| l["type"] == "assistant").map(|l| l["message"]["content"][0]["name"].as_str().unwrap().to_owned()).collect();
        assert_eq!(names, ["Edit", "Write", "Edit"], "one card each, and the start and the end of an item are one card");
        let rs: Vec<&Value> = all.iter().filter(|l| l["type"] == "user").collect();
        assert_eq!(rs.len(), 3);
        assert_eq!(rs[0]["tool_use_result"]["structuredPatch"][0]["lines"], json!([" hi", "+there"]));
        assert_eq!(rs[0]["tool_use_result"]["structuredPatch"][0]["newLines"], 2);
        assert_eq!(rs[1]["tool_use_result"], json!({"type": "create", "filePath": "/w/new.txt", "content": "new\n"}));
        assert_eq!(rs[2]["tool_use_result"]["structuredPatch"][0]["lines"], json!(["-a", "-b"]));
    }

    #[test]
    fn a_patch_that_was_not_applied_is_an_error_result_with_no_lines() {
        let at = Instant::now();
        let (mut d, _) = running(None, at);
        let changes = json!([{"path": "/w/a.txt", "kind": {"type": "update"}, "diff": "@@ -1 +1 @@\n-a\n+b\n"}]);
        let outs = d.feed(&item("item/completed", json!({"type": "fileChange", "id": "x", "changes": changes, "status": "failed"})), at).outs;
        let all = lines(&outs);
        assert_eq!(all[1]["message"]["content"][0]["is_error"], true);
        assert!(all[1].get("tool_use_result").is_none());
    }

    #[test]
    fn the_changed_list_and_the_transcript_show_a_codex_turn_like_a_claude_one_with_line_counts() {
        use crate::view::changed::{ChangeKind, Changes};
        use crate::view::i18n::Lang;
        use crate::view::transcript::Transcript;
        let at = Instant::now();
        let (mut d, mut outs) = running(None, at);
        let changes = json!([
            {"path": "/w/hello.txt", "kind": {"type": "update", "move_path": null}, "diff": "@@ -1 +1,2 @@\n hi\n+there\n"},
            {"path": "/w/new.txt", "kind": {"type": "add"}, "diff": "new\nsecond\n"},
            {"path": "/w/old.txt", "kind": {"type": "delete"}, "diff": "a\nb\nc\n"},
        ]);
        outs.extend(d.feed(&item("item/completed", json!({"type": "agentMessage", "id": "m0", "text": "I’ll patch the files", "phase": "commentary"})), at).outs);
        outs.extend(d.feed(&item("item/started", json!({"type": "fileChange", "id": "p", "changes": changes, "status": "inProgress"})), at).outs);
        outs.extend(d.feed(&item("item/completed", json!({"type": "fileChange", "id": "p", "changes": changes, "status": "completed"})), at).outs);
        outs.extend(d.feed(&item("item/completed", json!({"type": "agentMessage", "id": "m", "text": "done", "phase": "final_answer"})), at).outs);
        let mut changed = Changes::default();
        let mut transcript = Transcript::new(Lang::En);
        for line in lines(&outs) {
            changed.push("claude", &line);
            transcript.apply("claude", &line, 1_700_000_000_000);
        }
        let rows = changed.rows();
        let by = |p: &str| rows.iter().find(|r| r.shown == p).unwrap_or_else(|| panic!("{p} not listed in {rows:?}"));
        assert_eq!((by("/w/hello.txt").kind, by("/w/hello.txt").add, by("/w/hello.txt").del), (ChangeKind::Edit, 1, 0));
        assert_eq!((by("/w/new.txt").kind, by("/w/new.txt").add), (ChangeKind::New, 2));
        assert_eq!((by("/w/old.txt").kind, by("/w/old.txt").add, by("/w/old.txt").del), (ChangeKind::Edit, 0, 3));
        assert_eq!(rows.len(), 3);
        let text: String = transcript.rows().iter().map(|r| format!("{} {} {}\n", r.text, r.md, r.label)).collect::<String>().replace('\\', "");
        for needle in ["patch the files", "/w/hello.txt", "/w/new.txt", "Write", "done"] {
            assert!(text.contains(needle), "{needle:?} not in the rows:\n{text}");
        }
    }

    #[test]
    fn hunks_are_read_with_their_numbers_and_a_broken_header_is_none() {
        let two = "@@ -1,2 +1,3 @@\n a\n+b\n c\n@@ -10 +11 @@\n-x\n+y\n\\ No newline at end of file\n";
        let h = hunks(two).unwrap();
        assert_eq!(h.len(), 2);
        assert_eq!((h[0]["oldStart"].clone(), h[0]["oldLines"].clone(), h[0]["newStart"].clone(), h[0]["newLines"].clone()), (json!(1), json!(2), json!(1), json!(3)));
        assert_eq!((h[1]["oldStart"].clone(), h[1]["oldLines"].clone(), h[1]["newStart"].clone(), h[1]["newLines"].clone()), (json!(10), json!(1), json!(11), json!(1)), "a missing count is one");
        assert_eq!(h[1]["lines"], json!(["-x", "+y", "\\ No newline at end of file"]));
        assert_eq!(hunks("@@ -1 +1 @@\r\n-a\r\n+b\r\n").unwrap()[0]["lines"], json!(["-a", "+b"]), "no carriage returns in the lines");
        for bad in ["", "no hunk here\n", "@@ nonsense @@\n+a\n", "@@ -x +1 @@\n+a\n"] {
            assert!(hunks(bad).is_none(), "{bad:?}");
        }
        assert!(structured_result("update", "/p", "no hunk").is_none());
        assert!(structured_result("add", "/p", &"x".repeat(MAX_DIFF_BYTES + 1)).is_none(), "a huge diff is not turned into lines");
        assert!(structured_result("delete", "/p", "").is_none());
    }

    #[test]
    fn idle_asks_for_the_end_and_turn_completed_after_it_ends_the_turn_once() {
        let at = Instant::now();
        let (mut d, _) = running(None, at);
        let step = d.feed(&idle(THREAD), at);
        let w = writes(&step);
        assert_eq!((w[0]["id"].clone(), w[0]["method"].clone()), (json!(4), json!("thread/loaded/list")), "a harmless request that makes the program say it");
        assert!(step.outs.is_empty() && !step.close, "not the end yet");
        assert_eq!(step.deadline, Some(at + Duration::from_secs(2)));
        let end = d.feed(&completed("completed", Value::Null), at + Duration::from_millis(30));
        assert_eq!(results(&end.outs).len(), 1);
        assert!(end.close && d.ended());
        // Whatever comes after is not a second end.
        let late = d.feed(&completed("completed", Value::Null), at + Duration::from_secs(1));
        assert!(late.outs.is_empty() && late.write.is_empty() && !late.close);
        assert!(d.tick(at + Duration::from_secs(9)).outs.is_empty());
    }

    #[test]
    fn a_turn_whose_end_never_comes_is_over_after_the_grace_as_it_went() {
        let at = Instant::now();
        let (mut d, _) = running(None, at);
        d.feed(&idle(THREAD), at);
        assert!(d.tick(at + Duration::from_millis(1900)).outs.is_empty(), "still waiting");
        let end = d.tick(at + Duration::from_secs(2));
        let r = results(&end.outs);
        assert_eq!((r.len(), r[0]["subtype"].clone(), r[0]["is_error"].clone()), (1, json!("success"), json!(false)));
        assert!(end.close);

        // The same, after an error the program did not retry.
        let (mut d, _) = running(None, at);
        d.feed(&note("error", json!({"threadId": THREAD, "turnId": TURN, "willRetry": true, "error": {"message": "reconnecting"}})), at);
        d.feed(&idle(THREAD), at);
        assert_eq!(results(&d.tick(at + Duration::from_secs(3)).outs)[0]["is_error"], false, "an error it retries is no failure");
        let (mut d, _) = running(None, at);
        d.feed(&note("error", json!({"threadId": THREAD, "turnId": TURN, "willRetry": false, "error": {"message": "usage limit reached"}})), at);
        d.feed(&idle(THREAD), at);
        let r = results(&d.tick(at + Duration::from_secs(3)).outs);
        assert_eq!((r[0]["is_error"].clone(), r[0]["result"].clone()), (json!(true), json!("usage limit reached")));
    }

    #[test]
    fn the_idle_of_the_thread_opening_is_not_the_end_of_the_turn() {
        let at = Instant::now();
        let mut d = Driver::new(1, "/w", Sandbox::ReadOnly, Some(THREAD), "m".into(), timing()).unwrap();
        d.start(at);
        // Measured order of a resumed thread: idle, the thread's answer, the turn's answer, active, turn/started.
        d.feed(&response(1, json!({})), at);
        assert!(d.feed(&idle(THREAD), at).write.is_empty());
        d.feed(&response(2, json!({"thread": {"id": THREAD}})), at);
        assert!(d.feed(&idle(THREAD), at).write.is_empty(), "the turn has not begun");
        d.feed(&response(3, json!({"turn": {"id": TURN}})), at);
        assert!(d.feed(&idle(THREAD), at).write.is_empty(), "nor now");
        d.feed(&note("turn/started", json!({"threadId": THREAD, "turn": {"id": TURN}})), at);
        assert!(!d.feed(&idle(THREAD), at).write.is_empty(), "now it has");
    }

    #[test]
    fn what_belongs_to_another_thread_or_turn_is_not_looked_at() {
        let at = Instant::now();
        let (mut d, _) = running(None, at);
        let other = "01aaaaaa-0000-7000-8000-000000000000";
        assert!(d.feed(&idle(other), at).write.is_empty());
        assert!(d.feed(&note("turn/completed", json!({"threadId": THREAD, "turn": {"id": OLD_TURN, "status": "completed"}})), at).outs.is_empty());
        assert!(d.feed(&note("item/completed", json!({"threadId": other, "turnId": TURN, "item": {"type": "agentMessage", "id": "z", "text": "not ours", "phase": "final_answer"}})), at).outs.is_empty());
        assert!(d.feed(&note("item/completed", json!({"threadId": THREAD, "turnId": OLD_TURN, "item": {"type": "agentMessage", "id": "z", "text": "not ours", "phase": "final_answer"}})), at).outs.is_empty());
        assert!(!d.ended());
    }

    #[test]
    fn interrupted_and_failed_turns_end_in_error_results() {
        let at = Instant::now();
        let (mut d, _) = running(None, at);
        let end = d.feed(&completed("interrupted", Value::Null), at);
        let r = results(&end.outs);
        assert_eq!((r[0]["subtype"].clone(), r[0]["is_error"].clone()), (json!("error_during_execution"), json!(true)));
        let (mut d, _) = running(None, at);
        let r = results(&d.feed(&completed("failed", json!({"message": "model not found\u{7}"})), at).outs);
        assert_eq!((r[0]["subtype"].clone(), r[0]["result"].clone()), (json!("error"), json!("model not found")), "the program's words, without control characters");
        let (mut d, _) = running(None, at);
        let r = results(&d.feed(&completed("failed", Value::Null), at).outs);
        assert_eq!(r[0]["result"], "codex reported an error");
    }

    #[test]
    fn what_the_program_asks_of_this_app_is_always_answered_and_never_with_yes() {
        let at = Instant::now();
        let (mut d, _) = running(None, at);
        let ask = |id: Value, method: &str| json!({"id": id, "method": method, "params": {}}).to_string();
        let w = writes(&d.feed(&ask(json!("s1"), "item/commandExecution/requestApproval"), at));
        assert_eq!(w[0], json!({"id": "s1", "result": {"decision": "decline"}}));
        let w = writes(&d.feed(&ask(json!(7), "item/fileChange/requestApproval"), at));
        assert_eq!(w[0], json!({"id": 7, "result": {"decision": "decline"}}));
        let w = writes(&d.feed(&ask(json!(8), "mcpServer/elicitation/request"), at));
        assert_eq!(w[0], json!({"id": 8, "result": {"action": "decline"}}));
        let w = writes(&d.feed(&ask(json!(9), "execCommandApproval"), at));
        assert_eq!(w[0], json!({"id": 9, "result": {"decision": "denied"}}));
        for method in ["item/tool/requestUserInput", "item/permissions/requestApproval", "account/chatgptAuthTokens/refresh", "something/new"] {
            let w = writes(&d.feed(&ask(json!(10), method), at));
            assert_eq!(w[0]["error"]["code"], -32601, "{method}");
            assert_eq!(w[0]["id"], 10);
        }
        assert!(!d.ended(), "answering is not ending");
        assert!(d.ignored_note().unwrap().contains("asked:item/commandExecution/requestApproval×1"), "counted, with no words of theirs");
    }

    #[test]
    fn an_error_answer_at_the_start_ends_the_turn_in_words_a_person_can_use() {
        let at = Instant::now();
        let fail = |id: u64, code: i64, text: &str| -> Vec<Value> {
            let mut d = Driver::new(1, "/w", Sandbox::ReadOnly, Some(THREAD), "m".into(), timing()).unwrap();
            d.start(at);
            if id >= 2 {
                d.feed(&response(1, json!({})), at);
            }
            if id >= 3 {
                d.feed(&response(2, json!({"thread": {"id": THREAD}})), at);
            }
            let step = d.feed(&json!({"id": id, "error": {"code": code, "message": text}}).to_string(), at);
            assert!(step.close && d.ended());
            results(&step.outs)
        };
        let r = fail(2, -32600, "thread/resume: no rollout found for thread id x");
        assert_eq!((r[0]["is_error"].clone(), r[0]["result"].clone()), (json!(true), json!("codex could not open the conversation: thread/resume: no rollout found for thread id x")));
        let r = fail(1, -32601, "Method not found");
        assert!(r[0]["result"].as_str().unwrap().starts_with("this codex build has no usable app-server (update codex)"));
        let r = fail(3, -32602, "bad input");
        assert!(r[0]["result"].as_str().unwrap().contains("refused the request: bad input"));
    }

    #[test]
    fn a_start_that_is_not_answered_in_time_ends_the_turn() {
        let at = Instant::now();
        let mut d = Driver::new(1, "/w", Sandbox::ReadOnly, None, "m".into(), timing()).unwrap();
        d.start(at);
        assert!(d.tick(at + Duration::from_secs(59)).outs.is_empty());
        let step = d.tick(at + Duration::from_secs(60));
        assert!(results(&step.outs)[0]["result"].as_str().unwrap().contains("did not answer in time") && step.close);
        // A running turn has no time limit of its own: only the person's stop ends it.
        let (mut d, _) = running(None, at);
        assert_eq!(d.tick(at + Duration::from_secs(36_000)), Step::default());
    }

    #[test]
    fn a_program_that_ends_early_gives_an_error_result_that_says_where() {
        let at = Instant::now();
        let mut d = Driver::new(1, "/w", Sandbox::ReadOnly, None, "m".into(), timing()).unwrap();
        d.start(at);
        let r = results(&d.finish(Some(2), false, "error: unrecognized subcommand 'app-server'\n"));
        let words = r[0]["result"].as_str().unwrap();
        assert!(words.contains("ended before the turn started") && words.contains("code 2") && words.contains("unrecognized subcommand"), "{words}");
        let (mut d, _) = running(None, at);
        let r = results(&d.finish(Some(1), false, ""));
        assert_eq!(r[0]["result"], "codex ended without finishing the turn (code 1)");
        let (mut d, _) = running(None, at);
        let r = results(&d.finish(None, true, "ignored"));
        assert_eq!((r[0]["subtype"].clone(), r[0]["result"].clone()), (json!("error_during_execution"), json!("stopped")));
        // A turn that already ended has no second end.
        let (mut d, _) = running(None, at);
        d.feed(&completed("completed", Value::Null), at);
        assert!(d.finish(Some(0), false, "").is_empty());
    }

    #[test]
    fn unknown_kinds_are_counted_without_their_words_and_the_noise_is_not() {
        let at = Instant::now();
        let (mut d, _) = running(None, at);
        d.feed(&note("mcpServer/startupStatus/updated", json!({"name": "x"})), at);
        d.feed(&note("account/rateLimits/updated", json!({})), at);
        d.feed(&note("item/agentMessage/delta", json!({"threadId": THREAD, "turnId": TURN, "itemId": "a", "delta": "I"})), at);
        d.feed(&note("turn/diff/updated", json!({"threadId": THREAD, "turnId": TURN, "diff": "diff --git"})), at);
        d.feed(&item("item/started", json!({"type": "webSearch", "id": "w"})), at);
        d.feed(&item("item/completed", json!({"type": "webSearch", "id": "w", "query": "secret thoughts"})), at);
        d.feed(&note("model/rerouted", json!({"fromModel": "a"})), at);
        let said = d.ignored_note().unwrap();
        assert_eq!(said, "codex: not shown: model/rerouted×1, webSearch×1");
        assert!(!said.contains("secret"));
    }

    #[test]
    fn a_long_output_is_cut_and_a_declined_command_says_so() {
        let at = Instant::now();
        let (mut d, _) = running(None, at);
        let long = "x".repeat(OUTPUT_CHARS + 50);
        let outs = d.feed(&item("item/completed", json!({"type": "commandExecution", "id": "c", "command": "yes", "aggregatedOutput": long, "exitCode": 0, "status": "completed"})), at).outs;
        let text = lines(&outs)[1]["message"]["content"][0]["content"].as_str().unwrap().to_owned();
        assert!(text.chars().count() < OUTPUT_CHARS + 100 && text.contains("not kept"));
        let outs = d.feed(&item("item/completed", json!({"type": "commandExecution", "id": "d", "command": "rm x", "aggregatedOutput": "", "exitCode": null, "status": "declined"})), at).outs;
        let r = &lines(&outs)[1]["message"]["content"][0];
        assert_eq!((r["content"].clone(), r["is_error"].clone()), (json!("declined"), json!(true)));
    }

    #[test]
    fn the_ids_of_two_turns_never_meet() {
        let at = Instant::now();
        let first = {
            let mut d = Driver::new(1, "/w", Sandbox::ReadOnly, None, "m".into(), timing()).unwrap();
            d.start(at);
            d.feed(&response(1, json!({})), at);
            d.feed(&response(2, json!({"thread": {"id": THREAD}})), at);
            d.feed(&response(3, json!({"turn": {"id": TURN}})), at);
            d.feed(&item("item/started", json!({"type": "commandExecution", "id": "item_1", "command": "ls", "status": "inProgress"})), at).outs
        };
        let (mut second, _) = running(None, at);
        second.turn = 2;
        let second = second.feed(&item("item/started", json!({"type": "commandExecution", "id": "item_1", "command": "ls", "status": "inProgress"})), at).outs;
        let id = |outs: &[Out]| lines(outs)[0]["message"]["content"][0]["id"].as_str().unwrap().to_owned();
        assert_ne!(id(&first), id(&second));
    }

    #[test]
    fn a_model_name_is_one_the_program_makes_and_goes_only_through_the_protocol() {
        for ok in ["gpt-6-astra", "gpt-5.6-luna", "o3", "a_b", &"a".repeat(64)] {
            assert!(valid_model(ok), "{ok}");
        }
        for bad in ["", "-x", "--model", ".x", "a b", "a;b", "a/b", "é", &"a".repeat(65), "x\ny", "default "] {
            assert!(!valid_model(bad), "{bad:?}");
            assert!(Driver::new(1, "/w", Sandbox::ReadOnly, None, "m".into(), timing()).unwrap().with_model(Some(bad)).is_err());
        }
        let engine = Engine::Codex { thread_id: None, sandbox: Sandbox::ReadOnly, model: Some("gpt-6-luna".into()), network: false, effort: None, approvals: Approvals::Never };
        let text = serde_json::to_string(&engine).unwrap();
        assert_eq!(text, r#"{"program":"codex","sandbox":"read-only","model":"gpt-6-luna"}"#);
        assert_eq!(serde_json::from_str::<Engine>(&text).unwrap(), engine);
        assert_eq!(serde_json::from_str::<Engine>(r#"{"program":"codex","sandbox":"read-only"}"#).unwrap(), Engine::Codex { thread_id: None, sandbox: Sandbox::ReadOnly, model: None, network: false, effort: None, approvals: Approvals::Never }, "a file from before models");
    }

    #[test]
    fn the_model_is_in_the_thread_request_and_the_turn_request_only_when_there_is_one() {
        let at = Instant::now();
        for (thread, method) in [(None, "thread/start"), (Some(THREAD), "thread/resume")] {
            let mut d = Driver::new(1, "/w", Sandbox::ReadOnly, thread, "m".into(), timing()).unwrap().with_model(Some("gpt-6-luna")).unwrap();
            d.start(at);
            let w = writes(&d.feed(&response(1, json!({})), at));
            assert_eq!(w[1]["method"], method);
            assert_eq!(w[1]["params"]["model"], "gpt-6-luna");
            let w = writes(&d.feed(&response(2, json!({"thread": {"id": THREAD}})), at));
            assert_eq!(w[0]["params"]["model"], "gpt-6-luna");
        }
        let mut d = Driver::new(1, "/w", Sandbox::ReadOnly, None, "m".into(), timing()).unwrap();
        d.start(at);
        let w = writes(&d.feed(&response(1, json!({})), at));
        assert!(w[1]["params"].get("model").is_none(), "no model: the program is not told one");
        let w = writes(&d.feed(&response(2, json!({"thread": {"id": THREAD}})), at));
        assert!(w[0]["params"].get("model").is_none());
    }

    #[test]
    fn a_turn_that_fails_with_a_model_says_which_model_it_asked_for() {
        let at = Instant::now();
        let mut d = Driver::new(1, "/w", Sandbox::ReadOnly, None, "m".into(), timing()).unwrap().with_model(Some("no-such")).unwrap();
        d.start(at);
        d.feed(&response(1, json!({})), at);
        d.feed(&response(2, json!({"thread": {"id": THREAD}})), at);
        d.feed(&response(3, json!({"turn": {"id": TURN}})), at);
        d.feed(&note("turn/started", json!({"threadId": THREAD, "turn": {"id": TURN}})), at);
        let r = results(&d.feed(&completed("failed", json!({"message": "The 'no-such' model is not supported"})), at).outs);
        assert_eq!(r[0]["result"], "The 'no-such' model is not supported (model no-such: pick another model in the chat's header)");
        // A stop is no failure of the model.
        let mut d = Driver::new(1, "/w", Sandbox::ReadOnly, None, "m".into(), timing()).unwrap().with_model(Some("gpt-6-luna")).unwrap();
        d.start(at);
        assert_eq!(results(&d.finish(None, true, ""))[0]["result"], "stopped");
    }

    #[test]
    fn the_programs_model_list_is_read_without_the_hidden_and_the_invalid_and_with_the_default_first() {
        assert_eq!(list_requests().len(), 3);
        assert!(list_requests()[2].contains("\"method\":\"model/list\""));
        let line = json!({"id": 2, "result": {"data": [
            {"id": "gpt-6-sol", "model": "gpt-6-sol", "displayName": "GPT-6-Sol", "isDefault": false, "hidden": false},
            {"id": "gpt-6-astra", "model": "gpt-6-astra", "displayName": "GPT-6-Astra", "isDefault": true, "hidden": false},
            {"id": "old", "model": "old", "displayName": "Old", "isDefault": false, "hidden": true},
            {"id": "bad id", "model": "bad id", "displayName": "Bad", "isDefault": false, "hidden": false},
            {"id": "plain", "model": "plain", "isDefault": false, "hidden": false}
        ], "nextCursor": null}}).to_string();
        let models = read_list(&line).unwrap().unwrap();
        assert_eq!(models.iter().map(|m| (m.id.as_str(), m.label.as_str(), m.default)).collect::<Vec<_>>(), [("gpt-6-astra", "GPT-6-Astra", true), ("gpt-6-sol", "GPT-6-Sol", false), ("plain", "plain", false)]);
        assert!(read_list(&json!({"id": 1, "result": {}}).to_string()).is_none(), "the answer to another request");
        assert!(read_list(&note("mcpServer/startupStatus/updated", json!({}))).is_none());
        assert!(read_list("not json").is_none());
        assert_eq!(read_list(&json!({"id": 2, "error": {"code": -32601, "message": "Method not found"}}).to_string()).unwrap(), Err("Method not found".to_owned()));
    }

    #[test]
    fn a_system_error_waits_for_the_programs_words_and_says_them_even_when_it_marked_them_retryable() {
        let at = Instant::now();
        let system = || note("thread/status/changed", json!({"threadId": THREAD, "status": {"type": "systemError"}}));
        // The words come after the status (measured with a model the account does not have).
        let (mut d, _) = running(None, at);
        let step = d.feed(&system(), at);
        assert!(step.outs.is_empty() && !step.close, "not the end yet");
        assert_eq!(writes(&step)[0]["method"], "thread/loaded/list", "the words are asked for");
        d.feed(&note("error", json!({"threadId": THREAD, "turnId": TURN, "willRetry": true, "error": {"message": "model not supported"}})), at);
        let r = results(&d.tick(at + Duration::from_secs(2)).outs);
        assert_eq!((r[0]["is_error"].clone(), r[0]["result"].clone()), (json!(true), json!("model not supported")));
        // Or in the turn's own end.
        let (mut d, _) = running(None, at);
        d.feed(&system(), at);
        let r = results(&d.feed(&completed("failed", json!({"message": "The model is not supported"})), at + Duration::from_millis(50)).outs);
        assert_eq!(r[0]["result"], "The model is not supported");
        // Or none.
        let (mut d, _) = running(None, at);
        d.feed(&system(), at);
        assert_eq!(results(&d.tick(at + Duration::from_secs(2)).outs)[0]["result"], "codex reported a system error");
    }

    #[test]
    fn the_services_json_error_is_shown_as_its_message() {
        let json = r#"{"type":"error","status":400,"error":{"type":"invalid_request_error","message":"The 'x' model is not supported when using Codex with a ChatGPT account.","code":"model_not_found"}}"#;
        assert_eq!(words(json), "The 'x' model is not supported when using Codex with a ChatGPT account.");
        assert_eq!(words("plain words\u{7}"), "plain words");
        assert_eq!(words(r#"{"message":"flat"}"#), "flat");
        assert_eq!(words("{not json"), "{not json");
    }

    #[test]
    fn the_model_words_are_only_on_a_turn_the_program_reported_as_failed() {
        let at = Instant::now();
        let with_model = || Driver::new(1, "/w", Sandbox::ReadOnly, None, "m".into(), timing()).unwrap().with_model(Some("gpt-6-luna")).unwrap();
        let mut d = with_model();
        d.start(at);
        let r = results(&d.tick(at + Duration::from_secs(60)).outs);
        assert!(!r[0]["result"].as_str().unwrap().contains("model gpt-6-luna"), "an unanswered start: {r:?}");
        let mut d = with_model();
        d.start(at);
        let r = results(&d.finish(Some(1), false, "boom"));
        assert!(!r[0]["result"].as_str().unwrap().contains("model gpt-6-luna"), "a program that ended: {r:?}");
        // A system error that comes before the turn's own start still ends it.
        let (mut d, _) = running(None, at);
        d.started = false;
        d.feed(&note("thread/status/changed", json!({"threadId": THREAD, "status": {"type": "systemError"}})), at);
        assert!(results(&d.tick(at + Duration::from_secs(2)).outs).len() == 1);
    }

    #[test]
    fn a_generated_picture_is_told_by_the_file_it_was_saved_to() {
        let at = Instant::now();
        let (mut d, _) = running(None, at);
        let outs = d.feed(&item("item/completed", json!({"type": "imageGeneration", "id": "i1", "status": "completed", "result": "base64…", "savedPath": "C:/Users/me/generated_images/a.png"})), at).outs;
        assert_eq!(lines(&outs)[0]["message"]["content"][0]["text"], "Generated image: C:/Users/me/generated_images/a.png");
        assert!(d.feed(&item("item/started", json!({"type": "imageGeneration", "id": "i2", "status": "inProgress"})), at).outs.is_empty());
        assert!(d.feed(&item("item/completed", json!({"type": "imageGeneration", "id": "i3", "status": "failed", "savedPath": null})), at).outs.is_empty());
        assert!(d.feed(&item("item/completed", json!({"type": "imageGeneration", "id": "i4", "status": "completed", "savedPath": null})), at).outs.is_empty());
        assert_eq!(d.ignored_note().unwrap(), "codex: not shown: imageGeneration×1", "a picture with no file is only counted");
    }

    #[test]
    fn the_network_is_off_unless_the_chat_was_made_with_it_and_a_read_only_chat_gets_it_as_the_turns_policy() {
        let at = Instant::now();
        // Off (the start): the thread's config says so and the turn carries no policy.
        let mut d = Driver::new(1, "/w", Sandbox::ReadOnly, None, "m".into(), timing()).unwrap();
        d.start(at);
        let w = writes(&d.feed(&response(1, json!({})), at));
        assert_eq!(w[1]["params"]["config"]["sandbox_workspace_write"]["network_access"], false);
        let w = writes(&d.feed(&response(2, json!({"thread": {"id": THREAD}})), at));
        assert!(w[0]["params"].get("sandboxPolicy").is_none());
        // On, read-only: the turn's policy names the network and nothing writable.
        let mut d = Driver::new(1, "/w", Sandbox::ReadOnly, None, "m".into(), timing()).unwrap().with_network(true);
        d.start(at);
        let w = writes(&d.feed(&response(1, json!({})), at));
        assert_eq!(w[1]["params"]["sandbox"], "read-only");
        let w = writes(&d.feed(&response(2, json!({"thread": {"id": THREAD}})), at));
        assert_eq!(w[0]["params"]["sandboxPolicy"], json!({"type": "readOnly", "networkAccess": true}));
        // On, workspace-write: the thread's config carries it, the turn has no policy of its own.
        let mut d = Driver::new(1, "/w", Sandbox::WorkspaceWrite, None, "m".into(), timing()).unwrap().with_network(true);
        d.start(at);
        let w = writes(&d.feed(&response(1, json!({})), at));
        assert_eq!(w[1]["params"]["config"]["sandbox_workspace_write"], json!({"network_access": true, "writable_roots": []}));
        let w = writes(&d.feed(&response(2, json!({"thread": {"id": THREAD}})), at));
        assert!(w[0]["params"].get("sandboxPolicy").is_none());
        // The file: no key when off, and a file from before has none.
        let engine = Engine::Codex { thread_id: None, sandbox: Sandbox::ReadOnly, model: None, network: true, effort: None, approvals: Approvals::Never };
        assert_eq!(serde_json::to_string(&engine).unwrap(), r#"{"program":"codex","sandbox":"read-only","network":true}"#);
        assert_eq!(serde_json::from_str::<Engine>(r#"{"program":"codex","sandbox":"read-only"}"#).unwrap(), Engine::Codex { thread_id: None, sandbox: Sandbox::ReadOnly, model: None, network: false, effort: None, approvals: Approvals::Never });
    }

    fn stream_text(outs: &[Out]) -> Vec<(String, String)> {
        lines(outs)
            .into_iter()
            .filter(|l| l["type"] == "stream_event")
            .map(|l| {
                let e = &l["event"];
                (e["type"].as_str().unwrap().to_owned(), e["delta"]["text"].as_str().or_else(|| e["delta"]["thinking"].as_str()).or_else(|| e["text"].as_str()).unwrap_or_default().to_owned())
            })
            .collect()
    }

    fn delta(method: &str, key: &str, text: &str) -> String {
        note(method, json!({"threadId": THREAD, "turnId": TURN, "itemId": "exec-1", key: text}))
    }

    #[test]
    fn streamed_words_are_held_a_moment_and_given_out_together_and_before_anything_else() {
        let at = Instant::now();
        let (mut d, _) = running(None, at);
        for (i, piece) in ["Hel", "lo ", "wor"].into_iter().enumerate() {
            let step = d.feed(&delta("item/agentMessage/delta", "delta", piece), at + Duration::from_millis(i as u64 * 10));
            assert!(step.outs.is_empty(), "held");
            assert_eq!(step.deadline, Some(at + LIVE_HOLD), "the clock is asked to look again when the hold ends");
        }
        let step = d.tick(at + Duration::from_millis(149));
        assert!(step.outs.is_empty());
        let step = d.tick(at + LIVE_HOLD);
        assert_eq!(stream_text(&step.outs), [("content_block_delta".to_owned(), "Hello wor".to_owned())]);
        assert_eq!(step.deadline, None, "nothing held any more");
        // Something that is not a piece gives out what is held first, in order.
        d.feed(&delta("item/agentMessage/delta", "delta", "ld"), at + Duration::from_millis(200));
        let step = d.feed(&item("item/completed", json!({"type": "agentMessage", "id": "m", "text": "Hello world", "phase": "final_answer"})), at + Duration::from_millis(210));
        let all = lines(&step.outs);
        assert_eq!((all[0]["type"].clone(), all[0]["event"]["delta"]["text"].clone()), (json!("stream_event"), json!("ld")));
        assert_eq!(all[1]["type"], "assistant", "then the finished message");
        // Enough of it at once is given out at once, and the turn's end gives out what is left before its result.
        let big = "x".repeat(LIVE_BYTES);
        assert_eq!(stream_text(&d.feed(&delta("item/agentMessage/delta", "delta", &big), at).outs).len(), 1);
        d.feed(&delta("item/agentMessage/delta", "delta", "tail"), at);
        let end = d.feed(&completed("completed", Value::Null), at);
        let all = lines(&end.outs);
        assert_eq!((all[0]["type"].clone(), all[1]["type"].clone()), (json!("stream_event"), json!("result")));
        // These lines are no event of the chat's log: they carry the engine and no parent.
        assert_eq!(all[0]["parent_tool_use_id"], Value::Null);
    }

    #[test]
    fn a_commands_output_comes_as_it_is_said_and_stands_in_for_an_empty_result() {
        let at = Instant::now();
        let (mut d, _) = running(None, at);
        d.feed(&item("item/started", json!({"type": "commandExecution", "id": "exec-1", "command": "slow", "status": "inProgress"})), at);
        d.feed(&delta("item/commandExecution/outputDelta", "delta", "line1\n"), at);
        d.feed(&delta("item/commandExecution/outputDelta", "delta", "line2\n"), at);
        let step = d.tick(at + LIVE_HOLD);
        assert_eq!(stream_text(&step.outs), [("tool_output_delta".to_owned(), "line1\nline2\n".to_owned())]);
        assert_eq!(lines(&step.outs)[0]["event"]["tool_use_id"], "cx7_exec-1", "the card of the command");
        // The item that ends it has no output: what was said is the card's output.
        let end = d.feed(&item("item/completed", json!({"type": "commandExecution", "id": "exec-1", "command": "slow", "aggregatedOutput": "", "exitCode": 0, "status": "completed"})), at);
        assert_eq!(lines(&end.outs)[0]["message"]["content"][0]["content"], "line1\nline2\n");
        // When it has, that is the output. And nothing past the limit is given out.
        d.feed(&item("item/started", json!({"type": "commandExecution", "id": "exec-2", "command": "big", "status": "inProgress"})), at);
        let mut given = 0;
        for _ in 0..40 {
            let step = d.feed(&json!({"method": "item/commandExecution/outputDelta", "params": {"threadId": THREAD, "turnId": TURN, "itemId": "exec-2", "delta": "y".repeat(1000)}}).to_string(), at);
            given += stream_text(&step.outs).iter().map(|(_, t)| t.len()).sum::<usize>();
        }
        given += stream_text(&d.tick(at + LIVE_HOLD).outs).iter().map(|(_, t)| t.len()).sum::<usize>();
        assert!(given >= OUTPUT_CHARS && given <= OUTPUT_CHARS + 1000, "{given}");
        let end = d.feed(&item("item/completed", json!({"type": "commandExecution", "id": "exec-2", "command": "big", "aggregatedOutput": "the whole", "exitCode": 0, "status": "completed"})), at);
        assert_eq!(lines(&end.outs)[0]["message"]["content"][0]["content"], "the whole");
        // What belongs to another turn is not taken in.
        let other = json!({"method": "item/commandExecution/outputDelta", "params": {"threadId": THREAD, "turnId": OLD_TURN, "itemId": "exec-1", "delta": "no"}}).to_string();
        assert!(d.feed(&other, at).outs.is_empty() && d.tick(at + LIVE_HOLD).outs.is_empty());
    }

    #[test]
    fn a_reasoning_summary_is_shown_as_it_is_written_and_kept_as_a_thinking_block() {
        let at = Instant::now();
        let (mut d, _) = running(None, at);
        let mut outs: Vec<Out> = Vec::new();
        let mut feed = |d: &mut Driver, line: String| outs.extend(d.feed(&line, at).outs);
        feed(&mut d, item("item/started", json!({"type": "reasoning", "id": "r1", "summary": [], "content": []})));
        feed(&mut d, note("item/reasoning/summaryPartAdded", json!({"threadId": THREAD, "turnId": TURN, "itemId": "r1", "summaryIndex": 0})));
        feed(&mut d, delta("item/reasoning/summaryTextDelta", "delta", "**Counting**"));
        feed(&mut d, note("item/reasoning/summaryPartAdded", json!({"threadId": THREAD, "turnId": TURN, "itemId": "r1", "summaryIndex": 1})));
        feed(&mut d, delta("item/reasoning/summaryTextDelta", "delta", "Then adding"));
        feed(&mut d, item("item/completed", json!({"type": "reasoning", "id": "r1", "summary": ["**Counting**", "Then adding"], "content": ["raw thoughts"]})));
        let all = lines(&outs);
        assert_eq!(all[0]["event"], json!({"type": "content_block_start", "content_block": {"type": "thinking"}}), "opened with the first words, not with the item");
        let written: String = all.iter().filter_map(|l| l["event"]["delta"]["thinking"].as_str()).collect();
        assert_eq!(written, "**Counting**\n\nThen adding", "the parts are apart by a blank line");
        let kinds: Vec<&str> = all.iter().map(|l| l["event"]["type"].as_str().unwrap_or("-")).collect();
        assert_eq!(kinds.last().copied(), Some("-"), "the kept block is the last line: {kinds:?}");
        assert!(kinds.contains(&"content_block_stop"));
        assert_eq!(all.last().unwrap()["message"]["content"][0], json!({"type": "thinking", "thinking": "**Counting**\n\nThen adding"}), "kept in the log; the raw reasoning is not");
        assert!(!outs.iter().any(|o| matches!(o, Out::Line(l) if l.contains("raw thoughts"))));
        // No summary: no block at all, nothing is kept, and no reasoning is counted as left out.
        let mut d2 = running(None, at).0;
        let started = d2.feed(&item("item/started", json!({"type": "reasoning", "id": "r2"})), at);
        let done = d2.feed(&item("item/completed", json!({"type": "reasoning", "id": "r2", "summary": [], "content": []})), at);
        assert!(started.outs.is_empty() && done.outs.is_empty());
        assert!(d2.ignored_note().is_none());
    }

    #[test]
    fn a_reasoning_effort_is_a_word_of_the_programs_and_the_turn_asks_for_summaries_always() {
        for ok in ["low", "medium", "high", "xhigh", "max", "ultra"] {
            assert!(valid_effort(ok), "{ok}");
        }
        for bad in ["", "l", "High", "x-high", "--effort", "a b", "toolongeffortname", "é", "low;rm"] {
            assert!(!valid_effort(bad), "{bad:?}");
            assert!(Driver::new(1, "/w", Sandbox::ReadOnly, None, "m".into(), timing()).unwrap().with_effort(Some(bad)).is_err());
        }
        let at = Instant::now();
        let turn_of = |effort: Option<&str>| {
            let mut d = Driver::new(1, "/w", Sandbox::ReadOnly, None, "m".into(), timing()).unwrap().with_effort(effort).unwrap();
            d.start(at);
            d.feed(&response(1, json!({})), at);
            writes(&d.feed(&response(2, json!({"thread": {"id": THREAD}})), at)).remove(0)
        };
        let with = turn_of(Some("high"));
        assert_eq!((with["params"]["effort"].clone(), with["params"]["summary"].clone()), (json!("high"), json!("auto")));
        let without = turn_of(None);
        assert!(without["params"].get("effort").is_none(), "no effort: the program is not told one");
        assert_eq!(without["params"]["summary"], "auto", "the summaries are asked for either way: the program keeps none for the conversation");
        // The file: no key when none, a word when there is one.
        let engine = Engine::Codex { thread_id: None, sandbox: Sandbox::ReadOnly, model: None, network: false, effort: Some("high".into()), approvals: Approvals::Never };
        assert_eq!(serde_json::to_string(&engine).unwrap(), r#"{"program":"codex","sandbox":"read-only","effort":"high"}"#);
        assert_eq!(serde_json::from_str::<Engine>(r#"{"program":"codex","sandbox":"read-only"}"#).unwrap(), Engine::Codex { thread_id: None, sandbox: Sandbox::ReadOnly, model: None, network: false, effort: None, approvals: Approvals::Never });
    }

    #[test]
    fn the_models_list_tells_the_efforts_each_takes_and_its_default() {
        let line = json!({"id": 2, "result": {"data": [
            {"model": "gpt-6-astra", "displayName": "A", "isDefault": true, "hidden": false, "defaultReasoningEffort": "low",
             "supportedReasoningEfforts": [{"reasoningEffort": "low", "description": "x"}, {"reasoningEffort": "ultra", "description": "y"}, {"reasoningEffort": "Not Valid"}]},
            {"model": "plain", "displayName": "P", "isDefault": false, "hidden": false}
        ]}}).to_string();
        let models = read_list(&line).unwrap().unwrap();
        assert_eq!((models[0].efforts.clone(), models[0].default_effort.clone()), (vec!["low".to_owned(), "ultra".to_owned()], Some("low".to_owned())));
        assert!(models[1].efforts.is_empty() && models[1].default_effort.is_none(), "a list that says nothing of efforts");
    }

    fn asking(approvals: Approvals, at: Instant) -> Driver {
        let mut d = Driver::new(7, "/w", Sandbox::ReadOnly, None, "hi".into(), timing()).unwrap().with_approvals(approvals);
        d.start(at);
        let w = writes(&d.feed(&response(1, json!({})), at));
        assert_eq!(w[1]["params"]["approvalPolicy"], approvals.name(), "the policy of the chat is the program's");
        d.feed(&response(2, json!({"thread": {"id": THREAD}})), at);
        d.feed(&response(3, json!({"turn": {"id": TURN}})), at);
        d.feed(&note("turn/started", json!({"threadId": THREAD, "turn": {"id": TURN}})), at);
        d
    }

    fn request(id: Value, method: &str, params: Value) -> String {
        json!({"id": id, "method": method, "params": params}).to_string()
    }

    fn asks(outs: &[Out]) -> Vec<CodexAsk> {
        outs.iter().filter_map(|o| if let Out::Ask(a) = o { Some(a.clone()) } else { None }).collect()
    }

    #[test]
    fn a_chat_made_to_ask_shows_the_question_and_writes_one_yes_or_no_with_the_programs_own_id() {
        let at = Instant::now();
        let mut d = asking(Approvals::OnRequest, at);
        d.feed(&item("item/started", json!({"type": "commandExecution", "id": "exec-1", "command": "touch x", "cwd": "/w", "status": "inProgress"})), at);
        let step = d.feed(&request(json!(0), "item/commandExecution/requestApproval", json!({"threadId": THREAD, "turnId": TURN, "itemId": "exec-1", "reason": "May I?\u{7}", "command": "touch x", "cwd": "/w", "availableDecisions": ["accept", {"acceptWithExecpolicyAmendment": {}}, "cancel"]})), at);
        assert!(step.write.is_empty(), "no answer is made up: the person is asked");
        let ask = asks(&step.outs).remove(0);
        assert_eq!((ask.kind, ask.command.as_deref(), ask.cwd.as_deref(), ask.reason.as_deref()), (AskKind::Command, Some("touch x"), Some("/w"), Some("May I?")));
        assert!(ask.key.starts_with("cxa7_"));
        // Yes: one line with the id as the program gave it, and nothing that remembers anything.
        let yes = d.answer(&ask.key, true, at);
        assert_eq!(writes(&yes), [json!({"id": 0, "result": {"decision": "accept"}})]);
        assert!(!yes.write[0].contains("Session") && !yes.write[0].contains("mendment"));
        assert!(d.answer(&ask.key, true, at).write.is_empty(), "answered once");
        assert!(d.answer("cxa7_99", true, at).write.is_empty(), "a question that is not waiting");
        // No, with a text id.
        let step = d.feed(&request(json!("s1"), "item/commandExecution/requestApproval", json!({"threadId": THREAD, "turnId": TURN, "itemId": "exec-1"})), at);
        let ask2 = asks(&step.outs).remove(0);
        assert_eq!(ask2.command.as_deref(), Some("touch x"), "told from the item when the request has none of its own");
        assert_eq!(writes(&d.answer(&ask2.key, false, at)), [json!({"id": "s1", "result": {"decision": "decline"}})]);
    }

    #[test]
    fn a_change_is_asked_about_with_the_files_its_item_told_and_what_cannot_be_told_is_declined_at_once() {
        let at = Instant::now();
        let mut d = asking(Approvals::OnRequest, at);
        d.feed(&item("item/started", json!({"type": "fileChange", "id": "exec-f", "status": "inProgress", "changes": [{"path": "/w/a.txt", "kind": {"type": "add"}, "diff": "hi\n"}]})), at);
        let step = d.feed(&request(json!(3), "item/fileChange/requestApproval", json!({"threadId": THREAD, "turnId": TURN, "itemId": "exec-f", "reason": null, "grantRoot": null})), at);
        let ask = asks(&step.outs).remove(0);
        assert_eq!((ask.kind, ask.paths.clone(), ask.diff.as_str()), (AskKind::FileChange, vec!["/w/a.txt".to_owned()], "hi\n"));
        // Nothing to show: no command, or no file: declined, never asked.
        let step = d.feed(&request(json!(4), "item/commandExecution/requestApproval", json!({"threadId": THREAD, "turnId": TURN, "itemId": "unknown"})), at);
        assert!(asks(&step.outs).is_empty());
        assert_eq!(writes(&step)[0], json!({"id": 4, "result": {"decision": "decline"}}));
        let step = d.feed(&request(json!(5), "item/fileChange/requestApproval", json!({"threadId": THREAD, "turnId": TURN, "itemId": "unknown"})), at);
        assert_eq!(writes(&step)[0]["result"]["decision"], "decline");
        // Another thread's or turn's question is not this chat's to ask about.
        let step = d.feed(&request(json!(6), "item/commandExecution/requestApproval", json!({"threadId": "other", "turnId": TURN, "command": "sudo reboot"})), at);
        assert_eq!(writes(&step)[0]["result"]["decision"], "decline");
        // Only the two questions are asked; anything else is refused as before.
        let step = d.feed(&request(json!(8), "item/tool/requestUserInput", json!({"threadId": THREAD, "turnId": TURN})), at);
        assert_eq!(writes(&step)[0]["error"]["code"], -32601);
    }

    #[test]
    fn a_chat_that_never_asks_declines_the_question_without_showing_it() {
        let at = Instant::now();
        let mut d = asking(Approvals::Never, at);
        let step = d.feed(&request(json!(0), "item/commandExecution/requestApproval", json!({"threadId": THREAD, "turnId": TURN, "command": "touch x", "cwd": "/w"})), at);
        assert!(asks(&step.outs).is_empty());
        assert_eq!(writes(&step)[0], json!({"id": 0, "result": {"decision": "decline"}}));
    }

    #[test]
    fn a_question_that_is_answered_elsewhere_or_left_when_the_turn_ends_is_gone_and_too_many_are_declined() {
        let at = Instant::now();
        let mut d = asking(Approvals::OnRequest, at);
        let mut keys = Vec::new();
        for n in 0..MAX_ASKS {
            let step = d.feed(&request(json!(n), "item/commandExecution/requestApproval", json!({"threadId": THREAD, "turnId": TURN, "command": "c", "cwd": "/w"})), at);
            keys.push(asks(&step.outs).remove(0).key);
        }
        let over = d.feed(&request(json!(99), "item/commandExecution/requestApproval", json!({"threadId": THREAD, "turnId": TURN, "command": "c", "cwd": "/w"})), at);
        assert!(asks(&over.outs).is_empty() && writes(&over)[0]["result"]["decision"] == "decline", "too many wait");
        // The program says it has the answer (id 0): that question is gone.
        let step = d.feed(&note("serverRequest/resolved", json!({"threadId": THREAD, "requestId": 0})), at);
        assert_eq!(step.outs, [Out::AskGone(keys[0].clone())]);
        assert!(d.answer(&keys[0], true, at).write.is_empty());
        // The turn's end: what waits goes before the result, and nothing is written for it afterwards.
        let end = d.feed(&completed("completed", Value::Null), at);
        let gone: Vec<&Out> = end.outs.iter().filter(|o| matches!(o, Out::AskGone(_))).collect();
        assert_eq!(gone.len(), MAX_ASKS - 1);
        assert!(matches!(end.outs.last(), Some(Out::Line(l)) if l.contains("\"type\":\"result\"")));
        assert!(d.answer(&keys[1], true, at).write.is_empty(), "a turn that is over takes no answer");
    }

    #[test]
    fn approvals_are_in_the_file_only_when_asked_for_and_a_file_from_before_has_none() {
        let engine = Engine::Codex { thread_id: None, sandbox: Sandbox::ReadOnly, model: None, network: false, effort: None, approvals: Approvals::OnRequest };
        let text = serde_json::to_string(&engine).unwrap();
        assert_eq!(text, r#"{"program":"codex","sandbox":"read-only","approvals":"on-request"}"#);
        assert_eq!(serde_json::from_str::<Engine>(&text).unwrap(), engine);
        assert!(serde_json::from_str::<Engine>(r#"{"program":"codex","sandbox":"read-only","approvals":"always"}"#).is_err(), "no third kind");
        assert!(serde_json::from_str::<Engine>(r#"{"program":"codex","sandbox":"read-only"}"#).unwrap() == Engine::Codex { thread_id: None, sandbox: Sandbox::ReadOnly, model: None, network: false, effort: None, approvals: Approvals::Never });
    }

    #[test]
    fn what_cannot_be_shown_whole_is_never_asked_about_and_so_is_a_request_for_more_than_this_one_thing() {
        let at = Instant::now();
        let mut d = asking(Approvals::OnRequest, at);
        let declined = |d: &mut Driver, id: u64, params: Value, method: &str| {
            let step = d.feed(&request(json!(id), method, params), at);
            assert!(asks(&step.outs).is_empty(), "asked about: {step:?}");
            assert_eq!(writes(&step)[0], json!({"id": id, "result": {"decision": "decline"}}));
        };
        let base = |extra: Value| {
            let mut p = json!({"threadId": THREAD, "turnId": TURN, "command": "touch x", "cwd": "/w"});
            for (k, v) in extra.as_object().unwrap() {
                p[k] = v.clone();
            }
            p
        };
        // A command longer than the card shows, or with a control character (shown as another text, or not at all): declined, not cut.
        declined(&mut d, 1, base(json!({"command": "x".repeat(ASK_TEXT + 1)})), "item/commandExecution/requestApproval");
        declined(&mut d, 2, base(json!({"command": "echo a\u{1b}[2K b"})), "item/commandExecution/requestApproval");
        declined(&mut d, 3, base(json!({"cwd": "/w\u{0}x"})), "item/commandExecution/requestApproval");
        declined(&mut d, 5, base(json!({"command": "echo \u{202e}cba"})), "item/commandExecution/requestApproval");
        declined(&mut d, 6, base(json!({"command": "ls\u{200b}x"})), "item/commandExecution/requestApproval");
        // The longest that is shown whole is asked about, as it is (a line break and a tab stay).
        let long = format!("{}\n\tdone", "y".repeat(ASK_TEXT - 7));
        let step = d.feed(&request(json!(4), "item/commandExecution/requestApproval", base(json!({"command": long.clone()}))), at);
        assert_eq!(asks(&step.outs)[0].command.as_deref(), Some(long.as_str()));
        // More than this one command or change: a root for the session, a network approval, more permissions.
        for (n, extra) in [json!({"grantRoot": "/w"}), json!({"networkApprovalContext": {"host": "example.com"}}), json!({"additionalPermissions": {"x": 1}})].into_iter().enumerate() {
            declined(&mut d, 10 + n as u64, base(extra), "item/commandExecution/requestApproval");
        }
        // A null of those fields is nothing.
        let step = d.feed(&request(json!(20), "item/commandExecution/requestApproval", base(json!({"grantRoot": null, "reason": null}))), at);
        assert_eq!(asks(&step.outs).len(), 1);
        // A change with more files than the card lists, or a diff it would cut: declined.
        let many: Vec<Value> = (0..=ASK_FILES).map(|n| json!({"path": format!("/w/f{n}.txt"), "kind": {"type": "add"}, "diff": "x\n"})).collect();
        d.feed(&item("item/started", json!({"type": "fileChange", "id": "many", "status": "inProgress", "changes": many})), at);
        declined(&mut d, 30, json!({"threadId": THREAD, "turnId": TURN, "itemId": "many"}), "item/fileChange/requestApproval");
        d.feed(&item("item/started", json!({"type": "fileChange", "id": "big", "status": "inProgress", "changes": [{"path": "/w/a.txt", "kind": {"type": "add"}, "diff": "z".repeat(ASK_DIFF + 1)}]})), at);
        declined(&mut d, 31, json!({"threadId": THREAD, "turnId": TURN, "itemId": "big"}), "item/fileChange/requestApproval");
        d.feed(&item("item/started", json!({"type": "fileChange", "id": "ok", "status": "inProgress", "changes": [{"path": "/w/a.txt", "kind": {"type": "add"}, "diff": "z".repeat(ASK_DIFF)}]})), at);
        let step = d.feed(&request(json!(32), "item/fileChange/requestApproval", json!({"threadId": THREAD, "turnId": TURN, "itemId": "ok"})), at);
        assert_eq!(asks(&step.outs)[0].diff.chars().count(), ASK_DIFF, "the diff that fits is told whole");
        // An item whose command was too long is not asked about even when the request has a short one of its own.
        d.feed(&item("item/started", json!({"type": "commandExecution", "id": "longitem", "command": "w".repeat(ASK_TEXT + 5), "status": "inProgress"})), at);
        declined(&mut d, 33, json!({"threadId": THREAD, "turnId": TURN, "itemId": "longitem", "command": "short"}), "item/commandExecution/requestApproval");
    }
}
