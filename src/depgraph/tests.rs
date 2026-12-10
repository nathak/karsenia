use super::*;

fn project(files: &[(&str, &str)]) -> Graph {
    let paths: Vec<String> = files.iter().map(|(p, _)| p.to_string()).collect();
    let sources = files.iter().map(|(p, t)| SourceFile { path: p.to_string(), text: t.to_string() }).collect();
    build(&paths, sources, &Limits::default())
}

fn edge_names(g: &Graph) -> Vec<(String, String, EdgeKind)> {
    g.edges.iter().map(|e| (g.nodes[e.0 as usize].path.clone(), g.nodes[e.1 as usize].path.clone(), e.2)).collect()
}

fn has(g: &Graph, from: &str, to: &str) -> bool {
    edge_names(g).iter().any(|(a, b, _)| a == from && b == to)
}

#[test]
fn a_js_project_with_a_cycle_and_outside_packages() {
    let g = project(&[
        ("src/main.ts", "import { a } from './a'\nimport React from 'react'\nimport fs from 'node:fs'\nimport './style.css'\n"),
        ("src/a.ts", "import { b } from './b.js'\nexport const a = 1\n"),
        ("src/b.ts", "import { a } from './a'\nimport lib from './lib'\n"),
        ("src/lib/index.ts", "export {}\n"),
        ("src/orphan.ts", "// import x from './a'\n"),
    ]);
    assert!(has(&g, "src/main.ts", "src/a.ts"));
    assert!(has(&g, "src/a.ts", "src/b.ts"));
    assert!(has(&g, "src/b.ts", "src/lib/index.ts"));
    assert!(!has(&g, "src/orphan.ts", "src/a.ts"));
    assert_eq!(g.cycles.len(), 1);
    let names: Vec<&str> = g.cycles[0].iter().map(|i| g.nodes[*i as usize].path.as_str()).collect();
    assert_eq!(names, ["src/a.ts", "src/b.ts"]);
    let external: Vec<&str> = g.stats.external.iter().map(|(n, _)| n.as_str()).collect();
    assert!(external.contains(&"react") && external.contains(&"fs"));
    assert_eq!(g.stats.unresolved, 1);
    let lib = g.nodes.iter().find(|n| n.path == "src/lib/index.ts").unwrap();
    assert_eq!((lib.inn, lib.out), (1, 0));
}

#[test]
fn a_python_package() {
    let g = project(&[
        ("app/__init__.py", ""),
        ("app/main.py", "import os\nfrom . import util\nfrom app.models import (User,\n  Group)\n"),
        ("app/util.py", "from .models import User\n"),
        ("app/models.py", "from app import main\n"),
    ]);
    assert!(has(&g, "app/main.py", "app/util.py"));
    assert!(has(&g, "app/main.py", "app/models.py"));
    assert!(has(&g, "app/util.py", "app/models.py"));
    assert!(has(&g, "app/models.py", "app/main.py"));
    assert_eq!(g.cycles.len(), 1);
}

#[test]
fn a_rust_crate_with_a_test_that_uses_it() {
    let g = project(&[
        ("Cargo.toml", "[package]\nname = \"demo-app\"\n"),
        ("src/lib.rs", "pub mod a;\npub mod b;\n"),
        ("src/a.rs", "use crate::b::Thing;\nuse serde::Serialize;\n"),
        ("src/b.rs", "use super::a;\n"),
        ("tests/t.rs", "use demo_app::a::f;\n"),
    ]);
    assert!(edge_names(&g).contains(&("src/lib.rs".into(), "src/a.rs".into(), EdgeKind::Mod)));
    assert!(has(&g, "src/a.rs", "src/b.rs"));
    assert!(has(&g, "src/b.rs", "src/a.rs"));
    assert!(has(&g, "tests/t.rs", "src/a.rs"));
    assert_eq!(g.cycles.len(), 1, "a and b depend on each other");
    assert_eq!(g.stats.external, [("serde".to_owned(), 1)]);
}

#[test]
fn mod_lines_alone_are_not_a_cycle() {
    let g = project(&[("Cargo.toml", "[package]\nname = \"x\"\n"), ("src/lib.rs", "mod a;\n"), ("src/a.rs", "use crate::Thing;\n")]);
    // a.rs uses the crate root, and the root has a `mod a;` line: a tree, not a loop.
    assert!(g.cycles.is_empty());
    assert!(has(&g, "src/lib.rs", "src/a.rs") && has(&g, "src/a.rs", "src/lib.rs"));
}

#[test]
fn go_packages_are_the_nodes() {
    let g = project(&[
        ("go.mod", "module example.com/app\n\ngo 1.22\n"),
        ("main.go", "package main\nimport (\n\t\"fmt\"\n\t\"example.com/app/internal/store\"\n)\n"),
        ("internal/store/store.go", "package store\nimport \"example.com/app/internal/model\"\n"),
        ("internal/store/more.go", "package store\n"),
        ("internal/model/model.go", "package model\n"),
    ]);
    let paths: Vec<&str> = g.nodes.iter().map(|n| n.path.as_str()).collect();
    assert_eq!(paths, ["./", "internal/model/", "internal/store/"]);
    assert!(has(&g, "./", "internal/store/"));
    assert!(has(&g, "internal/store/", "internal/model/"));
    assert!(g.nodes.iter().all(|n| n.kind == NodeKind::Package));
    assert_eq!(g.stats.external, [("fmt".to_owned(), 1)]);
}

