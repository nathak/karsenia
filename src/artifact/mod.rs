//! Artifacts: a page of HTML, a drawing (SVG), a diagram (Mermaid) or a Markdown text that a chat made, shown in a sandbox next to the chat. What is in one is
//! the model's output and nobody's promise: it is only ever served by `server` (own port, own origin, no token), with a header that
//! sandboxes it and shuts the network, and never read or run by the app itself.
mod markdown;
pub mod server;

use std::collections::{HashMap, VecDeque};
use std::sync::Mutex;

use serde::Serialize;

/// The most a single artifact may hold.
pub const MAX_BYTES: usize = 512 * 1024;
/// How many are kept in memory (the oldest go first).
pub const KEEP: usize = 64;
/// A title is cut to this many characters.
const TITLE: usize = 120;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Html,
    Svg,
    Mermaid,
    Markdown,
}

impl TryFrom<&str> for Kind {
    type Error = ();

    /// From the name after the fence (```html), a file's extension (without the dot) or a tool's argument; case does not matter.
    fn try_from(name: &str) -> Result<Self, ()> {
        match name.trim().to_ascii_lowercase().as_str() {
            "html" | "htm" => Ok(Kind::Html),
            "svg" => Ok(Kind::Svg),
            "mermaid" | "mmd" => Ok(Kind::Mermaid),
            "markdown" | "md" => Ok(Kind::Markdown),
            _ => Err(()),
        }
    }
}

#[derive(Debug, Clone)]
pub struct Artifact {
    pub id: String,
    pub sid: String,
    pub title: String,
    pub kind: Kind,
    pub text: String,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Refused {
    Empty,
    TooBig,
}

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Refused::Empty => f.write_str("the artifact is empty"),
            Refused::TooBig => write!(f, "the artifact is over {} KiB", MAX_BYTES / 1024),
        }
    }
}

#[derive(Default)]
struct Inner {
    by_id: HashMap<String, Artifact>,
    order: VecDeque<String>,
}

/// The artifacts held in memory: at most `KEEP`, the oldest dropped first.
#[derive(Default)]
pub struct Store {
    inner: Mutex<Inner>,
}

impl Store {
    pub fn put(&self, sid: &str, title: &str, kind: Kind, text: &str) -> Result<Artifact, Refused> {
        if text.trim().is_empty() {
            return Err(Refused::Empty);
        }
        if text.len() > MAX_BYTES {
            return Err(Refused::TooBig);
        }
        let title: String = title.lines().next().unwrap_or("").chars().filter(|c| !c.is_control()).take(TITLE).collect();
        let art = Artifact { id: crate::random_hex(16), sid: sid.chars().take(64).collect(), title: title.trim().to_owned(), kind, text: text.to_owned() };
        let mut inner = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        inner.by_id.insert(art.id.clone(), art.clone());
        inner.order.push_back(art.id.clone());
        while inner.order.len() > KEEP {
            if let Some(old) = inner.order.pop_front() {
                inner.by_id.remove(&old);
            }
        }
        Ok(art)
    }

    pub fn get(&self, id: &str) -> Option<Artifact> {
        self.inner.lock().unwrap_or_else(|p| p.into_inner()).by_id.get(id).cloned()
    }

    #[cfg(test)]
    fn len(&self) -> usize {
        self.inner.lock().unwrap().by_id.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_kind_is_read_from_a_fence_an_extension_or_an_argument() {
        for (name, kind) in [("html", Kind::Html), ("HTM", Kind::Html), (" svg ", Kind::Svg), ("mermaid", Kind::Mermaid), ("mmd", Kind::Mermaid), ("md", Kind::Markdown), ("Markdown", Kind::Markdown)] {
            assert_eq!(Kind::try_from(name), Ok(kind), "{name}");
        }
        for name in ["", "js", "mdx", "html5"] {
            assert!(Kind::try_from(name).is_err(), "{name}");
        }
    }

    #[test]
    fn an_empty_or_huge_artifact_is_refused_and_the_oldest_go_first() {
        let store = Store::default();
        assert_eq!(store.put("s", "t", Kind::Html, " \n").unwrap_err(), Refused::Empty);
        assert_eq!(store.put("s", "t", Kind::Html, &"x".repeat(MAX_BYTES + 1)).unwrap_err(), Refused::TooBig);
        assert!(store.put("s", "t", Kind::Html, &"x".repeat(MAX_BYTES)).is_ok());
        let first = store.put("s", "first\nsecond line", Kind::Svg, "<svg/>").unwrap();
        assert_eq!(first.title, "first");
        for _ in 0..KEEP {
            store.put("s", "", Kind::Mermaid, "graph TD; A-->B").unwrap();
        }
        assert_eq!(store.len(), KEEP);
        assert!(store.get(&first.id).is_none());
    }
}
