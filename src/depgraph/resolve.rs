//! Where a reference leads: the project file (or Go package) it names, or "outside" (an installed package, the system) or nowhere.
//! Paths are written with `/` here, whatever the system's separator; a name is found as written first, then by ASCII case.
use std::collections::{HashMap, HashSet};

/// The project's files by path.
pub struct Index {
    exact: HashSet<String>,
    lower: HashMap<String, String>,
}

impl Index {
    pub fn new(paths: &[String]) -> Index {
        let mut lower = HashMap::new();
        for p in paths {
            lower.entry(p.to_ascii_lowercase()).or_insert_with(|| p.clone());
        }
        Index { exact: paths.iter().cloned().collect(), lower }
    }

    /// The project's own spelling of `path`, when there is such a file.
    pub fn find(&self, path: &str) -> Option<String> {
        if self.exact.contains(path) {
            return Some(path.to_owned());
        }
        self.lower.get(&path.to_ascii_lowercase()).cloned()
    }
}

/// `dir` + `spec`, with `.` and `..` folded in; none when it leaves the project. A `\` in the spec is a `/`.
pub fn join_norm(dir: &str, spec: &str) -> Option<String> {
    let mut parts: Vec<&str> = dir.split('/').filter(|p| !p.is_empty()).collect();
    let spec = spec.replace('\\', "/");
    for part in spec.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            other => parts.push(other),
        }
    }
    Some(parts.join("/"))
}

pub fn dir_of(path: &str) -> &str {
    path.rsplit_once('/').map(|(d, _)| d).unwrap_or("")
}

pub fn base_of(path: &str) -> &str {
    path.rsplit_once('/').map(|(_, b)| b).unwrap_or(path)
}

const JS_EXT: [&str; 9] = [".ts", ".tsx", ".d.ts", ".js", ".jsx", ".mjs", ".cjs", ".mts", ".cts"];

/// A relative JS/TS specifier: the exact file, then with an extension, then the folder's index, then the TypeScript habit of writing `.js`
/// for the `.ts` file beside it.
pub fn js_relative(index: &Index, from: &str, spec: &str) -> Option<String> {
    let target = join_norm(dir_of(from), spec)?;
    if let Some(found) = index.find(&target).filter(|f| super::lang_of(f).is_some()) {
        return Some(found);
    }
    for ext in JS_EXT {
        if let Some(found) = index.find(&format!("{target}{ext}")) {
            return Some(found);
        }
    }
    for ext in JS_EXT {
        if let Some(found) = index.find(&format!("{target}/index{ext}")) {
            return Some(found);
        }
    }
    let swaps: [(&str, &[&str]); 3] = [(".js", &[".ts", ".tsx"]), (".mjs", &[".mts"]), (".cjs", &[".cts"])];
    for (from_ext, to_exts) in swaps {
        if let Some(stem) = target.strip_suffix(from_ext) {
            for to in to_exts {
                if let Some(found) = index.find(&format!("{stem}{to}")) {
                    return Some(found);
                }
            }
        }
    }
    None
}

/// The package name of a bare JS specifier: `@scope/name`, or the first part; `node:` is dropped.
pub fn js_package(spec: &str) -> String {
    let spec = spec.strip_prefix("node:").unwrap_or(spec);
    let mut parts = spec.split('/');
    match parts.next() {
        Some(first) if first.starts_with('@') => format!("{first}/{}", parts.next().unwrap_or("")),
        Some(first) => first.to_owned(),
        None => String::new(),
    }
}

/// The files a Python import leads to (the module file, or the sub-modules named after `import`), or none. `roots` are where absolute names start.
pub fn py_targets(index: &Index, from: &str, spec: &str, names: &[String], roots: &[String]) -> Vec<String> {
    let dots = spec.chars().take_while(|c| *c == '.').count();
    let module = &spec[dots..];
    let bases: Vec<String> = if dots > 0 {
        let mut dir = dir_of(from).to_owned();
        for _ in 1..dots {
            dir = dir_of(&dir).to_owned();
        }
        vec![dir]
    } else {
        roots.to_vec()
    };
    let module_path = module.replace('.', "/");
    for base in &bases {
        let at = |rest: &str| -> String {
            match (base.is_empty(), rest.is_empty()) {
                (true, _) => rest.to_owned(),
                (_, true) => base.clone(),
                _ => format!("{base}/{rest}"),
            }
        };
        let module_file = if module_path.is_empty() { None } else { py_module_file(index, &at(&module_path)) };
        let package_init = if module_path.is_empty() { py_module_file(index, &at("")) } else { module_file.clone() };
        let mut found: Vec<String> = Vec::new();
        for name in names {
            let sub = if module_path.is_empty() { at(name) } else { at(&format!("{module_path}/{name}")) };
            if let Some(file) = py_module_file(index, &sub) {
                found.push(file);
            }
        }
        if found.is_empty() {
            found.extend(package_init);
        }
        if !found.is_empty() {
            found.retain(|f| f != from);
            found.sort();
            found.dedup();
            return found;
        }
    }
    Vec::new()
}

