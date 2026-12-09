//! A stand-in `codex app-server`: a shell script that answers the way the real program was measured to (codex-cli 0.156.1) and records
//! what it is given. Unix only. What the turn does is chosen by the person's message (its first word), which is how the tests steer it:
//! `FAIL…` ends the program with 1 after the turn began, `SLEEP…` waits 30 s, `ASK…` asks this app for an approval first, `PATCH…` makes
//! three file changes, `NOCOMPLETE…` never sends `turn/completed`, `SLOWEXIT…` takes a second to exit after its stdin is closed, `HANG…`
//! never exits on its own, and `CLOSEOUT…` / `CLOSEAFTER…` close their stdout and then hang, before / after the turn's end, and `STREAM…` tells a reasoning summary,
//! a command's output and the answer piece by piece (the command's completed item has no output of its own, as the real program's sometimes has not). Like the real program, it says `turn/completed` only when it receives another request after the thread went idle.
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

pub const THREAD: &str = "01a246a3-eccf-7390-b54c-5dea6e299133";
pub const TURN: &str = "01a247ee-2a77-7870-9926-c21e1d324d0f";

/// The files a stand-in writes: `log` (its arguments, account folder, working folder and message), `requests` (every line it was sent,
/// as it was sent) and `marker` (a line for every turn that was allowed to finish).
pub struct Files {
    pub log: PathBuf,
    pub requests: PathBuf,
    pub marker: PathBuf,
}

impl Files {
    pub fn in_dir(dir: &Path) -> Self {
        Self { log: dir.join("codex.log"), requests: dir.join("requests.jsonl"), marker: dir.join("finished-turns") }
    }

    /// The program's own words, one per line sent to it.
    pub fn requests(&self) -> Vec<serde_json::Value> {
        std::fs::read_to_string(&self.requests).unwrap_or_default().lines().filter_map(|l| serde_json::from_str(l).ok()).collect()
    }

    /// The start lines of the stand-in, one per program started.
    pub fn invocations(&self) -> Vec<String> {
        std::fs::read_to_string(&self.log).unwrap_or_default().lines().filter(|l| l.starts_with("ARGS ")).map(str::to_owned).collect()
    }
}

