//! `artifact_preview` {sid, kind, text, title?}: a page asks to see a piece of what a chat wrote (a fenced block) as an artifact.
//! `artifact_file` {sid, path}: the same for a file of the chat's project, read under the editor's own rules. Both are answered with an
//! `artifact` message with the address to put in a frame. Nothing is run here: the text is only stored and served.
use std::path::{Path, PathBuf};

use serde_json::{json, Value};
use tokio::sync::mpsc::UnboundedSender;

use super::{fs_ops, plain, project_fs, AppState};
use crate::artifact::{Artifact, Kind};

pub(crate) fn handle(state: &AppState, op: &Value, out: &UnboundedSender<String>) {
    let fail = |message: String| {
        let _ = out.send(plain("error", None, json!({"message": message})));
    };
    if state.art_port == 0 {
        return fail("the artifact server is off".into());
    }
    let (Some(kind), Some(text)) = (op["kind"].as_str().and_then(|k| Kind::try_from(k).ok()), op["text"].as_str()) else {
        return fail("an artifact needs a kind (html, svg, mermaid or markdown) and text".into());
    };
    let sid = op["sid"].as_str().unwrap_or_default();
    let title = op["title"].as_str().unwrap_or_default();
    match state.artifacts.put(sid, title, kind, text) {
        Ok(art) => {
            let _ = out.send(reply(state.art_port, sid, &art, &op["req"]));
        }
        Err(refused) => fail(refused.to_string()),
    }
}

fn reply(art_port: u16, sid: &str, art: &Artifact, req: &Value) -> String {
    plain("artifact", Some(sid), json!({"id": art.id, "kind": art.kind, "title": art.title, "url": format!("http://127.0.0.1:{art_port}/a/{}", art.id), "req": req}))
}

pub(crate) fn handle_file(state: &AppState, op: &Value, out: &UnboundedSender<String>) {
    let (registry, artifacts, art_port, out) = (state.registry.clone(), state.artifacts.clone(), state.art_port, out.clone());
    let sid = op["sid"].as_str().unwrap_or_default().to_owned();
    let wanted = op["path"].as_str().unwrap_or_default().to_owned();
    let req = op["req"].clone();
    tokio::spawn(async move {
        let found = async {
            if art_port == 0 {
                return Err("the artifact server is off".to_owned());
            }
            let handle = registry.get(&sid).ok_or("no such session")?;
            let info = handle.info().await.ok_or("no such session")?;
            let (project, data_dir, home, sid) = (info.meta.cwd.clone(), registry.dir().to_path_buf(), crate::platform::home_dir(), sid.clone());
            tokio::task::spawn_blocking(move || {
                let root = fs_ops::check_project(&project, &data_dir, home.as_deref(), false)?;
                let file = project_fs::read_text_in(&root, &project_rel(&root, &wanted)?)?;
                // The kind and the title are the real file's: a link named like a page does not turn another file into one.
                let kind = file_kind(&file.real).ok_or("only html, svg, mermaid and markdown files can be previewed")?;
                let title = file.real.rsplit('/').next().unwrap_or_default();
                artifacts.put(&sid, title, kind, &file.text).map_err(|refused| refused.to_string())
            })
            .await
            .map_err(|_| "the file cannot be read".to_owned())?
        }
        .await;
        let _ = out.send(match found {
            Ok(art) => reply(art_port, &sid, &art, &req),
            Err(message) => plain("error", None, json!({"message": message})),
        });
    });
}

/// A path as a tool gave it (absolute, or relative to the project) as the project-relative `/` path the file rules take. This only
/// locates the file; `read_text_in` judges it again.
fn project_rel(root: &Path, wanted: &str) -> Result<String, String> {
    let outside = || "no such file in the project folder".to_owned();
    if wanted.is_empty() || wanted.len() > 4096 || wanted.contains('\0') {
        return Err(outside());
    }
    let joined = if Path::new(wanted).is_absolute() { PathBuf::from(wanted) } else { root.join(wanted) };
    let real = joined.canonicalize().map_err(|_| outside())?;
    let parts: Option<Vec<&str>> = real.strip_prefix(root).map_err(|_| outside())?.components().map(|c| c.as_os_str().to_str()).collect();
    parts.filter(|p| !p.is_empty()).map(|p| p.join("/")).ok_or_else(outside)
}

fn file_kind(real: &str) -> Option<Kind> {
    let name = real.rsplit('/').next()?;
    Kind::try_from(name.rsplit_once('.')?.1).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_path_inside_the_project_is_taken() {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path().canonicalize().unwrap();
        let root = base.join("p");
        std::fs::create_dir_all(root.join("sub")).unwrap();
        std::fs::write(root.join("sub/a.html"), "x").unwrap();
        std::fs::write(base.join("x.html"), "x").unwrap();
        assert_eq!(project_rel(&root, "sub/a.html").as_deref(), Ok("sub/a.html"));
        assert_eq!(project_rel(&root, root.join("sub/a.html").to_str().unwrap()).as_deref(), Ok("sub/a.html"));
        for wanted in ["", ".", "../x.html", "gone.html", base.join("x.html").to_str().unwrap()] {
            assert!(project_rel(&root, wanted).is_err(), "{wanted}");
        }
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(base.join("x.html"), root.join("out.html")).unwrap();
            assert!(project_rel(&root, "out.html").is_err());
        }
    }

    #[test]
    fn the_kind_is_read_from_the_files_extension() {
        for (name, kind) in [("a.HTM", Some(Kind::Html)), ("d/b.svg", Some(Kind::Svg)), ("c.mmd", Some(Kind::Mermaid)), ("d.js", None), (".env", None), ("html", None), ("README.md", Some(Kind::Markdown)), ("x.markdown", Some(Kind::Markdown))] {
            assert_eq!(file_kind(name), kind, "{name}");
        }
    }
}
