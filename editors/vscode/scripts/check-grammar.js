#!/usr/bin/env node
// Checks the extension's static files and the TextMate grammar.
//
//   node scripts/check-grammar.js            (or: npm run check-grammar)
//
// 1. Every JSON file parses, and package.json points at files that exist.
// 2. The language-configuration regexes compile (VS Code compiles them as JS).
// 3. Every regex in the TextMate grammars (match, begin, end, while) compiles
//    with Oniguruma, the engine VS Code uses, and runs over every line of every
//    Glass snippet in docs/ and the tree-sitter corpus without throwing.
// 4. If vscode-textmate and vscode-oniguruma are installed (devDependencies),
//    every snippet is tokenized: no exceptions, every snippet ends back in the
//    grammar's initial state (no string or block left open), and a set of
//    spot checks gets the expected scopes.
//
// Without the two packages, step 3 falls back to JavaScript RegExp (best
// effort: Oniguruma-only syntax is reported as "unchecked") and step 4 is
// skipped. Exit status 1 on any failure.

"use strict";

const fs = require("fs");
const path = require("path");

const EXT = path.resolve(__dirname, "..");
const REPO = path.resolve(EXT, "..", "..");
const GRAMMAR = path.join(EXT, "syntaxes", "glass.tmLanguage.json");
const MD_GRAMMAR = path.join(EXT, "syntaxes", "glass.markdown.tmLanguage.json");

let failures = 0;
const fail = (msg) => {
  failures++;
  console.error(`FAIL ${msg}`);
};

// ---------------------------------------------------------------------------
// 1. JSON
// ---------------------------------------------------------------------------

function readJson(rel) {
  const file = path.join(EXT, rel);
  try {
    return JSON.parse(fs.readFileSync(file, "utf8"));
  } catch (e) {
    fail(`${rel}: ${e.message}`);
    return null;
  }
}

const pkg = readJson("package.json");
const langConfig = readJson("language-configuration.json");
const snippets = readJson("snippets/glass.json");
const grammarJson = readJson("syntaxes/glass.tmLanguage.json");
const mdGrammarJson = readJson("syntaxes/glass.markdown.tmLanguage.json");
readJson("tsconfig.json");

if (pkg) {
  const c = pkg.contributes || {};
  const referenced = [
    pkg.main && pkg.main.replace(/^\.\//, "").replace(/^out\//, "src/").replace(/\.js$/, ".ts"),
    ...(c.languages || []).map((l) => l.configuration),
    ...(c.grammars || []).map((g) => g.path),
    ...(c.snippets || []).map((s) => s.path),
  ].filter(Boolean);
  for (const rel of referenced) {
    if (!fs.existsSync(path.join(EXT, rel))) fail(`package.json references a missing file: ${rel}`);
  }
  const lang = (c.languages || []).find((l) => l.id === "glass");
  if (!lang || !(lang.extensions || []).includes(".gls")) fail("package.json: language `glass` with extension .gls");
  const props = (c.configuration && c.configuration.properties) || {};
  for (const key of ["glass.serverPath", "glass.inlayHints.types", "glass.inlayHints.lambdaParameterTypes"]) {
    if (!props[key]) fail(`package.json: missing setting ${key}`);
  }
}

if (snippets) {
  for (const [name, s] of Object.entries(snippets)) {
    if (!s.prefix || !Array.isArray(s.body)) fail(`snippet "${name}" needs a prefix and a body`);
  }
  const prefixes = Object.values(snippets).map((s) => s.prefix);
  for (const required of ["fn", "struct", "enum", "match", "test", "scope"]) {
    if (!prefixes.includes(required)) fail(`snippets: no snippet with prefix "${required}"`);
  }
}

// ---------------------------------------------------------------------------
// 2. language-configuration.json regexes (JavaScript)
// ---------------------------------------------------------------------------

if (langConfig) {
  const sources = [];
  if (langConfig.wordPattern) sources.push(["wordPattern", langConfig.wordPattern]);
  for (const [k, v] of Object.entries(langConfig.indentationRules || {})) sources.push([`indentationRules.${k}`, v]);
  for (const [k, v] of Object.entries((langConfig.folding || {}).markers || {})) sources.push([`folding.${k}`, v]);
  (langConfig.onEnterRules || []).forEach((r, i) => {
    for (const k of ["beforeText", "afterText", "previousLineText"]) {
      if (r[k]) sources.push([`onEnterRules[${i}].${k}`, typeof r[k] === "string" ? r[k] : r[k].pattern]);
    }
  });
  for (const [where, src] of sources) {
    try {
      new RegExp(src);
    } catch (e) {
      fail(`language-configuration.json ${where}: ${e.message}`);
    }
  }
  // The `///` continuation rule must fire on a doc line with text and not on an empty one.
  const rule = (langConfig.onEnterRules || []).find((r) => (r.action || {}).appendText === "/// ");
  if (!rule) fail("language-configuration.json: no onEnter rule continuing `///` comments");
  else {
    const re = new RegExp(rule.beforeText);
    if (!re.test("    /// Returns the sum.")) fail("onEnter `///` rule doesn't match a doc line");
    if (re.test("    // ordinary")) fail("onEnter `///` rule matches an ordinary comment");
  }
}

// ---------------------------------------------------------------------------
// Snippets to run the grammar over
// ---------------------------------------------------------------------------

function walkFiles(dir, pred, out = []) {
  if (!fs.existsSync(dir)) return out;
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    const p = path.join(dir, entry.name);
    if (entry.isDirectory()) walkFiles(p, pred, out);
    else if (pred(p)) out.push(p);
  }
  return out;
}

