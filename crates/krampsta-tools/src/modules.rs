//! The project's module graph, file to file: which source file uses which. Read from the text, not
//! a compiler: Rust's `mod`, `crate::`, `super::`, `self::` and other workspace crates' paths;
//! JavaScript and TypeScript's relative `import`/`require`; Python's `import` and `from … import`.
//! A path that names no file in the project (a library's) draws no edge.

use std::collections::{BTreeSet, HashMap, HashSet};

use krampsta_agent::{ModuleGraph, ProjectFiles};

use crate::project::Project;

/// The most source files read.
pub(crate) const MAX_SOURCES: usize = 4000;
/// A bigger source file is skipped: generated, not written.
pub(crate) const MAX_SOURCE: u64 = 512 * 1024;

const SCRIPT_EXTS: [&str; 8] = ["ts", "tsx", "js", "jsx", "mjs", "cjs", "vue", "svelte"];

/// Reads the project's sources and links them.
pub fn module_graph(project: &Project, files: &ProjectFiles) -> ModuleGraph {
    let mut truncated = files.truncated;
    let mut sources = Vec::new();
    for (i, path) in files.paths.iter().enumerate() {
        if !is_source(path) && !path.ends_with("Cargo.toml") {
            continue;
        }
        if files.sizes.get(i).is_some_and(|size| *size > MAX_SOURCE) {
            continue;
        }
        if sources.len() == MAX_SOURCES {
            truncated = true;
            break;
        }
        sources.push(path.as_str());
    }
    let root = project.root();
    let texts: HashMap<&str, String> =
        sources.iter().filter_map(|p| Some((*p, std::fs::read_to_string(root.join(p)).ok()?))).collect();
    let mut graph = graph_of(&files.paths, |p| texts.get(p).map(String::as_str));
    graph.truncated |= truncated;
    graph
}

fn is_source(path: &str) -> bool {
    let ext = path.rsplit_once('.').map_or("", |(_, e)| e);
    ext == "rs" || ext == "py" || SCRIPT_EXTS.contains(&ext)
}

/// Links `paths` by what `text` says each one uses (`None`: not read).
pub fn graph_of<'a>(paths: &[String], text: impl Fn(&str) -> Option<&'a str>) -> ModuleGraph {
    let all: HashSet<&str> = paths.iter().map(String::as_str).collect();
    let crates = Crates::find(paths, &all, &text);
    let mut edges: BTreeSet<(String, String)> = BTreeSet::new();
    for path in paths {
        let Some(source) = text(path) else { continue };
        let ext = path.rsplit_once('.').map_or("", |(_, e)| e);
        let used = match ext {
            "rs" => rust_uses(path, source, &all, &crates),
            "py" => python_uses(path, source, &all),
            e if SCRIPT_EXTS.contains(&e) => script_uses(path, source, &all),
            _ => continue,
        };
        for to in used {
            if to != *path {
                edges.insert((path.clone(), to));
            }
        }
    }
    let mut files: Vec<String> = edges.iter().flat_map(|(a, b)| [a.clone(), b.clone()]).collect();
    files.sort();
    files.dedup();
    let index: HashMap<&str, u32> = files.iter().enumerate().map(|(i, f)| (f.as_str(), i as u32)).collect();
    let edges = edges.iter().map(|(a, b)| (index[a.as_str()], index[b.as_str()])).collect();
    ModuleGraph { files, edges, truncated: false }
}

/// The Rust crates in the project: each one's `src/` folder, and the name others use for it.
struct Crates {
    /// `src/` folders, longest first, so a file finds its own crate.
    roots: Vec<String>,
    /// A crate's name as code writes it (`-` as `_`) → its `src/` folder.
    by_name: HashMap<String, String>,
}

impl Crates {
    fn find<'a>(paths: &[String], all: &HashSet<&str>, text: &impl Fn(&str) -> Option<&'a str>) -> Crates {
        let mut roots: Vec<String> = paths
            .iter()
            .filter_map(|p| p.strip_suffix("lib.rs").or_else(|| p.strip_suffix("main.rs")))
            .filter(|dir| dir.is_empty() || dir.ends_with("src/"))
            .map(str::to_owned)
            .collect();
        roots.sort_by_key(|r| std::cmp::Reverse(r.len()));
        roots.dedup();
        let mut by_name = HashMap::new();
        for src in &roots {
            let manifest = format!("{}Cargo.toml", src.strip_suffix("src/").unwrap_or(src));
            let has_lib = all.contains(format!("{src}lib.rs").as_str());
            if let (true, Some(name)) = (has_lib, text(&manifest).and_then(package_name)) {
                by_name.insert(name.replace('-', "_"), src.clone());
            }
        }
        Crates { roots, by_name }
    }

    fn root_of(&self, path: &str) -> Option<&str> {
        self.roots.iter().map(String::as_str).find(|r| path.starts_with(r))
    }
}

