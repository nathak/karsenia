//! What the desktop window shows of a project's dependency graph (the `fs_graph` answer): one summary line, the files most others use,
//! the cycles as text, and the Mermaid text to copy. The picture itself is drawn by the web page; here there is a list.
use serde_json::Value;

use super::i18n::{fill, tr, Lang};

pub struct DepsView {
    pub summary: String,
    /// (the number of files that use it, the path), the most used first.
    pub top: Vec<(String, String)>,
    /// One line per cycle: `a → b → a`.
    pub cycles: Vec<String>,
    /// The graph as Mermaid text.
    pub mermaid: String,
    pub empty: bool,
}

const TOP: usize = 20;
const CYCLES: usize = 50;

pub fn view(data: &Value, lang: Lang) -> DepsView {
    let graph = &data["graph"];
    let nodes = graph["nodes"].as_array().cloned().unwrap_or_default();
    let path_of = |id: &Value| id.as_u64().and_then(|i| nodes.get(i as usize)).and_then(|n| n["path"].as_str()).unwrap_or("?").to_owned();
    let linked = nodes.iter().filter(|n| n["inn"].as_u64().unwrap_or(0) + n["out"].as_u64().unwrap_or(0) > 0).count();
    let edges = graph["edges"].as_array().map_or(0, Vec::len);
    let cycles: Vec<String> = graph["cycles"]
        .as_array()
        .map(|all| {
            all.iter()
                .take(CYCLES)
                .map(|members| {
                    let names: Vec<String> = members.as_array().map(|m| m.iter().map(&path_of).collect()).unwrap_or_default();
                    match names.first() {
                        Some(first) => format!("{} → {first}", names.join(" → ")),
                        None => String::new(),
                    }
                })
                .collect()
        })
        .unwrap_or_default();
    let cycle_count = graph["cycles"].as_array().map_or(0, Vec::len);
    let mut top: Vec<(u64, String)> = nodes.iter().filter_map(|n| Some((n["inn"].as_u64().filter(|c| *c > 0)?, n["path"].as_str()?.to_owned()))).collect();
    top.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    top.truncate(TOP);
    let mut summary = fill(&tr(lang, "dep_summary"), &[("n", linked.to_string()), ("e", edges.to_string()), ("c", cycle_count.to_string())]);
    let cut = graph["truncated"].as_object().is_some_and(|t| t.values().any(|v| v == &Value::Bool(true)));
    if cut {
        summary.push_str(" · ");
        summary.push_str(&tr(lang, "dep_truncated"));
    }
    DepsView { summary, top: top.into_iter().map(|(n, p)| (n.to_string(), p)).collect(), cycles, mermaid: data["mermaid"].as_str().unwrap_or_default().to_owned(), empty: linked == 0 }
}

/// What goes to the clipboard: the Mermaid text in a fence, as GitHub, Notion and the chats take it.
pub fn clipboard_text(mermaid: &str) -> String {
    format!("```mermaid\n{mermaid}```\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn data() -> Value {
        json!({
            "graph": {
                "nodes": [
                    {"path": "a.ts", "inn": 0, "out": 1}, {"path": "b.ts", "inn": 2, "out": 1}, {"path": "c.ts", "inn": 1, "out": 1}, {"path": "lonely.ts", "inn": 0, "out": 0}
                ],
                "edges": [[0, 1, "import"], [1, 2, "import"], [2, 1, "import"]],
                "cycles": [[1, 2]],
                "truncated": {"files": false, "edges": true, "time": false}
            },
            "mermaid": "graph TD\n"
        })
    }

    #[test]
    fn the_summary_the_most_used_files_and_the_cycles() {
        let v = view(&data(), Lang::En);
        assert_eq!(v.summary, "3 files · 3 edges · 1 cycles · Only part was analysed");
        assert_eq!(v.top, [("2".to_owned(), "b.ts".to_owned()), ("1".to_owned(), "c.ts".to_owned())]);
        assert_eq!(v.cycles, ["b.ts → c.ts → b.ts"]);
        assert!(!v.empty);
        assert!(view(&json!({"graph": {"nodes": [], "edges": [], "cycles": []}}), Lang::Ko).empty);
    }

    #[test]
    fn the_clipboard_gets_a_fenced_block() {
        assert_eq!(clipboard_text("graph TD\n  n0[\"a\"]\n"), "```mermaid\ngraph TD\n  n0[\"a\"]\n```\n");
    }
}
