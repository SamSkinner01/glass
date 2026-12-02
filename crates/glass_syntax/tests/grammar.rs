//! Conformance between the parser and `grammar/`:
//! - the EBNF mentions every keyword and operator, and every nonterminal it
//!   uses is defined;
//! - the GBNF (read by a small GBNF reader and an Earley recognizer below)
//!   accepts every file in the corpus that the parser accepts, and rejects a
//!   set of programs that break the newline rule and other syntax rules.

use glass_diag::SourceFile;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

// ---------------------------------------------------------------------------
// EBNF checks
// ---------------------------------------------------------------------------

#[test]
fn ebnf_is_complete_and_closed() {
    let text = std::fs::read_to_string(root().join("grammar/glass.ebnf")).unwrap();
    // Strip comments.
    let mut src = String::new();
    let mut rest = text.as_str();
    while let Some(i) = rest.find("/*") {
        src.push_str(&rest[..i]);
        let j = rest[i + 2..].find("*/").expect("unclosed comment") + i + 4;
        rest = &rest[j..];
    }
    src.push_str(rest);
    // Every keyword and operator spelling appears quoted.
    let mut missing = Vec::new();
    for (kw, _) in glass_syntax::token::KEYWORDS {
        if !src.contains(&format!("'{kw}'")) {
            missing.push(kw.to_string());
        }
    }
    for op in [
        "(", ")", "[", "]", "{", "}", ",", ".", "..", "..=", ":", ";", "?", "->", "=>", "=", "==", "!=", "<", "<=", ">", ">=", "+",
        "-", "*", "/", "%", "&", "&&", "|", "||", "^", "<<", ">>", "!", "+=", "-=", "*=", "/=", "%=", "&=", "|=", "^=", "<<=",
        ">>=",
    ] {
        if !src.contains(&format!("'{op}'")) {
            missing.push(op.to_string());
        }
    }
    assert!(missing.is_empty(), "not in the EBNF: {missing:?}");
    // Every nonterminal used is defined. Nonterminals are capitalized words.
    let defined: HashSet<&str> = src.lines().filter_map(|l| l.split_once("::=").map(|(n, _)| n.trim())).collect();
    let mut used = HashSet::new();
    let mut in_quote: Option<char> = None;
    let mut word = String::new();
    for c in src.chars().chain(std::iter::once(' ')) {
        if let Some(q) = in_quote {
            if c == q {
                in_quote = None;
            }
            continue;
        }
        if c == '\'' || c == '"' {
            in_quote = Some(c);
            continue;
        }
        if c == '[' {
            // A character class.
            in_quote = Some(']');
            continue;
        }
        if c.is_ascii_alphanumeric() {
            word.push(c);
        } else {
            if word.starts_with(|c: char| c.is_ascii_uppercase()) && word.len() > 1 {
                used.insert(std::mem::take(&mut word));
            }
            word.clear();
        }
    }
    let undefined: Vec<_> = used.iter().filter(|w| !defined.contains(w.as_str()) && *w != "NL").collect();
    assert!(undefined.is_empty(), "used but not defined in the EBNF: {undefined:?}");
}

// ---------------------------------------------------------------------------
// A GBNF reader
// ---------------------------------------------------------------------------

/// A set of characters: ranges, possibly negated.
#[derive(Clone, Debug)]
struct CharSet {
    ranges: Vec<(char, char)>,
    negated: bool,
}

impl CharSet {
    fn matches(&self, c: char) -> bool {
        self.ranges.iter().any(|&(a, b)| a <= c && c <= b) != self.negated
    }
}

#[derive(Clone, Copy, Debug)]
enum Sym {
    T(usize),
    N(usize),
}

struct Grammar {
    names: Vec<String>,
    /// Productions: (left-hand nonterminal, right-hand side).
    prods: Vec<(usize, Vec<Sym>)>,
    /// Productions of each nonterminal.
    by_lhs: Vec<Vec<usize>>,
    sets: Vec<CharSet>,
    nullable: Vec<bool>,
    defined: Vec<bool>,
}