function docSnippets() {
  const out = [];
  const files = walkFiles(path.join(REPO, "docs"), (p) => p.endsWith(".md"));
  const prompt = path.join(REPO, "PROMPT.md");
  if (fs.existsSync(prompt)) files.push(prompt);
  for (const file of files.sort()) {
    const lines = fs.readFileSync(file, "utf8").split("\n");
    for (let i = 0; i < lines.length; i++) {
      const m = /^(\s*)(`{3,})\s*(glass(?:-outline)?)\s*$/.exec(lines[i]);
      if (!m) continue;
      const indent = m[1].length;
      const body = [];
      const start = i + 2;
      for (i++; i < lines.length && lines[i].trim() !== m[2]; i++) body.push(lines[i].slice(Math.min(indent, lines[i].search(/\S|$/))));
      out.push({ label: `${path.relative(REPO, file)}:${start}`, text: body.join("\n") });
    }
  }
  const corpus = path.join(REPO, "editors", "tree-sitter-glass", "test", "corpus");
  for (const file of walkFiles(corpus, (p) => p.endsWith(".txt")).sort()) {
    const parts = fs.readFileSync(file, "utf8").split(/^={80}\n(.*)\n={80}\n/m);
    for (let k = 1; k + 1 < parts.length; k += 2) {
      const code = parts[k + 1].split(/^-{80}$/m)[0].replace(/^\n+|\n+$/g, "");
      out.push({ label: `${path.relative(REPO, file)}: ${parts[k]}`, text: code });
    }
  }
  return out;
}

// ---------------------------------------------------------------------------
// 3. Grammar regexes
// ---------------------------------------------------------------------------

function collectRegexes(node, where, out) {
  if (Array.isArray(node)) {
    node.forEach((n, i) => collectRegexes(n, `${where}[${i}]`, out));
    return out;
  }
  if (!node || typeof node !== "object") return out;
  for (const key of ["match", "begin", "end", "while"]) {
    if (typeof node[key] === "string") out.push({ where: `${where}.${key}`, key, source: node[key] });
  }
  for (const [k, v] of Object.entries(node)) {
    if (v && typeof v === "object") collectRegexes(v, `${where}.${k}`, out);
  }
  return out;
}

// End and while patterns may refer to begin captures (\1); vscode-textmate
// substitutes the captured text before compiling. Do the same with a stand-in.
function standalone(re) {
  if (re.key === "end" || re.key === "while") return re.source.replace(/(?<!\\)\\([1-9])/g, "x");
  return re.source;
}

function loadOniguruma() {
  try {
    const onig = require("vscode-oniguruma");
    const wasm = fs.readFileSync(path.join(path.dirname(require.resolve("vscode-oniguruma")), "onig.wasm"));
    return onig.loadWASM(wasm.buffer.slice(wasm.byteOffset, wasm.byteOffset + wasm.byteLength)).then(() => onig);
  } catch {
    return Promise.resolve(null);
  }
}

function checkRegexes(onig, regexes, samples) {
  let unchecked = 0;
  const lines = samples.flatMap((s) => s.text.split("\n"));
  for (const re of regexes) {
    const src = standalone(re);
    if (onig) {
      let scanner;
      try {
        scanner = new onig.OnigScanner([src]);
      } catch (e) {
        fail(`${re.where}: Oniguruma can't compile /${re.source}/: ${e.message || e}`);
        continue;
      }
      try {
        for (const line of lines) {
          const str = new onig.OnigString(line + "\n");
          let pos = 0;
          for (let guard = 0; guard <= line.length + 1; guard++) {
            const m = scanner.findNextMatchSync(str, pos);
            if (!m) break;
            pos = Math.max(m.captureIndices[0].end, pos + 1);
            if (pos > line.length) break;
          }
          str.dispose();
        }
      } catch (e) {
        fail(`${re.where}: threw while scanning: ${e.message || e}`);
      }
      scanner.dispose();
    } else {
      let js;
      try {
        js = new RegExp(src.replace(/\\G/g, "").replace(/\\A/g, "^").replace(/\\z/g, "$"), "g");
      } catch {
        unchecked++;
        continue;
      }
      for (const line of lines) {
        js.lastIndex = 0;
        while (js.exec(line)) if (js.lastIndex === 0 || js.lastIndex > line.length) break;
      }
    }
  }
  return unchecked;
}

