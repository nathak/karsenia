//! The graph as Mermaid flowchart text, to paste into GitHub, Notion or a chat. File names are untrusted text: every node and folder gets
//! a made-up id (`n0`, `g0`) and a name only ever appears inside a quoted label, with the characters Mermaid reads escaped as entities.
//! The size is held under Mermaid's own defaults (500 edges, 50 000 characters), over which GitHub refuses to draw it.
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt::Write;

use super::{Graph, NodeKind};

/// What may be drawn.
pub struct Opts {
    pub max_nodes: usize,
    pub max_edges: usize,
    pub max_bytes: usize,
}

impl Default for Opts {
    fn default() -> Opts {
        Opts { max_nodes: 150, max_edges: 480, max_bytes: 45_000 }
    }
}

/// A name as it may stand in a quoted label.
pub fn label(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '#' => out.push_str("#35;"),
            '"' => out.push_str("#quot;"),
            '<' => out.push_str("#lt;"),
            '>' => out.push_str("#gt;"),
            '&' => out.push_str("#amp;"),
            '`' => out.push_str("#96;"),
            '%' => out.push_str("#37;"),
            c if c.is_control() => out.push(' '),
            c => out.push(c),
        }
    }
    out
}

pub fn render(g: &Graph, opts: &Opts) -> String {
    // The files with a dependency to show (a file nothing leads to or from is left out), the busiest first when there are too many.
    let mut shown: Vec<usize> = (0..g.nodes.len()).filter(|i| g.nodes[*i].inn + g.nodes[*i].out > 0).collect();
    let total_nodes = shown.len();
    if shown.len() > opts.max_nodes {
        shown.sort_by_key(|i| std::cmp::Reverse((g.nodes[*i].inn + g.nodes[*i].out, std::cmp::Reverse(*i))));
        shown.truncate(opts.max_nodes);
    }
    shown.sort_unstable();
    let keep: HashSet<usize> = shown.iter().copied().collect();
    let edges: Vec<_> = g.edges.iter().filter(|e| keep.contains(&(e.0 as usize)) && keep.contains(&(e.1 as usize))).collect();
    let total_edges = g.edges.len();

    let mut head = String::from("graph TD\n");
    let mut by_folder: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for &i in &shown {
        let path = g.nodes[i].path.as_str();
        let top = path.split('/').next().filter(|_| path.contains('/')).unwrap_or("");
        by_folder.entry(top).or_default().push(i);
    }
    let mut ids: HashMap<usize, String> = HashMap::new();
    for (k, &i) in shown.iter().enumerate() {
        ids.insert(i, format!("n{k}"));
    }
    for (k, (folder, members)) in by_folder.iter().enumerate() {
        let wrap = !folder.is_empty() && by_folder.len() > 1;
        if wrap {
            let _ = writeln!(head, "  subgraph g{k}[\"{}\"]", label(folder));
        }
        for &i in members {
            let node = &g.nodes[i];
            let text = label(&node.path);
            let _ = match node.kind {
                NodeKind::Package => writeln!(head, "  {}[[\"{text}\"]]", ids[&i]),
                NodeKind::File => writeln!(head, "  {}[\"{text}\"]", ids[&i]),
            };
        }
        if wrap {
            head.push_str("  end\n");
        }
    }
    let cyclic: Vec<&str> = shown.iter().filter(|i| g.nodes[**i].cycle.is_some()).map(|i| ids[i].as_str()).collect();
    let mut tail = String::new();
    if !cyclic.is_empty() {
        let _ = writeln!(tail, "  classDef cycle stroke:#d33,stroke-width:2px");
        let _ = writeln!(tail, "  class {} cycle", cyclic.join(","));
    }
    let reserve = head.len() + tail.len() + 200;
    let mut body = String::new();
    let mut drawn = 0usize;
    for e in edges.iter().take(opts.max_edges) {
        let line = format!("  {} --> {}\n", ids[&(e.0 as usize)], ids[&(e.1 as usize)]);
        if reserve + body.len() + line.len() > opts.max_bytes {
            break;
        }
        body.push_str(&line);
        drawn += 1;
    }
    let mut text = head;
    text.push_str(&body);
    text.push_str(&tail);
    if drawn < total_edges || shown.len() < total_nodes {
        let _ = writeln!(text, "%% truncated: shown {} of {} nodes, {} of {} edges", shown.len(), total_nodes, drawn, total_edges);
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::depgraph::{Edge, EdgeKind, Lang, Node, Stats, Truncated};

    fn graph(paths: &[&str], edges: &[(u32, u32)]) -> Graph {
        let mut nodes: Vec<Node> = paths.iter().enumerate().map(|(i, p)| Node { id: i as u32, path: p.to_string(), lang: Lang::Js, kind: NodeKind::File, inn: 0, out: 0, cycle: None, outside: false }).collect();
        for &(a, b) in edges {
            nodes[a as usize].out += 1;
            nodes[b as usize].inn += 1;
        }
        Graph { nodes, edges: edges.iter().map(|&(a, b)| Edge(a, b, EdgeKind::Import)).collect(), cycles: Vec::new(), stats: Stats::default(), truncated: Truncated::default() }
    }

    #[test]
    fn hostile_names_never_reach_the_text_unescaped() {
        let evil = "a\"]; click n0 call x() %%{init}%% <b>.ts";
        let g = graph(&[evil, "src/ok.ts", "src/two.ts"], &[(0, 1), (1, 2)]);
        let text = render(&g, &Opts::default());
        for line in text.lines().filter(|l| l.contains('[')) {
            let inner = line.split_once("[\"").map(|(_, rest)| rest).unwrap_or("");
            let inner = inner.trim_end_matches(']').trim_end_matches('"');
            assert!(!inner.contains('"') && !inner.contains('%') && !inner.contains('<') && !inner.contains('#') || inner.contains("#quot;") || inner.contains("#37;") || inner.contains("#lt;"), "{line}");
        }
        assert!(!text.contains("%%{"));
        assert!(text.contains("#quot;") && text.contains("#37;") && text.contains("#lt;"));
        for line in text.lines().filter(|l| l.contains("-->")) {
            let ok = line.trim().split(" --> ").all(|id| id.starts_with('n') && id[1..].chars().all(|c| c.is_ascii_digit()));
            assert!(ok, "{line}");
        }
    }

    #[test]
    fn a_big_graph_is_cut_to_mermaids_limits_and_says_so() {
        let n = 400usize;
        let paths: Vec<String> = (0..n).map(|i| format!("d{}/file{i}.ts", i % 7)).collect();
        let refs: Vec<&str> = paths.iter().map(String::as_str).collect();
        let edges: Vec<(u32, u32)> = (0..n as u32).flat_map(|i| [(i, (i + 1) % n as u32), (i, (i + 3) % n as u32)]).collect();
        let g = graph(&refs, &edges);
        let text = render(&g, &Opts::default());
        assert!(text.lines().filter(|l| l.contains("-->")).count() <= 480);
        assert!(text.len() <= 45_000);
        assert!(text.contains("%% truncated: shown 150 of 400 nodes"));
        assert!(text.contains("subgraph g"));
    }

    #[test]
    fn files_without_a_dependency_are_left_out_and_cycles_are_marked() {
        let mut g = graph(&["a.ts", "b.ts", "lonely.ts"], &[(0, 1), (1, 0)]);
        g.nodes[0].cycle = Some(0);
        g.nodes[1].cycle = Some(0);
        let text = render(&g, &Opts::default());
        assert!(!text.contains("lonely"));
        assert!(text.contains("class n0,n1 cycle"));
        assert!(!text.contains("truncated"), "{text}");
    }
}
