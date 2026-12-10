//! Rust's way to name files: a crate's root file lists its modules (`mod x;`), each of those a file beside it, and `use crate::a::b` names
//! a module by its path. The module tree is built from the `mod` lines, then a `use` is followed to the file of the longest module path it names.
//! Only a `use` at the left edge is read: an indented one may sit in an inline `mod tests`, where `super` means something else.
use std::collections::{HashMap, HashSet, VecDeque};

use super::lang::Raw;
use super::resolve::{base_of, dir_of, join_norm, Index};
use super::EdgeKind;

/// The crates of the project and the module tree of each.
pub struct Modules {
    /// A file → its crate's root file and its module path in the crate.
    file: HashMap<String, (String, Vec<String>)>,
    /// (crate root, module path) → the file.
    module: HashMap<(String, Vec<String>), String>,
    /// A library crate's name (with `_`) → its root file.
    libs: HashMap<String, String>,
}

/// A package's `name = "…"` from its Cargo.toml text.
pub fn package_name(manifest: &str) -> Option<String> {
    let mut in_package = false;
    for line in manifest.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_package = line == "[package]";
        } else if in_package {
            if let Some(rest) = line.strip_prefix("name") {
                let value = rest.trim_start().strip_prefix('=')?.trim();
                return Some(value.trim_matches('"').replace('-', "_"));
            }
        }
    }
    None
}

/// Whether `rel` (a path inside its package) is where Cargo looks for the root of a crate.
fn is_crate_root(rel: &str) -> bool {
    let parts: Vec<&str> = rel.split('/').collect();
    match parts.as_slice() {
        ["src", "lib.rs"] | ["src", "main.rs"] | ["build.rs"] => true,
        ["src", "bin", file] | ["tests", file] | ["examples", file] | ["benches", file] => file.ends_with(".rs"),
        ["src", "bin", _, "main.rs"] | ["examples", _, "main.rs"] => true,
        _ => false,
    }
}

impl Modules {
    /// `manifests`: (the package folder, its Cargo.toml text). `decls`: for each Rust file, its `mod` lines.
    pub fn build(index: &Index, rust_files: &[String], manifests: &[(String, String)], decls: &HashMap<String, Vec<Raw>>) -> Modules {
        let mut dirs: Vec<&str> = manifests.iter().map(|(d, _)| d.as_str()).collect();
        dirs.sort_by_key(|d| std::cmp::Reverse(d.len()));
        let package_of = |path: &str| -> Option<&str> { dirs.iter().copied().find(|d| d.is_empty() || path.starts_with(&format!("{d}/"))) };
        let mut libs = HashMap::new();
        let mut roots: Vec<String> = Vec::new();
        for path in rust_files {
            let Some(dir) = package_of(path) else { continue };
            let rel = if dir.is_empty() { path.as_str() } else { &path[dir.len() + 1..] };
            if is_crate_root(rel) {
                roots.push(path.clone());
                if rel == "src/lib.rs" {
                    if let Some(name) = manifests.iter().find(|(d, _)| d == dir).and_then(|(_, text)| package_name(text)) {
                        libs.insert(name, path.clone());
                    }
                }
            }
        }
        let root_set: HashSet<&String> = roots.iter().collect();
        let (mut file, mut module) = (HashMap::new(), HashMap::new());
        for root in &roots {
            let mut queue = VecDeque::from([(root.clone(), Vec::<String>::new())]);
            while let Some((path, mods)) = queue.pop_front() {
                if file.contains_key(&path) {
                    continue;
                }
                file.insert(path.clone(), (root.clone(), mods.clone()));
                module.insert((root.clone(), mods.clone()), path.clone());
                let dir = if root_set.contains(&path) || matches!(base_of(&path), "mod.rs" | "lib.rs" | "main.rs") {
                    dir_of(&path).to_owned()
                } else {
                    path.trim_end_matches(".rs").to_owned()
                };
                for decl in decls.get(&path).into_iter().flatten().filter(|d| d.kind == EdgeKind::Mod) {
                    let candidates = match &decl.path_attr {
                        Some(attr) => join_norm(dir_of(&path), attr).into_iter().collect(),
                        None => vec![join_norm(&dir, &format!("{}.rs", decl.spec)), join_norm(&dir, &format!("{}/mod.rs", decl.spec))].into_iter().flatten().collect::<Vec<_>>(),
                    };
                    if let Some(child) = candidates.iter().find_map(|c| index.find(c)) {
                        let mut next = mods.clone();
                        next.push(decl.spec.clone());
                        queue.push_back((child, next));
                    }
                }
            }
        }
        Modules { file, module, libs }
    }

    /// The file a `mod x;` of `from` leads to.
    pub fn child(&self, from: &str, name: &str) -> Option<&String> {
        let (root, mods) = self.file.get(from)?;
        let mut path = mods.clone();
        path.push(name.to_owned());
        self.module.get(&(root.clone(), path))
    }

