//! What each language's source says about the files it depends on: the words only (the specifier of an import, a `mod` name, an include),
//! read from text whose comments are already gone (`strip`). Where those words lead is decided in `resolve`.
use std::sync::OnceLock;

use regex::Regex;

use super::strip::{strip, Style};
use super::EdgeKind;

/// One reference found in a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Raw {
    /// JS: the specifier. Python: the module with its leading dots. Rust: the `mod` name, or the `use` path (`crate::a::B`). Go: the import path.
    /// C: the include text, with a leading `<` for a system include.
    pub spec: String,
    /// Python: the names after `import`. Empty otherwise.
    pub names: Vec<String>,
    pub kind: EdgeKind,
    /// Rust: the `#[path = "…"]` that goes with a `mod x;`.
    pub path_attr: Option<String>,
}

fn raw(spec: &str, kind: EdgeKind) -> Raw {
    Raw { spec: spec.to_owned(), names: Vec::new(), kind, path_attr: None }
}

fn re(cell: &'static OnceLock<Regex>, pattern: &str) -> &'static Regex {
    cell.get_or_init(|| Regex::new(pattern).expect("a fixed pattern"))
}

pub fn js(text: &str) -> Vec<Raw> {
    static FROM: OnceLock<Regex> = OnceLock::new();
    static SIDE: OnceLock<Regex> = OnceLock::new();
    static CALL: OnceLock<Regex> = OnceLock::new();
    let text = strip(text, Style::C { single: true, backtick: true });
    let mut found = Vec::new();
    for c in re(&FROM, r#"(?m)^[ \t]*(?:import|export)\b[^'"`;]*?\bfrom\s*['"]([^'"\n]+)['"]"#).captures_iter(&text) {
        found.push(raw(&c[1], EdgeKind::Import));
    }
    for c in re(&SIDE, r#"(?m)^[ \t]*import\s*['"]([^'"\n]+)['"]"#).captures_iter(&text) {
        found.push(raw(&c[1], EdgeKind::Import));
    }
    for c in re(&CALL, r#"\b(?:require|import)\s*\(\s*['"]([^'"\n]+)['"]\s*\)"#).captures_iter(&text) {
        found.push(raw(&c[1], EdgeKind::Import));
    }
    found
}

pub fn py(text: &str) -> Vec<Raw> {
    static FROM: OnceLock<Regex> = OnceLock::new();
    static PLAIN: OnceLock<Regex> = OnceLock::new();
    let text = strip(text, Style::Python).replace("\\\n", " ");
    let mut found = Vec::new();
    for c in re(&FROM, r"(?m)^[ \t]*from[ \t]+(\.*[\w.]*)[ \t]+import[ \t]+(\([^)]*\)|[^\n]*)").captures_iter(&text) {
        let names = c[2].trim().trim_start_matches('(').trim_end_matches(')').split(',').filter_map(|n| n.split_whitespace().next().map(str::to_owned)).filter(|n| n != "*").collect();
        found.push(Raw { spec: c[1].to_owned(), names, kind: EdgeKind::Import, path_attr: None });
    }
    for c in re(&PLAIN, r"(?m)^[ \t]*import[ \t]+([^\n]*)").captures_iter(&text) {
        for part in c[1].split(',') {
            if let Some(module) = part.split_whitespace().next() {
                found.push(raw(module, EdgeKind::Import));
            }
        }
    }
    found
}

pub fn rust(text: &str) -> Vec<Raw> {
    static MOD: OnceLock<Regex> = OnceLock::new();
    static USE: OnceLock<Regex> = OnceLock::new();
    let text = strip(text, Style::C { single: false, backtick: false });
    let mut found = Vec::new();
    for c in re(&MOD, r#"(?m)(?:^[ \t]*#\[path[ \t]*=[ \t]*"([^"]+)"\][ \t]*\n)?[ \t]*(?:pub(?:\([^)]*\))?[ \t]+)?mod[ \t]+(\w+)[ \t]*;"#).captures_iter(&text) {
        found.push(Raw { spec: c[2].to_owned(), names: Vec::new(), kind: EdgeKind::Mod, path_attr: c.get(1).map(|m| m.as_str().to_owned()) });
    }
    for c in re(&USE, r"(?m)^(?:pub(?:\([^)]*\))?[ \t]+)?use[ \t]+([^;]+);").captures_iter(&text) {
        for path in expand_use(&c[1]) {
            found.push(raw(&path, EdgeKind::Use));
        }
    }
    found
}

/// `a::{b, c::{d, e}}` → `a::b`, `a::c::d`, `a::c::e` (`as` names, `*` and `self` dropped).
pub fn expand_use(tree: &str) -> Vec<String> {
    let flat: String = tree.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut out = Vec::new();
    expand_into("", flat.trim(), &mut out, 0);
    out
}

fn expand_into(prefix: &str, tree: &str, out: &mut Vec<String>, depth: usize) {
    if depth > 8 {
        return;
    }
    let tree = tree.trim();
    if let Some(open) = tree.find('{') {
        let head = tree[..open].trim().trim_end_matches("::");
        let base = join(prefix, head);
        let close = tree.rfind('}').unwrap_or(tree.len());
        for part in split_top(&tree[open + 1..close]) {
            expand_into(&base, &part, out, depth + 1);
        }
        return;
    }
    let item = tree.split(" as ").next().unwrap_or("").trim();
    let item = item.trim_end_matches("::*").trim_end_matches("::self");
    if item.is_empty() || item == "*" || item == "self" {
        if !prefix.is_empty() {
            out.push(prefix.to_owned());
        }
        return;
    }
    out.push(join(prefix, item));
}

fn join(prefix: &str, rest: &str) -> String {
    match (prefix.is_empty(), rest.is_empty()) {
        (true, _) => rest.to_owned(),
        (_, true) => prefix.to_owned(),
        _ => format!("{prefix}::{rest}"),
    }
}

/// Splits at the commas that are not inside braces.
fn split_top(text: &str) -> Vec<String> {
    let (mut parts, mut depth, mut start) = (Vec::new(), 0usize, 0usize);
    for (i, c) in text.char_indices() {
        match c {
            '{' => depth += 1,
            '}' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                parts.push(text[start..i].to_owned());
                start = i + 1;
            }
            _ => {}
        }
    }
    parts.push(text[start..].to_owned());
    parts.into_iter().filter(|p| !p.trim().is_empty()).collect()
}

