//! The standard library's signatures, read from `docs/STDLIB.md`.
//!
//! The listing is embedded with `include_str!` and its ```` ```glass-outline ````
//! blocks are parsed in outline mode, so the docs and the checker can't
//! drift apart. A block belongs to the module named by its `## std.X`
//! heading, or to `std.prelude` (prelude functions, `Entry`, and the
//! methods of built-in types). Inside a block, a comment line
//! `// std.NAME ...` starts the declarations of module `std.NAME`.
//!
//! What the listing can't express is in [`SPECIAL_DECLS`] (extra
//! declarations, written in the same outline syntax) and
//! [`method_bounds`] (bounds the listing states only in comments, such as
//! `// T: Eq` on `List.contains`). Other special cases live in the body
//! checker and are marked `// std special case`: `todo`/`panic` take their
//! type from context, `dbg` warns, `json.decode` gets `T` from the expected
//! type through ordinary inference, `Atom.update` requires a pure function,
//! and `Atom.new` rejects values containing an `Atom` or a function.

use crate::ty::{Bounds, Builtin};
use glass_diag::{Diagnostic, SourceFile};
use glass_syntax::ast;
use std::sync::Arc;

/// The normative listing.
pub const STDLIB_MD: &str = include_str!("../../../docs/STDLIB.md");

/// Declarations the listing describes only in prose or comments.
/// - `Float.sin`'s comment says "also cos, tan, exp, ln, log10".
/// - `List`'s comment shows `(0..n).to_list()`, so ranges have `to_list`.
pub const SPECIAL_DECLS: &str = "\
impl Float {
    fn cos(self) -> Float
    fn tan(self) -> Float
    fn exp(self) -> Float
    fn ln(self) -> Float
    fn log10(self) -> Float
}

impl Range {
    fn to_list(self) -> List[Int]
}
";

/// One std module: its name (`std.json`, `std.prelude`), the outline text
/// as written in the listing, and its parse.
pub struct StdModule {
    pub name: String,
    pub file: Arc<SourceFile>,
    pub ast: Arc<ast::File>,
    /// Parse problems in the listing itself (a doc bug; tests assert none).
    pub diags: Vec<Diagnostic>,
}

/// Splits the listing into modules and parses each one.
pub fn load() -> Vec<StdModule> {
    let mut modules: Vec<(String, String)> = Vec::new();
    let mut push = |name: &str, text: &str| {
        if let Some(m) = modules.iter_mut().find(|(n, _)| n == name) {
            m.1.push('\n');
            m.1.push_str(text);
        } else {
            modules.push((name.to_string(), text.to_string()));
        }
    };
    let mut heading = String::new();
    for block in split_blocks(STDLIB_MD, &mut heading) {
        let (default, text) = block;
        let mut current = default;
        let mut buf = String::new();
        for line in text.lines() {
            if let Some(m) = module_comment(line) {
                if !buf.trim().is_empty() {
                    push(&current, &buf);
                }
                buf.clear();
                current = format!("std.{m}");
            }
            buf.push_str(line);
            buf.push('\n');
        }
        if !buf.trim().is_empty() {
            push(&current, &buf);
        }
    }
    push("std.prelude", SPECIAL_DECLS);
    modules
        .into_iter()
        .map(|(name, text)| {
            let file = SourceFile::new(name.clone(), text);
            let (ast, diags) = glass_syntax::parse_outline(&file);
            StdModule { name, file, ast: Arc::new(ast), diags }
        })
        .collect()
}

/// The outline blocks with the module each starts in.
fn split_blocks(md: &str, heading: &mut String) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut lines = md.lines();
    while let Some(line) = lines.next() {
        if let Some(h) = line.strip_prefix("## ") {
            *heading = h.trim().to_string();
            continue;
        }
        if line.trim() == "```glass-outline" {
            let mut text = String::new();
            for l in lines.by_ref() {
                if l.trim() == "```" {
                    break;
                }
                text.push_str(l);
                text.push('\n');
            }
            let default = if heading.starts_with("std.") && !heading.contains(',') {
                heading.split_whitespace().next().unwrap_or("std.prelude").to_string()
            } else {
                "std.prelude".to_string()
            };
            out.push((default, text));
        }
    }
    out
}