fn py_module_file(index: &Index, stem: &str) -> Option<String> {
    for suffix in [".py", ".pyi", "/__init__.py", "/__init__.pyi"] {
        let candidate = if stem.is_empty() { suffix.trim_start_matches('/').to_owned() } else { format!("{stem}{suffix}") };
        if let Some(found) = index.find(&candidate) {
            return Some(found);
        }
    }
    None
}

/// A quoted C include: the including file's folder, then the project's `include` folders, then the project root.
pub fn c_quoted(index: &Index, from: &str, spec: &str, include_dirs: &[String]) -> Option<String> {
    let mut bases = vec![dir_of(from).to_owned()];
    bases.extend(include_dirs.iter().cloned());
    bases.push(String::new());
    bases.into_iter().find_map(|base| join_norm(&base, spec).and_then(|p| index.find(&p)))
}

/// The folders called `include` (up to three levels down), where `<…>` includes of the project's own headers are found.
pub fn include_dirs(paths: &[String]) -> Vec<String> {
    let mut dirs: Vec<String> = paths
        .iter()
        .filter_map(|p| {
            let parts: Vec<&str> = p.split('/').collect();
            let at = parts.iter().take(3).position(|part| *part == "include")?;
            Some(parts[..=at].join("/"))
        })
        .collect();
    dirs.sort();
    dirs.dedup();
    dirs
}

#[cfg(test)]
mod tests {
    use super::*;

    fn index(paths: &[&str]) -> Index {
        Index::new(&paths.iter().map(|p| p.to_string()).collect::<Vec<_>>())
    }

    #[test]
    fn paths_fold_and_never_leave_the_project() {
        assert_eq!(join_norm("a/b", "../c.js").as_deref(), Some("a/c.js"));
        assert_eq!(join_norm("a", "./x\\y").as_deref(), Some("a/x/y"));
        assert_eq!(join_norm("a", "../../x"), None);
        assert_eq!(join_norm("", "..").as_deref(), None);
    }

    #[test]
    fn js_finds_extensions_indexes_and_the_ts_habit() {
        let idx = index(&["src/a.ts", "src/lib/index.tsx", "src/b.js", "src/c.ts", "src/Case.ts"]);
        assert_eq!(js_relative(&idx, "src/main.ts", "./a").as_deref(), Some("src/a.ts"));
        assert_eq!(js_relative(&idx, "src/main.ts", "./lib").as_deref(), Some("src/lib/index.tsx"));
        assert_eq!(js_relative(&idx, "src/main.ts", "./b.js").as_deref(), Some("src/b.js"));
        assert_eq!(js_relative(&idx, "src/main.ts", "./c.js").as_deref(), Some("src/c.ts"));
        assert_eq!(js_relative(&idx, "src/main.ts", "./case").as_deref(), Some("src/Case.ts"));
        assert_eq!(js_relative(&idx, "src/main.ts", "./nope"), None);
        assert_eq!(js_package("@a/b/c"), "@a/b");
        assert_eq!(js_package("node:fs"), "fs");
        assert_eq!(js_package("react/jsx"), "react");
    }

    #[test]
    fn python_absolute_relative_and_package_imports() {
        let idx = index(&["app/__init__.py", "app/a.py", "app/sub/__init__.py", "app/sub/b.py", "src/lib/c.py"]);
        let roots = vec![String::new(), "src".to_owned()];
        let none: Vec<String> = Vec::new();
        assert_eq!(py_targets(&idx, "main.py", "app.a", &none, &roots), ["app/a.py"]);
        assert_eq!(py_targets(&idx, "main.py", "app", &["a".to_owned(), "sub".to_owned()], &roots), ["app/a.py", "app/sub/__init__.py"]);
        assert_eq!(py_targets(&idx, "app/sub/b.py", "..", &["a".to_owned()], &roots), ["app/a.py"]);
        assert_eq!(py_targets(&idx, "app/sub/b.py", ".", &["b".to_owned()], &roots), Vec::<String>::new());
        assert_eq!(py_targets(&idx, "main.py", "lib.c", &none, &roots), ["src/lib/c.py"]);
        assert!(py_targets(&idx, "main.py", "os.path", &none, &roots).is_empty());
    }

    #[test]
    fn c_includes_look_beside_the_file_then_in_include_folders() {
        let paths: Vec<String> = ["src/a.c", "src/a.h", "include/x/y.h", "util.h"].iter().map(|p| p.to_string()).collect();
        let idx = Index::new(&paths);
        let dirs = include_dirs(&paths);
        assert_eq!(dirs, ["include"]);
        assert_eq!(c_quoted(&idx, "src/a.c", "a.h", &dirs).as_deref(), Some("src/a.h"));
        assert_eq!(c_quoted(&idx, "src/a.c", "x\\y.h", &dirs).as_deref(), Some("include/x/y.h"));
        assert_eq!(c_quoted(&idx, "src/a.c", "util.h", &dirs).as_deref(), Some("util.h"));
        assert_eq!(c_quoted(&idx, "src/a.c", "nope.h", &dirs), None);
    }
}