/// `[package]`'s `name` in a `Cargo.toml`.
fn package_name(manifest: &str) -> Option<String> {
    let mut in_package = false;
    for line in manifest.lines().map(str::trim) {
        if line.starts_with('[') {
            in_package = line == "[package]";
        } else if in_package && let Some(rest) = line.strip_prefix("name") {
            let value = rest.trim_start().strip_prefix('=')?.trim();
            return Some(value.trim_matches('"').to_owned());
        }
    }
    None
}

/// The file of module `segments` in the crate at `src`: `a/b.rs` or `a/b/mod.rs`, or the root.
fn module_file(src: &str, segments: &[&str], all: &HashSet<&str>) -> Option<String> {
    if segments.is_empty() {
        return ["lib.rs", "main.rs"].iter().map(|f| format!("{src}{f}")).find(|f| all.contains(f.as_str()));
    }
    let joined = segments.join("/");
    [format!("{src}{joined}.rs"), format!("{src}{joined}/mod.rs")].into_iter().find(|f| all.contains(f.as_str()))
}

/// The module path of file `path` in the crate at `src`: `a/b.rs` and `a/b/mod.rs` are `[a, b]`.
fn module_path<'p>(path: &'p str, src: &str) -> Vec<&'p str> {
    let inner = path.strip_prefix(src).unwrap_or(path).strip_suffix(".rs").unwrap_or(path);
    let mut segments: Vec<&str> = inner.split('/').collect();
    if matches!(segments.last(), Some(&("mod" | "lib" | "main"))) {
        segments.pop();
    }
    segments
}

/// The longest start of `segments` under `base` that is a file: `a::b::Thing` is `a/b.rs`.
fn deepest(src: &str, base: &[&str], segments: &[&str], all: &HashSet<&str>) -> Option<String> {
    (0..=segments.len()).rev().find_map(|n| {
        let full: Vec<&str> = base.iter().chain(&segments[..n]).copied().collect();
        module_file(src, &full, all)
    })
}

fn rust_uses(path: &str, source: &str, all: &HashSet<&str>, crates: &Crates) -> Vec<String> {
    let Some(src) = crates.root_of(path) else { return Vec::new() };
    let own = module_path(path, src);
    // `mod x;` in `a/b.rs` or `a/b/mod.rs` is `a/b/x`: the file's own module path, one deeper.
    let mut used = Vec::new();
    for line in source.lines().map(str::trim) {
        // Tests come last, and their `super::` means the file itself.
        if line.starts_with("#[cfg(test)]") {
            break;
        }
        if line.starts_with("//") {
            continue;
        }
        if let Some(name) = mod_declaration(line) {
            let mut segments = own.clone();
            segments.push(name);
            used.extend(module_file(src, &segments, all));
            continue;
        }
        for chain in paths_in(line) {
            let parts: Vec<&str> = chain.split("::").filter(|s| !s.is_empty() && *s != "*").collect();
            let Some((head, rest)) = parts.split_first() else { continue };
            let found = match *head {
                "crate" => deepest(src, &[], rest, all),
                "self" => deepest(src, &own, rest, all),
                "super" => {
                    let ups = 1 + rest.iter().take_while(|s| **s == "super").count();
                    let base = &own[..own.len().saturating_sub(ups)];
                    deepest(src, base, &rest[ups - 1..], all)
                }
                name => crates
                    .by_name
                    .get(name)
                    .filter(|other| *other != src)
                    .and_then(|other| deepest(other, &[], rest, all)),
            };
            used.extend(found);
        }
    }
    used
}