/// `// std.fs. Paths are Strings` gives `fs`.
fn module_comment(line: &str) -> Option<&str> {
    let rest = line.trim_start().strip_prefix("// std.")?;
    let end = rest.find(|c: char| !c.is_ascii_lowercase()).unwrap_or(rest.len());
    (end > 0).then(|| &rest[..end])
}

/// The raw listing text of one std module, for `glass outline std.X`
/// (`std` alone prints every block).
pub fn listing(module: &str) -> Option<String> {
    if module == "std" {
        let mut heading = String::new();
        let blocks = split_blocks(STDLIB_MD, &mut heading);
        return Some(blocks.into_iter().map(|(_, t)| t).collect::<Vec<_>>().join("\n"));
    }
    load().into_iter().find(|m| m.name == module).map(|m| m.file.text.clone())
}

/// The documented copies of the listing, one per module, in the order
/// [`load`] produces the modules (ADR-222). Each is its module's
/// [`listing`] with `///` doc lines inserted before items; a test strips
/// them and compares.
pub const DOC_FILES: &[(&str, &str)] = &[
    ("std.prelude", include_str!("../../../docs/std/prelude.gls")),
    ("std.io", include_str!("../../../docs/std/io.gls")),
    ("std.fs", include_str!("../../../docs/std/fs.gls")),
    ("std.env", include_str!("../../../docs/std/env.gls")),
    ("std.proc", include_str!("../../../docs/std/proc.gls")),
    ("std.json", include_str!("../../../docs/std/json.gls")),
    ("std.csv", include_str!("../../../docs/std/csv.gls")),
    ("std.cli", include_str!("../../../docs/std/cli.gls")),
    ("std.http", include_str!("../../../docs/std/http.gls")),
    ("std.net", include_str!("../../../docs/std/net.gls")),
    ("std.sync", include_str!("../../../docs/std/sync.gls")),
    ("std.time", include_str!("../../../docs/std/time.gls")),
    ("std.random", include_str!("../../../docs/std/random.gls")),
    ("std.regex", include_str!("../../../docs/std/regex.gls")),
    ("std.math", include_str!("../../../docs/std/math.gls")),
];

/// One std module's listing with its `///` docs, for `glass outline std.X`
/// (`std` alone concatenates every module in [`DOC_FILES`] order).
pub fn documented(module: &str) -> Option<String> {
    if module == "std" {
        let mut out = String::new();
        for (_, text) in DOC_FILES {
            out.push_str(text);
            if !out.ends_with("\n\n") {
                out.push('\n');
            }
        }
        return Some(out);
    }
    DOC_FILES.iter().find(|(n, _)| *n == module).map(|(_, t)| t.to_string())
}

/// An item of a documented module file with the doc written before it.
#[derive(Debug, Clone)]
pub struct DocItem {
    /// `std.fs`, `std.prelude`.
    pub module: String,
    /// The type of the enclosing `impl`, for methods.
    pub owner: Option<String>,
    /// `fn`, `struct`, `enum`, `const`, `trait` or `type`.
    pub kind: String,
    pub name: String,
    /// The item's line, trimmed.
    pub signature: String,
    /// 1-based line in the module file.
    pub line: usize,
    /// The doc with the `/// ` prefixes removed (empty if none).
    pub doc: String,
}

/// Every item of a documented module file, with its doc.
pub fn doc_items(module: &str, text: &str) -> Vec<DocItem> {
    let mut out = Vec::new();
    let mut owner: Option<String> = None;
    let mut doc: Vec<&str> = Vec::new();
    for (i, line) in text.lines().enumerate() {
        let t = line.trim();
        if let Some(d) = t.strip_prefix("///") {
            doc.push(d.strip_prefix(' ').unwrap_or(d));
            continue;
        }
        if !line.starts_with(char::is_whitespace) {
            if let Some(rest) = t.strip_prefix("impl ") {
                let end = rest.find(|c: char| !(c.is_alphanumeric() || c == '_')).unwrap_or(rest.len());
                owner = Some(rest[..end].to_string());
            } else if t == "}" {
                owner = None;
            }
        }
        let mut words = t.splitn(2, ' ');
        let kind = words.next().unwrap_or("");
        if ["fn", "struct", "enum", "const", "trait", "type"].contains(&kind) {
            let rest = words.next().unwrap_or("");
            let end = rest.find(|c: char| !(c.is_alphanumeric() || c == '_')).unwrap_or(rest.len());
            out.push(DocItem {
                module: module.to_string(),
                owner: if line.starts_with(char::is_whitespace) { owner.clone() } else { None },
                kind: kind.to_string(),
                name: rest[..end].to_string(),
                signature: t.to_string(),
                line: i + 1,
                doc: doc.join("\n"),
            });
        }
        doc.clear();
    }
    out
}