    /// The file a `use` path of `from` leads to; `Err` holds the outside crate's name when it leads out of the project.
    pub fn target(&self, from: &str, path: &str) -> Result<Option<&String>, String> {
        let Some((root, mods)) = self.file.get(from) else { return Ok(None) };
        let segs: Vec<&str> = path.split("::").collect();
        let (croot, base): (&String, Vec<String>) = match segs[0] {
            "crate" => (root, segs[1..].iter().map(|s| s.to_string()).collect()),
            "self" => (root, mods.iter().cloned().chain(segs[1..].iter().map(|s| s.to_string())).collect()),
            "super" => {
                let ups = segs.iter().take_while(|s| **s == "super").count();
                if ups > mods.len() {
                    return Ok(None);
                }
                (root, mods[..mods.len() - ups].iter().cloned().chain(segs[ups..].iter().map(|s| s.to_string())).collect())
            }
            first => {
                if let Some(lib) = self.libs.get(first) {
                    (lib, segs[1..].iter().map(|s| s.to_string()).collect())
                } else {
                    let own: Vec<String> = mods.iter().cloned().chain(segs.iter().map(|s| s.to_string())).collect();
                    if self.module.contains_key(&(root.clone(), mods.iter().cloned().chain([first.to_owned()]).collect())) {
                        (root, own)
                    } else {
                        return Err(first.to_owned());
                    }
                }
            }
        };
        for len in (0..=base.len()).rev() {
            if let Some(found) = self.module.get(&(croot.clone(), base[..len].to_vec())) {
                return Ok(Some(found));
            }
        }
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::depgraph::lang;

    fn mods(files: &[(&str, &str)], manifests: &[(&str, &str)]) -> (Modules, Vec<String>) {
        let paths: Vec<String> = files.iter().map(|(p, _)| p.to_string()).chain(manifests.iter().map(|(d, _)| if d.is_empty() { "Cargo.toml".to_owned() } else { format!("{d}/Cargo.toml") })).collect();
        let index = Index::new(&paths);
        let rust_files: Vec<String> = files.iter().map(|(p, _)| p.to_string()).collect();
        let decls = files.iter().map(|(p, t)| (p.to_string(), lang::rust(t))).collect();
        let manifests: Vec<(String, String)> = manifests.iter().map(|(d, t)| (d.to_string(), t.to_string())).collect();
        (Modules::build(&index, &rust_files, &manifests, &decls), rust_files)
    }

    #[test]
    fn the_module_tree_follows_mod_lines_and_paths() {
        let (m, _) = mods(
            &[("src/lib.rs", "mod a;\npub mod b;\n#[path = \"odd/c.rs\"]\nmod c;\n"), ("src/a.rs", "mod inner;\n"), ("src/a/inner.rs", ""), ("src/b/mod.rs", "mod d;"), ("src/b/d.rs", ""), ("src/odd/c.rs", "")],
            &[("", "[package]\nname = \"my-crate\"\n")],
        );
        assert_eq!(m.child("src/lib.rs", "a").map(String::as_str), Some("src/a.rs"));
        assert_eq!(m.child("src/a.rs", "inner").map(String::as_str), Some("src/a/inner.rs"));
        assert_eq!(m.child("src/lib.rs", "b").map(String::as_str), Some("src/b/mod.rs"));
        assert_eq!(m.child("src/b/mod.rs", "d").map(String::as_str), Some("src/b/d.rs"));
        assert_eq!(m.child("src/lib.rs", "c").map(String::as_str), Some("src/odd/c.rs"));
        assert_eq!(m.libs.get("my_crate").map(String::as_str), Some("src/lib.rs"));
    }

    #[test]
    fn uses_lead_to_the_longest_module_path() {
        let (m, _) = mods(
            &[("src/lib.rs", "mod a;\nmod b;\n"), ("src/a.rs", "mod x;\n"), ("src/a/x.rs", ""), ("src/b.rs", ""), ("tests/t.rs", "mod support;\n"), ("tests/support/mod.rs", "")],
            &[("", "[package]\nname = \"demo\"\n")],
        );
        assert_eq!(m.target("src/b.rs", "crate::a::x::Thing").unwrap().map(String::as_str), Some("src/a/x.rs"));
        assert_eq!(m.target("src/b.rs", "crate::a::Thing").unwrap().map(String::as_str), Some("src/a.rs"));
        assert_eq!(m.target("src/a/x.rs", "super::Q").unwrap().map(String::as_str), Some("src/a.rs"));
        assert_eq!(m.target("src/a/x.rs", "super::super::b").unwrap().map(String::as_str), Some("src/b.rs"));
        assert_eq!(m.target("src/a.rs", "self::x::f").unwrap().map(String::as_str), Some("src/a/x.rs"));
        assert_eq!(m.target("src/a.rs", "x::f").unwrap().map(String::as_str), Some("src/a/x.rs"));
        assert_eq!(m.target("tests/t.rs", "demo::b::f").unwrap().map(String::as_str), Some("src/b.rs"));
        assert_eq!(m.target("tests/t.rs", "support::helper").unwrap().map(String::as_str), Some("tests/support/mod.rs"));
        assert_eq!(m.target("src/b.rs", "serde::Serialize"), Err("serde".to_owned()));
    }

    #[test]
    fn package_names_come_from_the_package_table() {
        assert_eq!(package_name("[workspace]\nname = \"no\"\n[package]\nversion = \"1\"\nname = \"a-b\"\n").as_deref(), Some("a_b"));
        assert_eq!(package_name("[dependencies]\nname = \"x\"\n"), None);
    }
}