// ---------------------------------------------------------------------------
// 4. Tokenizing
// ---------------------------------------------------------------------------

const SPOT_CHECKS = [
  // [code, token text, expected scope (substring), occurrence (default 1)]
  ["fn main() uses io, fs {", "main", "entity.name.function.glass"],
  ["fn main() uses io, fs {", "io", "support.constant.effect.glass"],
  ["fn main() uses io, fs {", "fs", "support.constant.effect.glass"],
  ["fn f() uses io, nett {", "nett", "invalid.illegal.unknown-effect.glass"],
  ["    on_save: fn(String) -> () uses io, count: Int,", "io", "support.constant.effect.glass"],
  ["    on_save: fn(String) -> () uses io, count: Int,", "count", "variable.other.member.glass"],
  ["fn first[T: Hash](xs: List[T]) -> Option[T] {", "xs", "variable.parameter.glass"],
  ["fn first[T: Hash](xs: List[T]) -> Option[T] {", "Hash", "support.type.builtin.glass"],
  ["pub fn translate(var self, dx: Float) {", "self", "variable.language.self.glass"],
  ["let f = fn(x, y) => x + y", "y", "variable.parameter.glass"],
  ["/// Returns `limit` words.", "`limit`", "markup.inline.raw.string.glass"],
  ["// ordinary", " ordinary", "comment.line.double-slash.glass"],
  ['let s = "a ${user.name} b"', "user", "meta.embedded.line.glass"],
  ['let s = "a ${user.name} b"', "${", "punctuation.definition.template-expression.begin.glass"],
  ['let s = "${ if a { 1 } else { 2 } } done"', " done", "string.quoted.double.glass"],
  ['let u = "https://example.com/${x}"', "https://example.com/", "string.quoted.double.glass"],
  ['let e = "tab\\t and \\q"', "\\t", "constant.character.escape.glass"],
  ['let e = "tab\\t and \\q"', "\\q", "invalid.illegal.escape.glass"],
  ['let p = r"\\d+"', "\\d+", "string.quoted.raw.glass"],
  ["let c = '\\n'", "\\n", "constant.character.escape.glass"],
  ["let n = pair.0.1", "1", "variable.other.member.glass"],
  ["let r = 0..10", "10", "constant.numeric.decimal.glass"],
  ["let r = 0..10", "..", "keyword.operator.range.glass"],
  ["let f = 7.9.to_int()", "7.9", "constant.numeric.float.glass"],
  ["let f = 7.9.to_int()", "to_int", "entity.name.function.member.glass"],
  ["let h = 0xFF + 0b1010 + 0o17", "0o17", "constant.numeric.octal.glass"],
  ["let text = fs.read_text(path)?", "read_text", "entity.name.function.call.effectful.glass"],
  ["let text = fs.read_text(path)?", "fs", "entity.name.namespace.glass"],
  ['    print("hi")', "print", "entity.name.function.call.effectful.glass"],
  ["let t = time.now()", "now", "entity.name.function.call.effectful.glass"],
  ["let v = json.decode(text)", "decode", "entity.name.function.member.glass"],
  ["let c = Shape.Circle(radius: 1.0)", "Circle", "entity.name.type.glass"],
  ["let c = Shape.Circle(radius: 1.0)", "radius", "variable.other.member.glass"],
  ["const MAX_RETRIES: Int = 3", "MAX_RETRIES", "variable.other.constant.glass"],
  ["let x = Int.MAX", "MAX", "constant.other.glass"],
  ["let x = Some(1)", "Some", "support.constant.prelude.glass"],
  ["    created_at: String as \"createdAt\",", "as", "keyword.other.as.glass"],
  ['test "adds" for a: Int in 0..10 requires a > 0 {', "test", "storage.type.test.glass"],
  ['test "adds" for a: Int in 0..10 requires a > 0 {', "requires", "keyword.other.contract.glass"],
  ["use std.json.{decode as decode_json, Value}", "json", "entity.name.namespace.glass"],
  ["use std.json.{decode as decode_json, Value}", "as", "keyword.other.as.glass"],
  ["    let t = spawn fetch(url)", "spawn", "keyword.control.concurrency.glass"],
  ["x += 1", "+=", "keyword.operator.assignment.compound.glass"],
  ['let html = """\n    <li>${user}</li> "q"\n    """', "user", "meta.embedded.line.glass"],
  ['let html = """\n    <li>${user}</li> "q"\n    """', '</li> "q"', "string.quoted.triple.glass"],
];