/// Every documented item of every std module.
pub fn all_doc_items() -> Vec<DocItem> {
    DOC_FILES.iter().flat_map(|(m, t)| doc_items(m, t)).collect()
}

/// The doc of a std item by its qualified name as the checker spells it
/// (`List.map`, `print`, `std.json.decode`, `std.sync.Atom.new`), for hover.
pub fn item_doc(qualified: &str) -> Option<String> {
    all_doc_items().into_iter().filter(|i| !i.doc.is_empty()).find_map(|i| {
        let local = match &i.owner {
            Some(o) => format!("{o}.{}", i.name),
            None => i.name.clone(),
        };
        let q = if i.module == "std.prelude" { local } else { format!("{}.{local}", i.module) };
        (q == qualified).then(|| i.doc)
    })
}

/// How an example in a doc is treated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExampleKind {
    /// Checked and run as a test.
    Run,
    /// ```` ```no_run ````: checked, not run (needs the network, the
    /// environment or other programs).
    NoRun,
    /// ```` ```no_check ````: neither.
    NoCheck,
}

/// A fenced example from an item's doc.
#[derive(Debug, Clone)]
pub struct Example {
    pub module: String,
    pub item: String,
    pub index: usize,
    pub kind: ExampleKind,
    pub code: String,
}

/// The fenced examples of a doc (the text with `/// ` removed).
pub fn doc_examples(doc: &str) -> Vec<(ExampleKind, String)> {
    let mut out = Vec::new();
    let mut cur: Option<(ExampleKind, String)> = None;
    for line in doc.lines() {
        if let Some(info) = line.trim_end().strip_prefix("```") {
            match cur.take() {
                Some(done) => out.push(done),
                None => {
                    let kind = match info.trim() {
                        "no_check" => ExampleKind::NoCheck,
                        "no_run" => ExampleKind::NoRun,
                        _ => ExampleKind::Run,
                    };
                    cur = Some((kind, String::new()));
                }
            }
        } else if let Some((_, code)) = cur.as_mut() {
            code.push_str(line);
            code.push('\n');
        }
    }
    out
}

/// Every example in the std docs.
pub fn examples() -> Vec<Example> {
    let mut out = Vec::new();
    for item in all_doc_items() {
        for (index, (kind, code)) in doc_examples(&item.doc).into_iter().enumerate() {
            let name = match &item.owner {
                Some(o) => format!("{o}.{}", item.name),
                None => item.name.clone(),
            };
            out.push(Example { module: item.module.clone(), item: name, index, kind, code });
        }
    }
    out
}

/// The std modules a program can import with `use std.X`.
const IMPORTABLE: &[&str] =
    &["io", "fs", "env", "proc", "json", "csv", "cli", "http", "net", "sync", "time", "random", "regex", "math"];

/// A scratch program for one example. Its `use` lines go first, plus a
/// `use std.X` for every module the code mentions as `X.`. Code with
/// top-level items (`fn`, `struct`, `test`, ...) is used as written;
/// anything else becomes the body of one `test`.
pub fn scratch_program(ex: &Example) -> String {
    let mut uses: Vec<String> = Vec::new();
    let mut body = String::new();
    for line in ex.code.lines() {
        if line.starts_with("use ") {
            uses.push(line.trim().to_string());
        } else {
            body.push_str(line);
            body.push('\n');
        }
    }
    for m in IMPORTABLE {
        let used = body.match_indices(&format!("{m}.")).any(|(i, _)| {
            !body[..i].chars().next_back().is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '.')
        });
        let imported = uses.iter().any(|u| u == &format!("use std.{m}") || u.starts_with(&format!("use std.{m}.")));
        if used && !imported {
            uses.push(format!("use std.{m}"));
        }
    }
    let top_level = body.lines().any(|l| {
        ["fn ", "struct ", "enum ", "impl ", "pub ", "test ", "const "].iter().any(|k| l.starts_with(k))
    });
    let mut out = uses.join("\n");
    out.push_str("\n\n");
    if top_level {
        out.push_str(&body);
    } else {
        out.push_str(&format!("test \"{} {}\" {{\n", ex.item, ex.index + 1));
        for l in body.lines() {
            out.push_str("    ");
            out.push_str(l);
            out.push('\n');
        }
        out.push_str("}\n");
    }
    out
}