/// `x` from `mod x;`, `pub mod x;` or `pub(crate) mod x;`.
fn mod_declaration(line: &str) -> Option<&str> {
    let line = line.strip_prefix("pub").map_or(line, |rest| {
        let rest = rest.trim_start();
        rest.strip_prefix('(').and_then(|r| r.split_once(')')).map_or(rest, |(_, after)| after).trim_start()
    });
    let name = line.strip_prefix("mod ")?.strip_suffix(';')?.trim();
    name.chars().all(|c| c.is_alphanumeric() || c == '_').then_some(name)
}

/// Every `a::b::c` path in `line`, a `use a::{b, c::d}` group spread into `a::b` and `a::c::d`.
fn paths_in(line: &str) -> Vec<String> {
    let bytes = line.as_bytes();
    let ident = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    let mut found = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if !ident(bytes[i]) || (i > 0 && (ident(bytes[i - 1]) || bytes[i - 1] == b':')) {
            i += 1;
            continue;
        }
        let start = i;
        while i < bytes.len() && (ident(bytes[i]) || line[i..].starts_with("::")) {
            i += if bytes[i] == b':' { 2 } else { 1 };
        }
        let chain = &line[start..i];
        if !chain.contains("::") {
            continue;
        }
        if chain.ends_with("::") && bytes.get(i) == Some(&b'{') {
            let end = line[i..].find('}').map_or(line.len(), |e| i + e);
            for item in line[i + 1..end].split(',') {
                let item = item.trim().split([' ', '{']).next().unwrap_or("");
                found.push(format!("{chain}{item}"));
            }
            i = end;
        } else {
            found.push(chain.trim_end_matches("::").to_owned());
        }
    }
    found
}

/// `path` with `.` and `..` worked out; `None` above the project.
fn normalize(path: &str) -> Option<String> {
    let mut out: Vec<&str> = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                out.pop()?;
            }
            p => out.push(p),
        }
    }
    Some(out.join("/"))
}

fn folder(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(dir, _)| dir)
}

fn script_uses(path: &str, source: &str, all: &HashSet<&str>) -> Vec<String> {
    let mut used = Vec::new();
    for marker in ["from ", "import ", "require(", "import("] {
        for (at, _) in source.match_indices(marker) {
            let rest = source[at + marker.len()..].trim_start();
            let Some(quote) = rest.chars().next().filter(|c| matches!(c, '\'' | '"' | '`')) else { continue };
            let Some(spec) = rest[1..].split(quote).next() else { continue };
            if !spec.starts_with('.') {
                continue;
            }
            let Some(base) = normalize(&format!("{}/{spec}", folder(path))) else { continue };
            let candidates = std::iter::once(base.clone())
                .chain(SCRIPT_EXTS.iter().map(|e| format!("{base}.{e}")))
                .chain(SCRIPT_EXTS.iter().map(|e| format!("{base}/index.{e}")));
            used.extend(candidates.into_iter().find(|c| all.contains(c.as_str())));
        }
    }
    used
}

fn python_uses(path: &str, source: &str, all: &HashSet<&str>) -> Vec<String> {
    let file = |base: &str| {
        [format!("{base}.py"), format!("{base}/__init__.py")].into_iter().find(|f| all.contains(f.as_str()))
    };
    let mut used = Vec::new();
    for line in source.lines().map(str::trim) {
        let (module, names): (&str, Vec<&str>) = if let Some(rest) = line.strip_prefix("from ") {
            let Some((module, names)) = rest.split_once(" import ") else { continue };
            (module.trim(), names.split(',').map(|n| n.trim().split(' ').next().unwrap_or("")).collect())
        } else if let Some(rest) = line.strip_prefix("import ") {
            for module in rest.split(',').map(|m| m.trim().split(' ').next().unwrap_or("")) {
                let base = module.replace('.', "/");
                used.extend(["", "src/"].iter().find_map(|root| file(&format!("{root}{base}"))));
            }
            continue;
        } else {
            continue;
        };
        let dots = module.chars().take_while(|c| *c == '.').count();
        let dotted = module[dots..].replace('.', "/");
        let bases: Vec<String> = if dots > 0 {
            let mut dir = folder(path).to_owned();
            for _ in 1..dots {
                dir = folder(&dir).to_owned();
            }
            vec![
                [dir.as_str(), dotted.as_str()].iter().filter(|s| !s.is_empty()).copied().collect::<Vec<_>>().join("/"),
            ]
        } else {
            vec![dotted.clone(), format!("src/{dotted}")]
        };
        for base in bases {
            // `from pkg import mod` may name a module, or something inside `pkg`.
            let inner: Vec<String> = names.iter().filter_map(|n| file(&format!("{base}/{n}"))).collect();
            if inner.is_empty() {
                used.extend(file(&base));
            } else {
                used.extend(inner);
            }
        }
    }
    used
}