pub fn go(text: &str) -> Vec<Raw> {
    static ONE: OnceLock<Regex> = OnceLock::new();
    static BLOCK: OnceLock<Regex> = OnceLock::new();
    static LINE: OnceLock<Regex> = OnceLock::new();
    let text = strip(text, Style::C { single: true, backtick: true });
    let mut found = Vec::new();
    for c in re(&ONE, r#"(?m)^[ \t]*import[ \t]+(?:[\w.]+[ \t]+)?"([^"\n]+)""#).captures_iter(&text) {
        found.push(raw(&c[1], EdgeKind::Import));
    }
    for block in re(&BLOCK, r"(?s)\bimport\s*\(([^)]*)\)").captures_iter(&text) {
        for c in re(&LINE, r#"(?m)^[ \t]*(?:[\w.]+[ \t]+)?"([^"\n]+)""#).captures_iter(&block[1]) {
            found.push(raw(&c[1], EdgeKind::Import));
        }
    }
    found
}

/// What a Java or Kotlin file says of itself: its package, what it imports, the top-level names it declares, and every word it uses.
/// A class of the same package is used with no import, so the words are what finds those references.
pub struct Jvm {
    pub package: String,
    /// `a.b.C`, `a.b.*`, `a.b.C.member` (the `static` and `as` parts are dropped).
    pub imports: Vec<String>,
    /// Types (and, in Kotlin, top-level functions and properties) declared at the left edge.
    pub declared: Vec<String>,
    pub words: std::collections::HashSet<String>,
}

pub fn jvm(text: &str, kotlin: bool) -> Jvm {
    static PACKAGE: OnceLock<Regex> = OnceLock::new();
    static IMPORT: OnceLock<Regex> = OnceLock::new();
    static TYPE: OnceLock<Regex> = OnceLock::new();
    static TOP: OnceLock<Regex> = OnceLock::new();
    static WORD: OnceLock<Regex> = OnceLock::new();
    let text = strip(text, Style::C { single: true, backtick: false });
    let package = re(&PACKAGE, r"(?m)^[ \t]*package[ \t]+([\w.]+)").captures(&text).map(|c| c[1].to_owned()).unwrap_or_default();
    let imports = re(&IMPORT, r"(?m)^[ \t]*import[ \t]+(?:static[ \t]+)?([\w.]+\*?)").captures_iter(&text).map(|c| c[1].to_owned()).collect();
    let mut declared: Vec<String> = re(
        &TYPE,
        r"(?m)^(?:(?:public|protected|private|internal|abstract|final|static|sealed|non-sealed|strictfp|data|open|inner|enum|annotation|value|inline|expect|actual|fun)[ \t]+)*(?:class|interface|enum|record|object|typealias|@interface)[ \t]+(\w+)",
    )
    .captures_iter(&text)
    .map(|c| c[1].to_owned())
    .collect();
    if kotlin {
        let top = re(&TOP, r"(?m)^(?:(?:public|private|internal|inline|suspend|operator|infix|tailrec|external|expect|actual|const|lateinit)[ \t]+)*(?:fun[ \t]+(?:<[^>]*>[ \t]*)?(?:[\w.<>?]+\.)?|val[ \t]+|var[ \t]+)(\w+)");
        declared.extend(top.captures_iter(&text).map(|c| c[1].to_owned()));
    }
    let words = re(&WORD, r"[A-Za-z_]\w*").find_iter(&text).map(|m| m.as_str().to_owned()).collect();
    Jvm { package, imports, declared, words }
}