struct Reader<'a> {
    s: &'a [char],
    i: usize,
    g: Grammar,
    ids: HashMap<String, usize>,
    fresh: usize,
}

impl<'a> Reader<'a> {
    fn nt(&mut self, name: &str) -> usize {
        if let Some(&i) = self.ids.get(name) {
            return i;
        }
        let i = self.g.names.len();
        self.g.names.push(name.to_string());
        self.g.by_lhs.push(Vec::new());
        self.g.defined.push(false);
        self.ids.insert(name.to_string(), i);
        i
    }

    fn fresh_nt(&mut self) -> usize {
        self.fresh += 1;
        let i = self.nt(&format!("<aux{}>", self.fresh));
        self.g.defined[i] = true;
        i
    }

    fn add(&mut self, lhs: usize, rhs: Vec<Sym>) {
        self.g.by_lhs[lhs].push(self.g.prods.len());
        self.g.prods.push((lhs, rhs));
    }

    fn peek(&self) -> Option<char> {
        self.s.get(self.i).copied()
    }

    fn space(&mut self, newlines: bool) {
        while let Some(c) = self.peek() {
            if c == '#' {
                while self.peek().is_some_and(|c| c != '\n') {
                    self.i += 1;
                }
            } else if c == ' ' || c == '\t' || c == '\r' || (newlines && c == '\n') {
                self.i += 1;
            } else {
                break;
            }
        }
    }

    fn word(&mut self) -> String {
        let st = self.i;
        while self.peek().is_some_and(|c| c.is_ascii_alphanumeric() || c == '-') {
            self.i += 1;
        }
        self.s[st..self.i].iter().collect()
    }

    fn escaped(&mut self) -> char {
        let c = self.s[self.i];
        self.i += 1;
        if c != '\\' {
            return c;
        }
        let e = self.s[self.i];
        self.i += 1;
        match e {
            'n' => '\n',
            'r' => '\r',
            't' => '\t',
            'x' => {
                let h: String = self.s[self.i..self.i + 2].iter().collect();
                self.i += 2;
                char::from_u32(u32::from_str_radix(&h, 16).unwrap()).unwrap()
            }
            other => other,
        }
    }

    fn set(&mut self, set: CharSet) -> Sym {
        self.g.sets.push(set);
        Sym::T(self.g.sets.len() - 1)
    }

    /// Alternatives up to `)` (nested) or the end of the line; returns a
    /// nonterminal deriving them.
    fn alternates(&mut self, lhs: usize, nested: bool) {
        loop {
            let seq = self.sequence(nested);
            self.add(lhs, seq);
            self.space(nested);
            if self.peek() == Some('|') {
                self.i += 1;
                self.space(true);
                continue;
            }
            return;
        }
    }