/// `init_reply` is the answer to `initialize` (`None`: no answer at all).
pub fn install(path: &Path, files: &Files, init_reply: Option<&str>) {
    let init = match init_reply {
        Some(reply) => format!("note '{reply}'"),
        None => ":".to_owned(),
    };
    let body = SCRIPT
        .replace("@LOG@", &files.log.display().to_string())
        .replace("@REQ@", &files.requests.display().to_string())
        .replace("@MARKER@", &files.marker.display().to_string())
        .replace("@THREAD@", THREAD)
        .replace("@TURN@", TURN)
        .replace("@INIT@", &init);
    std::fs::write(path, body).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

pub const OK_INIT: &str = r#"{"id":1,"result":{"userAgent":"app-client/0.156.1","codexHome":"/h","platformFamily":"unix","platformOs":"linux"}}"#;

const SCRIPT: &str = r#"#!/bin/sh
{ echo "ARGS $*"; echo "HOME $CODEX_HOME"; echo "CWD $(pwd)"; } >> '@LOG@'
MSG=''
T='@THREAD@'
U='@TURN@'
note() { printf '%s\n' "$1"; }
while IFS= read -r line; do
  printf '%s\n' "$line" >> '@REQ@'
  case "$line" in
    *'"method":"initialize"'*)
      @INIT@
      ;;
    *'"method":"thread/start"'*|*'"method":"thread/resume"'*)
      note '{"method":"thread/status/changed","params":{"threadId":"'$T'","status":{"type":"idle"}}}'
      note '{"id":2,"result":{"thread":{"id":"'$T'"},"sandbox":{"type":"readOnly"}}}'
      ;;
    *'"method":"turn/start"'*)
      MSG=$(printf '%s' "$line" | sed 's/.*"text":"\([^"]*\)".*/\1/')
      echo "MSG $MSG" >> '@LOG@'
      note '{"id":3,"result":{"turn":{"id":"'$U'","items":[],"status":"inProgress"}}}'
      note '{"method":"thread/status/changed","params":{"threadId":"'$T'","status":{"type":"active","activeFlags":[]}}}'
      note '{"method":"turn/started","params":{"threadId":"'$T'","turn":{"id":"'$U'","status":"inProgress"}}}'
      note '{"method":"mcpServer/startupStatus/updated","params":{"name":"x","status":"ready"}}'
      case "$MSG" in
        FAIL*) echo 'Error: boom' >&2; exit 1;;
        SLEEP*) sleep 30;;
        CLOSEOUT*) exec >&-; sleep 30;;
        ASKFILE*)
          note '{"method":"item/started","params":{"threadId":"'$T'","turnId":"'$U'","item":{"type":"fileChange","id":"exec-f","status":"inProgress","changes":[{"path":"/w/new.txt","kind":{"type":"add"},"diff":"hi\n"}]}}}'
          note '{"id":7,"method":"item/fileChange/requestApproval","params":{"threadId":"'$T'","turnId":"'$U'","itemId":"exec-f","reason":null,"grantRoot":null}}'
          IFS= read -r reply
          printf '%s\n' "$reply" >> '@REQ@'
          ;;
        ASK*)
          note '{"method":"item/started","params":{"threadId":"'$T'","turnId":"'$U'","item":{"type":"commandExecution","id":"exec-a","command":"touch x","cwd":"/w","aggregatedOutput":null,"exitCode":null,"status":"inProgress"}}}'
          note '{"id":"s1","method":"item/commandExecution/requestApproval","params":{"threadId":"'$T'","turnId":"'$U'","itemId":"exec-a","reason":"why this","command":"touch x","cwd":"/w"}}'
          IFS= read -r reply
          printf '%s\n' "$reply" >> '@REQ@'
          ;;
      esac
      case "$MSG" in
        STREAM*)
          note '{"method":"item/started","params":{"threadId":"'$T'","turnId":"'$U'","item":{"type":"reasoning","id":"rs_1","summary":[],"content":[]}}}'
          note '{"method":"item/reasoning/summaryTextDelta","params":{"threadId":"'$T'","turnId":"'$U'","itemId":"rs_1","summaryIndex":0,"delta":"**Weighing it**"}}'
          note '{"method":"item/completed","params":{"threadId":"'$T'","turnId":"'$U'","item":{"type":"reasoning","id":"rs_1","summary":["**Weighing it**"],"content":[]}}}'
          note '{"method":"item/started","params":{"threadId":"'$T'","turnId":"'$U'","item":{"type":"commandExecution","id":"exec-s","command":"slow","aggregatedOutput":null,"exitCode":null,"status":"inProgress"}}}'
          note '{"method":"item/commandExecution/outputDelta","params":{"threadId":"'$T'","turnId":"'$U'","itemId":"exec-s","delta":"out1\n"}}'
          note '{"method":"item/commandExecution/outputDelta","params":{"threadId":"'$T'","turnId":"'$U'","itemId":"exec-s","delta":"out2\n"}}'
          note '{"method":"item/completed","params":{"threadId":"'$T'","turnId":"'$U'","item":{"type":"commandExecution","id":"exec-s","command":"slow","aggregatedOutput":"","exitCode":0,"status":"completed"}}}'
          note '{"method":"item/agentMessage/delta","params":{"threadId":"'$T'","turnId":"'$U'","itemId":"msg_s","delta":"Stre"}}'
          note '{"method":"item/agentMessage/delta","params":{"threadId":"'$T'","turnId":"'$U'","itemId":"msg_s","delta":"am"}}'
          ;;
      esac
      note '{"method":"item/completed","params":{"threadId":"'$T'","turnId":"'$U'","item":{"type":"commandExecution","id":"exec-1","command":"ls","aggregatedOutput":"a.txt","exitCode":0,"status":"completed"}}}'
      case "$MSG" in
        PATCH*)
          note '{"method":"item/completed","params":{"threadId":"'$T'","turnId":"'$U'","item":{"type":"fileChange","id":"exec-2","status":"completed","changes":[{"path":"/w/hello.txt","kind":{"type":"update","move_path":null},"diff":"@@ -1 +1,2 @@\n hi\n+there\n"},{"path":"/w/new.txt","kind":{"type":"add"},"diff":"new\n"},{"path":"/w/old.txt","kind":{"type":"delete"},"diff":"a\nb\n"}]}}}'
          ;;
      esac
      note '{"method":"thread/tokenUsage/updated","params":{"threadId":"'$T'","turnId":"'$U'","tokenUsage":{"total":{"totalTokens":16,"inputTokens":14,"cachedInputTokens":4,"cacheWriteInputTokens":0,"outputTokens":2,"reasoningOutputTokens":0},"last":{"totalTokens":16,"inputTokens":14,"cachedInputTokens":4,"cacheWriteInputTokens":0,"outputTokens":2,"reasoningOutputTokens":0},"modelContextWindow":258400}}}'
      note '{"method":"item/completed","params":{"threadId":"'$T'","turnId":"'$U'","item":{"type":"agentMessage","id":"msg_1","text":"ok: '"$MSG"'","phase":"final_answer"}}}'
      note '{"method":"thread/status/changed","params":{"threadId":"'$T'","status":{"type":"idle"}}}'
      ;;
    *'"method":"model/list"'*)
      note '{"id":2,"result":{"data":[{"id":"gpt-6-sol","model":"gpt-6-sol","displayName":"GPT-6-Sol","isDefault":false,"hidden":false},{"id":"gpt-6-astra","model":"gpt-6-astra","displayName":"GPT-6-Astra","isDefault":true,"hidden":false},{"id":"old","model":"old","displayName":"Old","isDefault":false,"hidden":true},{"id":"bad id","model":"bad id","displayName":"Bad","isDefault":false,"hidden":false}],"nextCursor":null}}'
      ;;
    *'"method":"thread/loaded/list"'*)
      note '{"id":4,"result":{"data":[]}}'
      case "$MSG" in
        NOCOMPLETE*) ;;
        *) note '{"method":"turn/completed","params":{"threadId":"'$T'","turn":{"id":"'$U'","items":[],"status":"completed","error":null}}}';;
      esac
      case "$MSG" in CLOSEAFTER*) exec >&-; sleep 30;; esac
      ;;
  esac
done
case "$MSG" in
  SLOWEXIT*) sleep 1; echo finished >> '@MARKER@';;
  HANG*) sleep 30;;
esac
"#;
