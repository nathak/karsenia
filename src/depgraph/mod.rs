//! The dependency graph of a source project: which file imports which. It reads the text of the files it is given (nothing runs, nothing is
//! fetched, the disk is not touched here) and finds, for JS/TS, Python, Rust, Go and C/C++, the project file each import leads to. A name that
//! leads out of the project (an installed package, the standard library) is only counted. The graph tells its cycles, and is written out as
//! Mermaid text. The server reads the files (`server::fs_ops`), so the rules of the project folder (what is skipped, what may be read) are one.
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::time::Duration;

use serde::Serialize;

mod lang;
mod mermaid;
mod report;
mod resolve;
mod rust;
mod scc;
mod strip;

pub use mermaid::{label as mermaid_label, Opts as MermaidOpts};
pub use report::{report, Direction};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Lang {
    Js,
    Py,
    Rust,
    Go,
    C,
    /// Java and Kotlin.
    Jvm,
    /// `Cargo.toml` and `go.mod`: read for names, never a node.
    Manifest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum EdgeKind {
    Import,
    /// Rust `mod x;`: the tree of the crate's files, not a dependency (left out of cycles).
    Mod,
    Use,
    Include,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum NodeKind {
    File,
    /// A Go package: the folder, since Go imports a folder and not a file.
    Package,
}

/// A file the graph may read: its path from the project (always with `/`) and its text.
pub struct SourceFile {
    pub path: String,
    pub text: String,
}

/// The most a graph may take.
pub struct Limits {
    pub max_files: usize,
    pub max_file_bytes: u64,
    pub max_edges: usize,
    pub time_budget: Duration,
}

impl Default for Limits {
    fn default() -> Limits {
        Limits { max_files: 5000, max_file_bytes: 512 * 1024, max_edges: 20_000, time_budget: Duration::from_secs(10) }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Node {
    pub id: u32,
    pub path: String,
    pub lang: Lang,
    pub kind: NodeKind,
    /// How many files depend on it, and how many it depends on (counted in the whole project, also when only a folder is shown).
    pub inn: u32,
    pub out: u32,
    /// The cycle (index into `Graph::cycles`) it is in.
    pub cycle: Option<u32>,
    /// A neighbour of the folder shown, not of it.
    pub outside: bool,
}

/// (from, to, kind): a tuple in the JSON, to keep the answer small.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Edge(pub u32, pub u32, pub EdgeKind);

#[derive(Debug, Clone, Default, Serialize)]
pub struct Stats {
    pub files_seen: usize,
    pub parsed: usize,
    pub skipped_big: usize,
    pub unreadable: usize,
    /// References inside the project's own names that led nowhere (a path the rules here cannot follow).
    pub unresolved: usize,
    /// The packages most imported from outside the project, with their counts.
    pub external: Vec<(String, u32)>,
    pub by_lang: BTreeMap<Lang, usize>,
}

#[derive(Debug, Clone, Copy, Default, Serialize)]
pub struct Truncated {
    pub files: bool,
    pub edges: bool,
    pub time: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct Graph {
    pub nodes: Vec<Node>,
    pub edges: Vec<Edge>,
    /// Each a set of node ids that depend on each other (at most 200).
    pub cycles: Vec<Vec<u32>>,
    pub stats: Stats,
    pub truncated: Truncated,
}

const MAX_CYCLES: usize = 200;
const MAX_EXTERNAL: usize = 50;

/// The language of a file by its name; none for a file the graph does not read.
pub fn lang_of(path: &str) -> Option<Lang> {
    let name = path.rsplit('/').next().unwrap_or(path);
    if name == "Cargo.toml" || name == "go.mod" {
        return Some(Lang::Manifest);
    }
    let ext = name.rsplit_once('.')?.1.to_ascii_lowercase();
    Some(match ext.as_str() {
        "js" | "mjs" | "cjs" | "jsx" | "ts" | "tsx" | "mts" | "cts" => Lang::Js,
        "py" | "pyi" => Lang::Py,
        "rs" => Lang::Rust,
        "go" => Lang::Go,
        "java" | "kt" | "kts" => Lang::Jvm,
        "c" | "h" | "cc" | "cpp" | "cxx" | "hpp" | "hh" | "hxx" | "ipp" | "inl" => Lang::C,
        _ => return None,
    })
}

/// A minified or generated bundle is not read (it says nothing about the project's own structure).
pub fn skipped_name(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path).to_ascii_lowercase();
    name.ends_with(".min.js") || name.ends_with(".min.mjs") || name.ends_with(".bundle.js")
}

/// The graph of the project: `all_paths` are all its files (for finding where an import leads), `files` the ones read.
pub fn build(all_paths: &[String], files: Vec<SourceFile>, limits: &Limits) -> Graph {
    let index = resolve::Index::new(all_paths);
    let mut truncated = Truncated::default();
    let mut stats = Stats::default();
    let text_of: HashMap<&str, &str> = files.iter().map(|f| (f.path.as_str(), f.text.as_str())).collect();

    // The nodes: every source file, and a Go package for every folder with Go files.
    let mut kinds: BTreeMap<String, (Lang, NodeKind)> = BTreeMap::new();
    for path in all_paths {
        match lang_of(path) {
            Some(Lang::Manifest) | None => {}
            Some(Lang::Go) => {
                kinds.entry(go_package(path)).or_insert((Lang::Go, NodeKind::Package));
                stats.files_seen += 1;
            }
            Some(lang) => {
                kinds.insert(path.clone(), (lang, NodeKind::File));
                stats.files_seen += 1;
            }
        }
    }
    if kinds.len() > limits.max_files {
        truncated.files = true;
        let keep: Vec<String> = kinds.keys().take(limits.max_files).cloned().collect();
        kinds.retain(|k, _| keep.contains(k));
    }

    let mut external: HashMap<String, u32> = HashMap::new();
    let mut found: BTreeSet<(String, String, EdgeKind)> = BTreeSet::new();
    let add = |from: &str, to: &str, kind: EdgeKind, found: &mut BTreeSet<(String, String, EdgeKind)>| {
        if from != to && kinds.contains_key(from) && kinds.contains_key(to) {
            found.insert((from.to_owned(), to.to_owned(), kind));
        }
    };

    // Manifests: the Cargo packages (folder and name) and the Go modules.
    let mut cargo: Vec<(String, String)> = Vec::new();
    let mut go_modules: Vec<(String, String)> = Vec::new();
    for f in &files {
        match f.path.rsplit('/').next() {
            Some("Cargo.toml") => cargo.push((resolve::dir_of(&f.path).to_owned(), f.text.clone())),
            Some("go.mod") => {
                if let Some(name) = f.text.lines().find_map(|l| l.trim().strip_prefix("module ")) {
                    go_modules.push((resolve::dir_of(&f.path).to_owned(), name.trim().trim_matches('"').to_owned()));
                }
            }
            _ => {}
        }
    }
    go_modules.sort_by_key(|(d, _)| std::cmp::Reverse(d.len()));
    let py_roots: Vec<String> = if all_paths.iter().any(|p| p.starts_with("src/") && matches!(lang_of(p), Some(Lang::Py))) { vec![String::new(), "src".to_owned()] } else { vec![String::new()] };
    let include_dirs = resolve::include_dirs(all_paths);

    // Rust: the module tree first (every file's `mod` lines), then the `use` lines.
    let rust_files: Vec<String> = all_paths.iter().filter(|p| lang_of(p) == Some(Lang::Rust)).cloned().collect();
    let rust_refs: HashMap<String, Vec<lang::Raw>> = rust_files.iter().filter_map(|p| text_of.get(p.as_str()).map(|t| (p.clone(), lang::rust(t)))).collect();
    let modules = rust::Modules::build(&index, &rust_files, &cargo, &rust_refs);

    // Java and Kotlin: a type is found by its package and name; a class of the same package (or of a `*` import) is used with no import,
    // so the words a file uses are matched against the names those packages declare.
    let jvm_info: HashMap<&str, lang::Jvm> = files.iter().filter(|f| lang_of(&f.path) == Some(Lang::Jvm)).map(|f| (f.path.as_str(), lang::jvm(&f.text, f.path.ends_with(".kt") || f.path.ends_with(".kts")))).collect();
    let mut by_name: HashMap<(&str, &str), &str> = HashMap::new();
    let mut by_package: HashMap<&str, Vec<(&str, &str)>> = HashMap::new();
    for (path, info) in &jvm_info {
        for name in &info.declared {
            by_name.entry((info.package.as_str(), name.as_str())).or_insert(path);
            by_package.entry(info.package.as_str()).or_default().push((name.as_str(), path));
        }
    }

    for f in &files {
        if lang_of(&f.path).is_none_or(|l| l == Lang::Manifest) {
            continue;
        }
        stats.parsed += 1;
        let from = f.path.as_str();
        match lang_of(from) {
            Some(Lang::Js) => {
                for r in lang::js(&f.text) {
                    if r.spec.starts_with('.') {
                        match resolve::js_relative(&index, from, &r.spec) {
                            Some(to) => add(from, &to, r.kind, &mut found),
                            None => stats.unresolved += 1,
                        }
                    } else if r.spec.starts_with('/') {
                        stats.unresolved += 1;
                    } else {
                        *external.entry(resolve::js_package(&r.spec)).or_insert(0) += 1;
                    }
                }
            }
            Some(Lang::Py) => {
                for r in lang::py(&f.text) {
                    let targets = resolve::py_targets(&index, from, &r.spec, &r.names, &py_roots);
                    if targets.is_empty() {
                        if r.spec.starts_with('.') {
                            stats.unresolved += 1;
                        } else {
                            *external.entry(r.spec.split('.').next().unwrap_or("").to_owned()).or_insert(0) += 1;
                        }
                    }
                    for to in targets {
                        add(from, &to, r.kind, &mut found);
                    }
                }
            }
            Some(Lang::Rust) => {
                for r in rust_refs.get(from).into_iter().flatten() {
                    if r.kind == EdgeKind::Mod {
                        if let Some(to) = modules.child(from, &r.spec) {
                            add(from, to, EdgeKind::Mod, &mut found);
                        }
                        continue;
                    }
                    match modules.target(from, &r.spec) {
                        Ok(Some(to)) => add(from, to, EdgeKind::Use, &mut found),
                        Ok(None) => stats.unresolved += 1,
                        Err(outside) => *external.entry(outside).or_insert(0) += 1,
                    }
                }
            }
            Some(Lang::Go) => {
                let own = go_package(from);
                let module = go_modules.iter().find(|(d, _)| d.is_empty() || from.starts_with(&format!("{d}/")));
                for r in lang::go(&f.text) {
                    let inside = module.and_then(|(dir, name)| {
                        let rest = if r.spec == *name { Some("") } else { r.spec.strip_prefix(&format!("{name}/")) }?;
                        resolve::join_norm(dir, rest)
                    });
                    match inside {
                        Some(dir) => {
                            let package = if dir.is_empty() { "./".to_owned() } else { format!("{dir}/") };
                            if kinds.contains_key(&package) {
                                add(&own, &package, EdgeKind::Import, &mut found);
                            } else {
                                stats.unresolved += 1;
                            }
                        }
                        None => *external.entry(r.spec.split('/').next().unwrap_or("").to_owned()).or_insert(0) += 1,
                    }
                }
            }
            Some(Lang::Jvm) => {
                let Some(info) = jvm_info.get(from) else { continue };
                let uses = |package: &str, found: &mut BTreeSet<(String, String, EdgeKind)>| {
                    for (name, to) in by_package.get(package).into_iter().flatten() {
                        if *to != from && info.words.contains(*name) {
                            add(from, to, EdgeKind::Use, found);
                        }
                    }
                };
                uses(&info.package, &mut found);
                for import in &info.imports {
                    if let Some(package) = import.strip_suffix(".*") {
                        if by_package.contains_key(package) {
                            uses(package, &mut found);
                        } else {
                            *external.entry(outside_name(package)).or_insert(0) += 1;
                        }
                        continue;
                    }
                    // `a.b.Outer.Inner` and `a.b.Util.member` lead to the file of the longest package and name that is declared.
                    let segs: Vec<&str> = import.split('.').collect();
                    let hit = (1..segs.len()).rev().find_map(|k| by_name.get(&(segs[..k].join(".").as_str(), segs[k])).copied());
                    match hit {
                        Some(to) => add(from, to, EdgeKind::Import, &mut found),
                        None => *external.entry(outside_name(import)).or_insert(0) += 1,
                    }
                }
            }
            Some(Lang::C) => {
                for r in lang::c(&f.text) {
                    match r.spec.strip_prefix('<') {
                        Some(system) => match resolve::c_quoted(&index, "", system, &include_dirs).filter(|t| include_dirs.iter().any(|d| t.starts_with(&format!("{d}/")))) {
                            Some(to) => add(from, &to, EdgeKind::Include, &mut found),
                            None => *external.entry(system.to_owned()).or_insert(0) += 1,
                        },
                        None => match resolve::c_quoted(&index, from, &r.spec, &include_dirs) {
                            Some(to) => add(from, &to, EdgeKind::Include, &mut found),
                            None => stats.unresolved += 1,
                        },
                    }
                }
            }
            _ => {}
        }
        if found.len() >= limits.max_edges {
            truncated.edges = true;
            break;
        }
    }

    // One edge per pair: a real dependency wins over the `mod` line that only places the file in its crate.
    let mut pairs: BTreeMap<(String, String), EdgeKind> = BTreeMap::new();
    for (a, b, kind) in found {
        let slot = pairs.entry((a, b)).or_insert(kind);
        if *slot == EdgeKind::Mod {
            *slot = kind;
        }
    }
    let ids: HashMap<&str, u32> = kinds.keys().enumerate().map(|(i, p)| (p.as_str(), i as u32)).collect();
    let mut edges: Vec<Edge> = pairs.iter().filter_map(|((a, b), kind)| Some(Edge(*ids.get(a.as_str())?, *ids.get(b.as_str())?, *kind))).collect();
    edges.truncate(limits.max_edges);
    let mut nodes: Vec<Node> = kinds.iter().enumerate().map(|(i, (path, (lang, kind)))| Node { id: i as u32, path: path.clone(), lang: *lang, kind: *kind, inn: 0, out: 0, cycle: None, outside: false }).collect();
    for e in &edges {
        nodes[e.0 as usize].out += 1;
        nodes[e.1 as usize].inn += 1;
    }
    // A cycle is made of dependencies: Rust's `mod` lines are the file tree and are not counted.
    let real: Vec<(u32, u32)> = edges.iter().filter(|e| e.2 != EdgeKind::Mod).map(|e| (e.0, e.1)).collect();
    let mut cycles = scc::cycles(nodes.len(), &real);
    cycles.truncate(MAX_CYCLES);
    for (k, members) in cycles.iter().enumerate() {
        for id in members {
            nodes[*id as usize].cycle = Some(k as u32);
        }
    }
    for node in &nodes {
        *stats.by_lang.entry(node.lang).or_insert(0) += 1;
    }
    let mut ext: Vec<(String, u32)> = external.into_iter().collect();
    ext.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    ext.truncate(MAX_EXTERNAL);
    stats.external = ext;
    Graph { nodes, edges, cycles, stats, truncated }
}

/// The name an outside Java/Kotlin import is counted under: its first two parts (`org.springframework`).
fn outside_name(import: &str) -> String {
    import.split('.').take(2).collect::<Vec<_>>().join(".")
}

/// The Go package node of a Go file: its folder with a trailing `/` (`./` for the project's own folder).
fn go_package(path: &str) -> String {
    match resolve::dir_of(path) {
        "" => "./".to_owned(),
        dir => format!("{dir}/"),
    }
}

/// The part of the graph under a folder (the empty text is all of it), with the files outside it that it touches marked `outside`.
pub fn scoped(g: &Graph, scope: &str) -> Graph {
    let scope = scope.trim_matches('/');
    if scope.is_empty() {
        return g.clone();
    }
    let prefix = format!("{scope}/");
    let inside = |i: usize| g.nodes[i].path.starts_with(&prefix);
    let mut keep: Vec<bool> = (0..g.nodes.len()).map(inside).collect();
    let mut edge_ok: Vec<&Edge> = Vec::new();
    for e in &g.edges {
        if inside(e.0 as usize) || inside(e.1 as usize) {
            edge_ok.push(e);
            keep[e.0 as usize] = true;
            keep[e.1 as usize] = true;
        }
    }
    let mut renumber: HashMap<u32, u32> = HashMap::new();
    let mut nodes = Vec::new();
    for (i, node) in g.nodes.iter().enumerate() {
        if keep[i] {
            let id = nodes.len() as u32;
            renumber.insert(node.id, id);
            nodes.push(Node { id, outside: !inside(i), cycle: None, ..node.clone() });
        }
    }
    let edges = edge_ok.iter().map(|e| Edge(renumber[&e.0], renumber[&e.1], e.2)).collect();
    let mut cycles = Vec::new();
    for members in &g.cycles {
        if members.iter().all(|m| renumber.contains_key(m)) {
            let mapped: Vec<u32> = members.iter().map(|m| renumber[m]).collect();
            for id in &mapped {
                nodes[*id as usize].cycle = Some(cycles.len() as u32);
            }
            cycles.push(mapped);
        }
    }
    Graph { nodes, edges, cycles, stats: g.stats.clone(), truncated: g.truncated }
}

/// The graph as Mermaid text.
pub fn mermaid(g: &Graph, opts: &MermaidOpts) -> String {
    mermaid::render(g, opts)
}

#[cfg(test)]
mod tests;