    fn sequence(&mut self, nested: bool) -> Vec<Sym> {
        let mut seq = Vec::new();
        loop {
            self.space(nested);
            let Some(c) = self.peek() else { break };
            let mut item: Vec<Sym> = match c {
                '"' => {
                    self.i += 1;
                    let mut v = Vec::new();
                    while self.peek() != Some('"') {
                        let ch = self.escaped();
                        v.push(self.set(CharSet { ranges: vec![(ch, ch)], negated: false }));
                    }
                    self.i += 1;
                    v
                }
                '[' => {
                    self.i += 1;
                    let negated = self.peek() == Some('^');
                    if negated {
                        self.i += 1;
                    }
                    let mut ranges = Vec::new();
                    while self.peek() != Some(']') {
                        let a = self.escaped();
                        if self.peek() == Some('-') && self.s.get(self.i + 1) != Some(&']') {
                            self.i += 1;
                            let b = self.escaped();
                            ranges.push((a, b));
                        } else {
                            ranges.push((a, a));
                        }
                    }
                    self.i += 1;
                    vec![self.set(CharSet { ranges, negated })]
                }
                '(' => {
                    self.i += 1;
                    self.space(true);
                    let n = self.fresh_nt();
                    self.alternates(n, true);
                    self.space(true);
                    assert_eq!(self.peek(), Some(')'), "expected `)` at {}", self.i);
                    self.i += 1;
                    vec![Sym::N(n)]
                }
                c if c.is_ascii_alphanumeric() || c == '-' => {
                    // A reference, unless it starts the next rule.
                    let save = self.i;
                    let w = self.word();
                    self.space(false);
                    if self.s[self.i..].starts_with(&[':', ':', '=']) {
                        self.i = save;
                        break;
                    }
                    self.i = save;
                    let w2 = self.word();
                    debug_assert_eq!(w, w2);
                    vec![Sym::N(self.nt(&w))]
                }
                _ => break,
            };
            // Postfix operators.
            if let Some(op @ ('*' | '+' | '?')) = self.peek() {
                self.i += 1;
                let inner = self.fresh_nt();
                self.add(inner, item.clone());
                let n = self.fresh_nt();
                match op {
                    '*' => {
                        self.add(n, vec![]);
                        self.add(n, vec![Sym::N(n), Sym::N(inner)]);
                    }
                    '+' => {
                        self.add(n, vec![Sym::N(inner)]);
                        self.add(n, vec![Sym::N(n), Sym::N(inner)]);
                    }
                    _ => {
                        self.add(n, vec![]);
                        self.add(n, vec![Sym::N(inner)]);
                    }
                }
                item = vec![Sym::N(n)];
            }
            seq.extend(item);
        }
        seq
    }
}