pub fn c(text: &str) -> Vec<Raw> {
    static INC: OnceLock<Regex> = OnceLock::new();
    let text = strip(text, Style::C { single: true, backtick: false });
    re(&INC, r#"(?m)^[ \t]*#[ \t]*include[ \t]*(?:"([^"\n]+)"|<([^>\n]+)>)"#)
        .captures_iter(&text)
        .map(|c| match c.get(1) {
            Some(quoted) => raw(quoted.as_str(), EdgeKind::Include),
            None => raw(&format!("<{}", &c[2]), EdgeKind::Include),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn specs(found: &[Raw]) -> Vec<&str> {
        found.iter().map(|r| r.spec.as_str()).collect()
    }

    #[test]
    fn js_imports_of_every_shape() {
        let found = js("import a from './a'\nimport {\n  b,\n  c\n} from \"../b.js\"\nimport './side'\nexport * from './re'\nconst x = require('./req')\nconst y = await import('./dyn')\nimport type { T } from 'pkg'\n// import z from './no'\nconst s = `import q from './tpl'`\n");
        assert_eq!(specs(&found), ["./a", "../b.js", "./re", "pkg", "./side", "./req", "./dyn"]);
    }

    #[test]
    fn python_imports_with_parentheses_and_continuations() {
        let found = py("import os, a.b as c\nfrom . import x\nfrom ..pkg.mod import (a,\n    b as bb)\nfrom z import \\\n  q\n\"\"\"\nimport doc\n\"\"\"\n");
        let from: Vec<_> = found.iter().filter(|r| !r.names.is_empty()).map(|r| (r.spec.as_str(), r.names.clone())).collect();
        assert_eq!(from, [(".", vec!["x".to_owned()]), ("..pkg.mod", vec!["a".to_owned(), "b".to_owned()]), ("z", vec!["q".to_owned()])]);
        let plain: Vec<_> = found.iter().filter(|r| r.names.is_empty()).map(|r| r.spec.as_str()).collect();
        assert_eq!(plain, ["os", "a.b"]);
    }

    #[test]
    fn rust_mods_and_uses() {
        let found = rust("mod a;\npub mod b;\n#[path = \"x/y.rs\"]\nmod c;\nmod inline { }\nuse crate::p::{q, r::{s, t as u}};\nuse super::*;\n// mod nope;\n    use hidden::inner;\n");
        let mods: Vec<_> = found.iter().filter(|r| r.kind == EdgeKind::Mod).map(|r| (r.spec.as_str(), r.path_attr.as_deref())).collect();
        assert_eq!(mods, [("a", None), ("b", None), ("c", Some("x/y.rs"))]);
        let uses: Vec<_> = found.iter().filter(|r| r.kind == EdgeKind::Use).map(|r| r.spec.as_str()).collect();
        assert_eq!(uses, ["crate::p::q", "crate::p::r::s", "crate::p::r::t", "super"]);
    }

    #[test]
    fn go_imports_single_and_block() {
        let found = go("package m\nimport \"fmt\"\nimport (\n  \"a/b\"\n  x \"c/d\"\n  _ \"e\"\n)\n");
        assert_eq!(specs(&found), ["fmt", "a/b", "c/d", "e"]);
    }

    #[test]
    fn jvm_files_tell_their_package_imports_and_declarations() {
        let java = jvm("package com.acme.app;\n// import no.Thing;\nimport com.acme.util.Strings;\nimport static com.acme.util.Maths.max;\nimport java.util.*;\npublic class Main { Helper h; }\nclass Other {}\n", false);
        assert_eq!(java.package, "com.acme.app");
        assert_eq!(java.imports, ["com.acme.util.Strings", "com.acme.util.Maths.max", "java.util.*"]);
        assert_eq!(java.declared, ["Main", "Other"]);
        assert!(java.words.contains("Helper") && !java.words.contains("Thing"));
        let kotlin = jvm("package app\nimport a.b.C as D\nimport a.util.*\ndata class P(val x: Int)\nprivate fun helper() {}\nfun <T> List<T>.second() = 1\nconst val LIMIT = 3\nobject Registry\n", true);
        assert_eq!(kotlin.imports, ["a.b.C", "a.util.*"]);
        assert_eq!(kotlin.declared, ["P", "Registry", "helper", "second", "LIMIT"]);
    }

    #[test]
    fn c_includes() {
        let found = c("#include \"a/b.h\"\n  #  include <stdio.h>\n// #include \"no.h\"\n");
        assert_eq!(specs(&found), ["a/b.h", "<stdio.h"]);
    }
}