#[test]
fn c_includes_with_backslashes_and_include_folders() {
    let g = project(&[
        ("src/main.c", "#include \"util.h\"\n#include \"sub\\deep.h\"\n#include <proj/api.h>\n#include <stdio.h>\n"),
        ("src/util.h", ""),
        ("src/sub/deep.h", ""),
        ("include/proj/api.h", "#include \"proj/base.h\"\n"),
        ("include/proj/base.h", ""),
    ]);
    assert!(has(&g, "src/main.c", "src/util.h"));
    assert!(has(&g, "src/main.c", "src/sub/deep.h"));
    assert!(has(&g, "src/main.c", "include/proj/api.h"));
    assert!(has(&g, "include/proj/api.h", "include/proj/base.h"));
    assert_eq!(g.stats.external, [("stdio.h".to_owned(), 1)]);
}

#[test]
fn a_folder_view_keeps_its_neighbours_marked() {
    let g = project(&[("a/x.ts", "import './y'\nimport '../b/z'\n"), ("a/y.ts", ""), ("b/z.ts", "import '../c/w'\n"), ("c/w.ts", "")]);
    let view = scoped(&g, "a");
    let paths: Vec<(&str, bool)> = view.nodes.iter().map(|n| (n.path.as_str(), n.outside)).collect();
    assert_eq!(paths, [("a/x.ts", false), ("a/y.ts", false), ("b/z.ts", true)]);
    assert_eq!(view.edges.len(), 2);
    assert_eq!(scoped(&g, "").nodes.len(), 4);
}

#[test]
fn the_file_limit_and_the_edge_limit_say_so() {
    let files: Vec<(String, String)> = (0..20).map(|i| (format!("f{i:02}.js"), format!("import './f{:02}'\n", (i + 1) % 20))).collect();
    let paths: Vec<String> = files.iter().map(|(p, _)| p.clone()).collect();
    let sources = files.iter().map(|(p, t)| SourceFile { path: p.clone(), text: t.clone() }).collect();
    let g = build(&paths, sources, &Limits { max_files: 5, ..Limits::default() });
    assert!(g.truncated.files);
    assert_eq!(g.nodes.len(), 5);
}

#[test]
fn files_are_known_by_their_names() {
    assert_eq!(lang_of("a/b.TSX"), Some(Lang::Js));
    assert_eq!(lang_of("x/Cargo.toml"), Some(Lang::Manifest));
    assert_eq!(lang_of("README.md"), None);
    assert_eq!(lang_of("noext"), None);
    assert!(skipped_name("dist/app.min.js"));
    assert!(!skipped_name("src/app.js"));
}

#[test]
fn java_finds_imports_same_package_uses_and_star_imports() {
    let g = project(&[
        ("src/main/java/com/acme/app/Main.java", "package com.acme.app;\nimport com.acme.util.Strings;\nimport com.acme.model.*;\nimport static com.acme.util.Maths.max;\nimport java.util.List;\nimport org.springframework.stereotype.Service;\npublic class Main { Helper h; User u; }\n"),
        ("src/main/java/com/acme/app/Helper.java", "package com.acme.app;\npublic class Helper { Main m; }\n"),
        ("src/main/java/com/acme/util/Strings.java", "package com.acme.util;\npublic class Strings {}\n"),
        ("src/main/java/com/acme/util/Maths.java", "package com.acme.util;\npublic class Maths { static int max() { return 1; } }\n"),
        ("src/main/java/com/acme/model/User.java", "package com.acme.model;\npublic class User {}\n"),
        ("src/main/java/com/acme/model/Unused.java", "package com.acme.model;\npublic class Unused {}\n"),
    ]);
    let main = "src/main/java/com/acme/app/Main.java";
    assert!(has(&g, main, "src/main/java/com/acme/util/Strings.java"));
    assert!(has(&g, main, "src/main/java/com/acme/util/Maths.java"), "a static import leads to its class");
    assert!(has(&g, main, "src/main/java/com/acme/app/Helper.java"), "the same package needs no import");
    assert!(has(&g, "src/main/java/com/acme/app/Helper.java", main));
    assert!(has(&g, main, "src/main/java/com/acme/model/User.java"), "a star import leads to the classes that are used");
    assert!(!has(&g, main, "src/main/java/com/acme/model/Unused.java"));
    assert_eq!(g.cycles.len(), 1, "Main and Helper use each other");
    let outside: Vec<&str> = g.stats.external.iter().map(|(n, _)| n.as_str()).collect();
    assert!(outside.contains(&"java.util") && outside.contains(&"org.springframework"));
}

#[test]
fn kotlin_top_level_functions_aliases_and_nested_imports() {
    let g = project(&[
        ("app/src/Main.kt", "package app\nimport lib.tools.fmt\nimport lib.model.Outer.Inner\nimport lib.model.Person as P\nfun main() { Local() }\n"),
        ("app/src/Local.kt", "package app\nclass Local\n"),
        ("lib/Tools.kt", "package lib.tools\nfun fmt(x: Int) = x\n"),
        ("lib/Model.kt", "package lib.model\nclass Outer { class Inner }\ndata class Person(val n: String)\n"),
    ]);
    assert!(has(&g, "app/src/Main.kt", "lib/Tools.kt"), "a top-level function is found by its name");
    assert!(has(&g, "app/src/Main.kt", "lib/Model.kt"));
    assert!(has(&g, "app/src/Main.kt", "app/src/Local.kt"));
    assert!(g.cycles.is_empty());
    assert_eq!(lang_of("x/Build.gradle.kts"), Some(Lang::Jvm));
}