fn read_gbnf(text: &str) -> Grammar {
    let chars: Vec<char> = text.chars().collect();
    let mut r = Reader {
        s: &chars,
        i: 0,
        g: Grammar { names: Vec::new(), prods: Vec::new(), by_lhs: Vec::new(), sets: Vec::new(), nullable: Vec::new(), defined: Vec::new() },
        ids: HashMap::new(),
        fresh: 0,
    };
    loop {
        r.space(true);
        if r.peek().is_none() {
            break;
        }
        let name = r.word();
        assert!(!name.is_empty(), "expected a rule name at {}", r.i);
        r.space(false);
        assert!(r.s[r.i..].starts_with(&[':', ':', '=']), "expected `::=` after {name}");
        r.i += 3;
        r.space(true);
        let n = r.nt(&name);
        assert!(!r.g.defined[n], "rule {name} defined twice");
        r.g.defined[n] = true;
        r.alternates(n, false);
    }
    let mut g = r.g;
    // Nullable nonterminals, by fixpoint.
    g.nullable = vec![false; g.names.len()];
    loop {
        let mut changed = false;
        for (lhs, rhs) in &g.prods {
            if !g.nullable[*lhs] && rhs.iter().all(|s| matches!(s, Sym::N(n) if g.nullable[*n])) {
                g.nullable[*lhs] = true;
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    g
}

// ---------------------------------------------------------------------------
// An Earley recognizer
// ---------------------------------------------------------------------------

/// Does `start` derive `input`? Returns the length of the longest prefix
/// that some parse reaches, for error messages, when it doesn't.
fn recognize(g: &Grammar, start: usize, input: &str) -> Result<(), usize> {
    let input: Vec<char> = input.chars().collect();
    let n = input.len();
    // An item is (production, dot, origin), packed.
    let pack = |p: usize, d: usize, o: usize| ((p as u64) << 44) | ((d as u64) << 32) | o as u64;
    let unpack = |x: u64| ((x >> 44) as usize, ((x >> 32) & 0xfff) as usize, (x & 0xffff_ffff) as usize);
    let mut chart: Vec<Vec<u64>> = vec![Vec::new(); n + 1];
    let mut seen: Vec<HashSet<u64>> = vec![HashSet::new(); n + 1];
    // Items at each position waiting for a nonterminal.
    let mut waiting: Vec<HashMap<usize, Vec<u64>>> = vec![HashMap::new(); n + 1];
    let mut furthest = 0;

    fn add(chart: &mut [Vec<u64>], seen: &mut [HashSet<u64>], i: usize, item: u64) {
        if seen[i].insert(item) {
            chart[i].push(item);
        }
    }

    for &p in &g.by_lhs[start] {
        add(&mut chart, &mut seen, 0, pack(p, 0, 0));
    }
    for i in 0..=n {
        let mut j = 0;
        let mut predicted: HashSet<usize> = HashSet::new();
        while j < chart[i].len() {
            let item = chart[i][j];
            j += 1;
            let (p, d, o) = unpack(item);
            let rhs = &g.prods[p].1;
            if d < rhs.len() {
                match rhs[d] {
                    Sym::N(b) => {
                        waiting[i].entry(b).or_default().push(item);
                        if predicted.insert(b) {
                            for &q in &g.by_lhs[b] {
                                add(&mut chart, &mut seen, i, pack(q, 0, i));
                            }
                        }
                        if g.nullable[b] {
                            add(&mut chart, &mut seen, i, pack(p, d + 1, o));
                        }
                    }
                    Sym::T(t) => {
                        if i < n && g.sets[t].matches(input[i]) {
                            add(&mut chart, &mut seen, i + 1, pack(p, d + 1, o));
                            furthest = furthest.max(i + 1);
                        }
                    }
                }
            } else {
                let lhs = g.prods[p].0;
                let mut k = 0;
                while let Some(w) = waiting[o].get(&lhs).and_then(|v| v.get(k)).copied() {
                    k += 1;
                    let (wp, wd, wo) = unpack(w);
                    add(&mut chart, &mut seen, i, pack(wp, wd + 1, wo));
                }
            }
        }
        // Free memory of positions no item can complete into any more is
        // not attempted: inputs here are small.
    }
    let accepted = chart[n].iter().any(|&x| {
        let (p, d, o) = unpack(x);
        o == 0 && g.prods[p].0 == start && d == g.prods[p].1.len()
    });
    if accepted {
        Ok(())
    } else {
        Err(furthest)
    }
}

fn gbnf() -> (Grammar, usize) {
    let text = std::fs::read_to_string(root().join("grammar/glass.gbnf")).unwrap();
    let g = read_gbnf(&text);
    let undefined: Vec<_> = g.names.iter().zip(&g.defined).filter(|(_, d)| !**d).map(|(n, _)| n.clone()).collect();
    assert!(undefined.is_empty(), "GBNF rules used but not defined: {undefined:?}");
    let start = g.names.iter().position(|n| n == "root").expect("no root rule");
    (g, start)
}

fn context(text: &str, at: usize) -> String {
    let before: String = text.chars().take(at).collect();
    let line = before.matches('\n').count() + 1;
    let col = before.rsplit('\n').next().unwrap().chars().count() + 1;
    let line_text = text.lines().nth(line - 1).unwrap_or("");
    format!("line {line}, col {col}: {line_text}")
}

/// Corpus files the parser accepts as whole files: the examples, and the
/// documentation blocks that contain only items.
fn corpus() -> Vec<(String, String)> {
    let root = root();
    let mut out = Vec::new();
    let mut gls: Vec<PathBuf> = std::fs::read_dir(root.join("examples")).unwrap().flatten().map(|e| e.path()).collect();
    gls.sort();
    for p in gls.into_iter().filter(|p| p.extension().is_some_and(|e| e == "gls")) {
        out.push((p.display().to_string(), std::fs::read_to_string(&p).unwrap()));
    }
    let mut md = vec![root.join("PROMPT.md")];
    fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
        let mut v: Vec<PathBuf> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).collect();
        v.sort();
        for p in v {
            if p.is_dir() {
                walk(&p, out);
            } else if p.extension().is_some_and(|e| e == "md") {
                out.push(p);
            }
        }
    }
    walk(&root.join("docs"), &mut md);
    for f in md.iter().filter(|p| p.exists()) {
        let text = std::fs::read_to_string(f).unwrap();
        for b in glass_syntax::doc_blocks::extract(&text) {
            if b.is_outline() {
                continue;
            }
            let file = SourceFile::new("block.gls", b.code.clone());
            if glass_syntax::parse_file(&file).1.is_empty() {
                out.push((format!("{}:{}", f.display(), b.line), b.code));
            }
        }
    }
    out
}

#[test]
fn gbnf_accepts_the_corpus() {
    let (g, start) = gbnf();
    let corpus = corpus();
    assert!(corpus.len() > 20, "corpus too small: {}", corpus.len());
    let mut failures = Vec::new();
    for (name, text) in &corpus {
        if let Err(at) = recognize(&g, start, text) {
            failures.push(format!("{name}: rejected at {}", context(text, at)));
        }
    }
    assert!(failures.is_empty(), "{} of {} rejected:\n{}", failures.len(), corpus.len(), failures.join("\n"));
}

#[test]
fn gbnf_and_parser_agree_on_small_programs() {
    let (g, start) = gbnf();
    let wrap = |body: &str| format!("fn f() {{\n{body}\n}}\n");
    // (body, valid)
    let cases: &[(&str, bool)] = &[
        ("    let x = 1", true),
        ("    let x =\n        1", true),
        ("    let x\n        = 1", false),
        ("    let t = a +\n        b", true),
        ("    let t = a\n        + b", true),
        ("    let t = a\n    - b", false),
        ("    a\n    -b", false),
        ("    -b", true),
        ("    a; -b", true),
        ("    xs\n        .map(fn(x) => x)\n        .len()", true),
        ("    xs.\n        len()", false),
        ("    if a {\n        1\n    }\n    else {\n        2\n    }", true),
        ("    if a\n    {\n        1\n    }", false),
        ("    if p == Point { x: 1 } {\n    }", false),
        ("    if p == (Point { x: 1 }) {\n    }", true),
        ("    let p = Point { x: 1, y: 2 }", true),
        ("    a < b < c", false),
        ("    a < b && b < c", true),
        ("    match x {\n        0 => {\n            a\n        }\n        _ => b\n    }", true),
        ("    match x {\n        0 => a\n        _ => b\n    }", false),
        ("    match x {\n        0 => a,\n        _ => b,\n    }", true),
        ("    match x {\n        0 => a = 1,\n        1 => a.b[i] += 2,\n        _ => {}\n    }", true),
        ("    match x {\n        0 => a =\n            1,\n    }", true),
        ("    match x {\n        0 => a = 1\n        _ => b\n    }", false),
        ("    match x {\n        0 => a\n            = 1,\n    }", false),
        ("    match x {\n        0 => f() = 1,\n    }", false),
        ("    f(\n        a,\n        b,\n    )", true),
        ("    f\n    (a)", true),
        ("    x = 1; y = 2;", true),
        ("    f() = 1", false),
        ("    xs[0].name = \"a\"", true),
        ("    let s = \"a ${b} c $ d\"", true),
        ("    let s = r\"\\d+\"", true),
        ("    let c = '\\u{41}'", true),
        ("    let n = 0xFF + 1_000 + 1.5e3", true),
        ("    let n = !\n        x", false),
        ("    return\n    x", true),
        ("    for (k, v) in m {\n        print(k)\n    }", true),
        ("    for x\n        in xs {\n    }", false),
    ];
    let mut wrong = Vec::new();
    for (body, valid) in cases {
        let src = wrap(body);
        let parser_ok = glass_syntax::parse_file(&SourceFile::new("t.gls", src.clone())).1.is_empty();
        let gbnf_ok = recognize(&g, start, &src).is_ok();
        if parser_ok != *valid || gbnf_ok != *valid {
            wrong.push(format!("expected valid={valid}, parser={parser_ok}, gbnf={gbnf_ok}:\n{src}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