#[cfg(test)]
mod tests {
    use super::*;

    fn graph(files: &[(&str, &str)]) -> Vec<(String, String)> {
        let paths: Vec<String> = files.iter().map(|(p, _)| (*p).to_owned()).collect();
        let g = graph_of(&paths, |p| files.iter().find(|(q, _)| *q == p).map(|(_, t)| *t));
        let name = |i: u32| g.files[i as usize].clone();
        g.edges.iter().map(|(a, b)| (name(*a), name(*b))).collect()
    }

    fn has(edges: &[(String, String)], from: &str, to: &str) -> bool {
        edges.iter().any(|(a, b)| a == from && b == to)
    }

    #[test]
    fn rust_files_link_by_mod_crate_super_and_other_crates() {
        let edges = graph(&[
            ("app/Cargo.toml", "[package]\nname = \"app\"\n"),
            ("app/src/main.rs", "mod net;\nuse core_lib::Session;\nfn main() { net::client::go(); }\n"),
            ("app/src/net/mod.rs", "pub mod client;\npub(crate) mod retry;\n"),
            (
                "app/src/net/client.rs",
                "use super::retry::Backoff;\nuse crate::{net::retry, views::list};\n#[cfg(test)]\nmod tests { use super::*; }\n",
            ),
            ("app/src/net/retry.rs", "// crate::views::list in a comment\nuse std::time::Duration;\n"),
            ("app/src/views/list.rs", "pub fn x() { crate::net::client::go() }\n"),
            ("core/Cargo.toml", "[package]\nname = \"core-lib\"\n[dependencies]\nname = \"not this\"\n"),
            ("core/src/lib.rs", "pub mod session;\n"),
            ("core/src/session.rs", "pub struct Session;\n"),
        ]);
        assert!(has(&edges, "app/src/main.rs", "app/src/net/mod.rs"), "mod");
        assert!(has(&edges, "app/src/main.rs", "core/src/lib.rs"), "another crate, by its name");
        assert!(has(&edges, "app/src/net/mod.rs", "app/src/net/client.rs"));
        assert!(has(&edges, "app/src/net/mod.rs", "app/src/net/retry.rs"), "pub(crate) mod");
        assert!(has(&edges, "app/src/net/client.rs", "app/src/net/retry.rs"), "super::");
        assert!(has(&edges, "app/src/net/client.rs", "app/src/views/list.rs"), "a use group");
        assert!(has(&edges, "app/src/views/list.rs", "app/src/net/client.rs"), "a path in code");
        assert!(!edges.iter().any(|(a, _)| a == "app/src/net/retry.rs"), "comments and std draw nothing");
        assert!(!has(&edges, "app/src/net/client.rs", "app/src/net/mod.rs"), "the tests' super:: is the file");
    }

    #[test]
    fn scripts_link_relative_imports_and_python_its_modules() {
        let edges = graph(&[
            (
                "web/app.ts",
                "import { a } from './lib/a';\nimport React from 'react';\nconst b = require(\"../shared/b.js\");\n",
            ),
            ("web/lib/a.ts", "export * from './index'\n"),
            ("web/lib/index.tsx", ""),
            ("shared/b.js", ""),
            ("pkg/__init__.py", ""),
            ("pkg/tool.py", "from . import util\nfrom .util import helper\nimport pkg.models\nimport os\n"),
            ("pkg/util.py", ""),
            ("pkg/models/__init__.py", ""),
        ]);
        assert!(has(&edges, "web/app.ts", "web/lib/a.ts"), "an extension added");
        assert!(has(&edges, "web/app.ts", "shared/b.js"), "require, up a folder");
        assert!(has(&edges, "web/lib/a.ts", "web/lib/index.tsx"));
        assert!(has(&edges, "pkg/tool.py", "pkg/util.py"), "relative");
        assert!(has(&edges, "pkg/tool.py", "pkg/models/__init__.py"), "a package");
        assert_eq!(edges.iter().filter(|(a, _)| a == "web/app.ts").count(), 2, "libraries draw nothing");
    }
}