async function tokenize(onig, samples) {
  let vsctm;
  try {
    vsctm = require("vscode-textmate");
  } catch {
    return false;
  }
  const registry = new vsctm.Registry({
    onigLib: Promise.resolve({
      createOnigScanner: (patterns) => new onig.OnigScanner(patterns),
      createOnigString: (s) => new onig.OnigString(s),
    }),
    loadGrammar: async (scopeName) => {
      if (scopeName === "source.glass") return vsctm.parseRawGrammar(fs.readFileSync(GRAMMAR, "utf8"), GRAMMAR);
      return null;
    },
  });
  const grammar = await registry.loadGrammar("source.glass");

  const run = (text) => {
    let stack = vsctm.INITIAL;
    const tokens = [];
    for (const line of text.split("\n")) {
      const r = grammar.tokenizeLine(line, stack);
      for (const t of r.tokens) tokens.push({ text: (line + "\n").slice(t.startIndex, t.endIndex), scopes: t.scopes });
      stack = r.ruleStack;
    }
    return { tokens, stack };
  };

  const started = Date.now();
  let lines = 0;
  for (const s of samples) {
    try {
      const { stack } = run(s.text);
      lines += s.text.split("\n").length;
      if (stack.depth !== vsctm.INITIAL.depth && !stack.equals(vsctm.INITIAL)) {
        fail(`${s.label}: tokenizing ends inside ${stack.depth - 1} unclosed rule(s) (an unterminated string or block?)`);
      }
    } catch (e) {
      fail(`${s.label}: tokenizer threw: ${e.message || e}`);
    }
  }
  const ms = Date.now() - started;

  let spotFailures = 0;
  for (const [code, text, scope, occurrence = 1] of SPOT_CHECKS) {
    const { tokens } = run(code);
    const matches = tokens.filter((t) => t.text === text || t.text.trimEnd() === text.trimEnd());
    const token = matches[occurrence - 1];
    if (!token) {
      spotFailures++;
      fail(`spot check: no token ${JSON.stringify(text)} in ${JSON.stringify(code)}; tokens: ${tokens.map((t) => JSON.stringify(t.text)).join(" ")}`);
    } else if (!token.scopes.some((s) => s.startsWith(scope))) {
      spotFailures++;
      fail(`spot check: ${JSON.stringify(text)} in ${JSON.stringify(code)} has scopes ${token.scopes.join(" ")}, expected ${scope}`);
    }
  }
  console.log(`tokenized ${samples.length} snippets (${lines} lines) in ${ms} ms; ` +
    `${SPOT_CHECKS.length - spotFailures}/${SPOT_CHECKS.length} spot checks pass`);
  return true;
}

// ---------------------------------------------------------------------------

(async () => {
  const samples = docSnippets();
  const regexes = [
    ...(grammarJson ? collectRegexes(grammarJson, "glass.tmLanguage.json", []) : []),
    ...(mdGrammarJson ? collectRegexes(mdGrammarJson, "glass.markdown.tmLanguage.json", []) : []),
  ];
  const onig = await loadOniguruma();
  const unchecked = checkRegexes(onig, regexes, samples);
  console.log(`checked ${regexes.length - unchecked} of ${regexes.length} grammar regexes with ` +
    `${onig ? "Oniguruma" : "JavaScript RegExp (install devDependencies for the real engine)"} ` +
    `over ${samples.length} snippets`);
  if (onig) {
    if (!(await tokenize(onig, samples))) console.log("vscode-textmate not installed: tokenizing skipped");
  } else {
    console.log("vscode-oniguruma not installed: tokenizing skipped");
  }
  if (failures) {
    console.error(`${failures} failure(s)`);
    process.exit(1);
  }
  console.log("ok");
})();