/// Bounds on a built-in type's impl generics that a method needs, stated
/// in the listing only as comments (`// T: Eq`). Returns `(impl generic
/// index, bound)` pairs.
pub fn method_bounds(owner: Builtin, method: &str) -> &'static [(usize, Bounds)] {
    match (owner, method) {
        (Builtin::List, "contains" | "index_of") => &[(0, Bounds::EQ)],
        (Builtin::List, "sorted" | "is_sorted" | "min" | "max") => &[(0, Bounds::ORD)],
        (Builtin::List, "join") => &[(0, Bounds::SHOW)],
        (Builtin::List, "sum") => &[(0, Bounds::NUM)],
        (Builtin::List, "unique") => &[(0, Bounds::HASH)],
        (Builtin::Set, _) => &[(0, Bounds::HASH)],
        (Builtin::Map, _) => &[(0, Bounds::HASH)],
        _ => &[],
    }
}

/// Built-in types that can be `impl` targets in the listing (plus `Range`).
pub fn builtin_impl_target(name: &str) -> Option<Builtin> {
    if name == "Range" {
        return Some(Builtin::Range);
    }
    Builtin::from_name(name).map(|(b, _)| b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn listing_parses_into_modules() {
        let mods = load();
        for m in &mods {
            assert!(m.diags.is_empty(), "{}: {:?}", m.name, m.diags);
        }
        let names: Vec<&str> = mods.iter().map(|m| m.name.as_str()).collect();
        for want in [
            "std.prelude",
            "std.io",
            "std.fs",
            "std.env",
            "std.proc",
            "std.json",
            "std.csv",
            "std.cli",
            "std.http",
            "std.net",
            "std.sync",
            "std.time",
            "std.random",
            "std.regex",
            "std.math",
        ] {
            assert!(names.contains(&want), "missing {want} in {names:?}");
        }
    }

    fn strip_docs(text: &str) -> String {
        text.lines().filter(|l| !l.trim().starts_with("///")).map(|l| format!("{l}\n")).collect()
    }

    #[test]
    fn docs_strip_to_the_listing() {
        let names: Vec<String> = load().into_iter().map(|m| m.name).collect();
        let files: Vec<&str> = DOC_FILES.iter().map(|(n, _)| *n).collect();
        assert_eq!(names, files, "DOC_FILES must follow the module order of load()");
        for name in &names {
            let doc = documented(name).unwrap();
            assert_eq!(strip_docs(&doc), listing(name).unwrap(), "{name}: docs/std file drifted from docs/STDLIB.md");
        }
        assert_eq!(strip_docs(&documented("std").unwrap()).lines().filter(|l| l.trim_start().starts_with("fn ")).count() > 100, true);
    }

    #[test]
    fn every_item_has_a_doc_with_an_example() {
        let items = all_doc_items();
        assert!(items.len() >= 225, "only {} items", items.len());
        let mut bad = Vec::new();
        for it in &items {
            let ok = !it.doc.trim().is_empty() && !doc_examples(&it.doc).is_empty();
            let prose = it.doc.lines().take_while(|l| !l.starts_with("```")).any(|l| !l.trim().is_empty());
            if !ok || !prose {
                bad.push(format!("{} line {}: {}", it.module, it.line, it.signature));
            }
        }
        assert!(bad.is_empty(), "items without a doc and an example:\n{}", bad.join("\n"));
    }

    #[test]
    fn doc_examples_type_check() {
        let mut failures = Vec::new();
        let mut n = 0;
        for ex in examples() {
            if ex.kind == ExampleKind::NoCheck {
                continue;
            }
            n += 1;
            let src = scratch_program(&ex);
            let c = crate::check_source("example.gls", &src, crate::CheckOptions::default());
            let errs: Vec<String> = c.diagnostics.iter().filter(|d| d.is_error()).map(|d| format!("{}: {}", d.code, d.message)).collect();
            if !errs.is_empty() {
                failures.push(format!("{} {} #{}:\n{src}\n  {}", ex.module, ex.item, ex.index + 1, errs.join("\n  ")));
            }
        }
        assert!(n >= 225, "only {n} examples");
        assert!(failures.is_empty(), "{} examples fail to check:\n{}", failures.len(), failures.join("\n\n"));
    }
}
