#!/usr/bin/env python3
"""Heuristic checks for Glass benchmark code while `glass check` isn't available.

Usage: glass_lint.py FILE.gls [...] [--with OTHER.gls ...]

Catches the rules a parser can't: unused imports and bindings (E0115, E0504),
`var` never mutated (E0505), same-typed positional arguments (E0207) for the
stdlib and for functions and variants declared in the given files, missing
`///` on `pub` items (W0104), `.unwrap()`, `to_string`, likely mistaken
interpolation and lines starting with `-`. It is a text scanner, not a
checker: it has false negatives, and a few false positives are possible.
Used by `bench/ai/run --validate`.
"""

import re
import sys
from pathlib import Path

IDENT = r"[A-Za-z_][A-Za-z0-9_]*"
KEYWORDS = set("fn let var const if else match for in while break continue return struct enum impl pub use as "
               "test requires ensures uses scope spawn self true false".split())


# ---------------------------------------------------------------------------
# Masking strings and comments
# ---------------------------------------------------------------------------


def mask(src):
    """Returns src with comments and string *text* blanked (newlines kept).

    Code inside `${...}` interpolations is kept, so names used there count.
    """
    out = list(src)
    i, n = 0, len(src)

    def blank(a, b):
        for k in range(a, b):
            if out[k] != "\n":
                out[k] = " "

    def skip_string(i, triple, raw):
        # i points just after the opening quote(s); returns index after the closing quote(s)
        start = i
        while i < n:
            c = src[i]
            if triple and src.startswith('"""', i):
                blank(start, i)
                return i + 3
            if not triple and c == '"':
                blank(start, i)
                return i + 1
            if not triple and c == "\n":
                blank(start, i)
                return i
            if not raw and c == "\\":
                i += 2
                continue
            if not raw and src.startswith("${", i):
                blank(start, i + 2)
                i = skip_code(i + 2, "}")
                blank(i - 1, i)
                start = i
                continue
            i += 1
        blank(start, n)
        return n

    def skip_code(i, closer):
        depth = 0
        while i < n:
            c = src[i]
            if src.startswith("//", i):
                j = src.find("\n", i)
                j = n if j < 0 else j
                blank(i, j)
                i = j
                continue
            if src.startswith('"""', i):
                i = skip_string(i + 3, True, False)
                continue
            if src.startswith('r"', i) and (i == 0 or not (src[i - 1].isalnum() or src[i - 1] == "_")):
                i = skip_string(i + 2, False, True)
                continue
            if c == '"':
                i = skip_string(i + 1, False, False)
                continue
            if c == "'":
                m = re.match(r"'(\\u\{[0-9A-Fa-f]+\}|\\.|[^'\\\n])'", src[i:])
                if m:
                    blank(i + 1, i + len(m.group(0)) - 1)
                    i += len(m.group(0))
                    continue
            if closer and c == "{":
                depth += 1
            elif closer and c == "}":
                if depth == 0:
                    return i + 1
                depth -= 1
            i += 1
        return n

    skip_code(0, None)
    return "".join(out)


def line_of(text, pos):
    return text.count("\n", 0, pos) + 1


def balanced(text, open_pos):
    """Index just after the bracket matching text[open_pos]."""
    pairs = {"(": ")", "[": "]", "{": "}"}
    stack = []
    for i in range(open_pos, len(text)):
        c = text[i]
        if c in pairs:
            stack.append(pairs[c])
        elif c in ")]}":
            if not stack or stack.pop() != c:
                return i + 1
            if not stack:
                return i + 1
    return len(text)


def split_top(text):
    parts, depth, cur = [], 0, []
    for c in text:
        if c in "([{":
            depth += 1
        elif c in ")]}":
            depth -= 1
        if c == "," and depth == 0:
            parts.append("".join(cur))
            cur = []
        else:
            cur.append(c)
    if "".join(cur).strip():
        parts.append("".join(cur))
    return [p.strip() for p in parts if p.strip()]


# ---------------------------------------------------------------------------
# Signatures
# ---------------------------------------------------------------------------

# A name not read as a field (`.name`); a range bound (`1..name`) is still a use.
NOT_FIELD = r"(?<!\w)(?:(?<=\.\.)|(?<!\.))"

G = "<generic>"
FN = "<fn>"


def norm_type(t, generics):
    t = re.sub(r"\s+", "", t.split("=")[0])
    t = re.sub(r"as\"[^\"]*\"$", "", t)
    if t.startswith("fn(") or t.startswith("(fn("):
        return FN
    if t in generics:
        return G
    return t


def P(*pairs):
    return [(n, t) for n, t in pairs]


# Non-receiver parameters of stdlib functions and methods, by name. Several
# entries mean several types share the name; a call is flagged only if every
# candidate with a matching arity flags it.
STD = {
    "slice": [P(("start", "Int"), ("end", "Int"))],
    "replace": [P(("old", "String"), ("new", "String"))],
    "pad_left": [P(("width", "Int"), ("fill", "Char"))],
    "pad_right": [P(("width", "Int"), ("fill", "Char"))],
    "clamp": [P(("low", G), ("high", G))],
    "insert": [P(("at", "Int"), ("value", G)), P(("x", G))],
    "update": [P(("key", G), ("default", G), ("f", FN)), P(("f", FN))],
    "fold": [P(("init", G), ("f", FN))],
    "write_text": [P(("path", "String"), ("text", "String")), P(("text", "String"))],
    "append_text": [P(("path", "String"), ("text", "String"))],
    "write_bytes": [P(("path", "String"), ("data", "Bytes"))],
    "copy": [P(("from", "String"), ("to", "String"))],
    "rename": [P(("from", "String"), ("to", "String"))],
    "get": [P(("url", "String"), ("headers", "Map"), ("timeout_ms", "Int")), P(("i", "Int")), P(("key", G)),
            P(("name", "String"))],
    "post": [P(("url", "String"), ("body", "String"), ("headers", "Map"), ("timeout_ms", "Int"))],
    "send": [P(("method", "String"), ("url", "String"), ("body", "String"), ("headers", "Map"), ("timeout_ms", "Int"))],
    "decode": [P(("text", "String"), ("tag", "String"))],
    "encode": [P(("value", G), ("tag", "String")), P(("rows", G))],
    "encode_pretty": [P(("value", G), ("tag", "String"))],
    "replace_all": [P(("text", "String"), ("with", "String"))],
    "int": [P(("min", "Int"), ("max", "Int"))],
    "serve": [P(("port", "Int"), ("handler", FN))],
    "connect": [P(("host", "String"), ("port", "Int"), ("timeout_ms", "Int"))],
    "run": [P(("program", "String"), ("args", "List"))],
    "par_map": [P(("f", FN), ("max_tasks", "Int"))],
}


def parse_params(text, generics):
    params = []
    for p in split_top(text):
        p = p.strip()
        if p in ("self", "var self"):
            continue
        m = re.match(rf"({IDENT})\s*:\s*(.+)$", p, re.S)
        if m:
            params.append((m.group(1), norm_type(m.group(2), generics)))
    return params


def collect_sigs(masked):
    """User functions, methods and variant constructors declared in a file."""
    funcs, methods, variants = {}, {}, {}
    impl_ranges = []
    for m in re.finditer(rf"\bimpl\s+({IDENT})[^{{]*\{{", masked):
        impl_ranges.append((m.end() - 1, balanced(masked, m.end() - 1)))
    for m in re.finditer(rf"\bfn\s+({IDENT})\s*(\[[^\]]*\])?\s*\(", masked):
        name = m.group(1)
        generics = set(re.findall(rf"({IDENT})\s*(?::[^,\]]*)?", (m.group(2) or "[]")[1:-1]))
        open_pos = m.end() - 1
        params = parse_params(masked[open_pos + 1:balanced(masked, open_pos) - 1], generics)
        inside_impl = any(a < m.start() < b for a, b in impl_ranges)
        (methods if inside_impl else funcs).setdefault(name, []).append(params)
    for m in re.finditer(rf"\benum\s+({IDENT})\s*(\[[^\]]*\])?\s*\{{", masked):
        ename = m.group(1)
        generics = set(re.findall(IDENT, (m.group(2) or "[]")[1:-1]))
        body = masked[m.end():balanced(masked, m.end() - 1) - 1]
        for vm in re.finditer(rf"({IDENT})\s*\(", body):
            vopen = vm.end() - 1
            params = parse_params(body[vopen + 1:balanced(body, vopen) - 1], generics)
            variants[f"{ename}.{vm.group(1)}"] = [params]
    return funcs, methods, variants


def call_violation(args, params):
    """Names of same-typed params passed positionally, or None if the call is fine."""
    positional = [a for a in args if not re.match(rf"^{IDENT}\s*:(?!:)", a)]
    named = {re.match(rf"^({IDENT})\s*:", a).group(1) for a in args if re.match(rf"^{IDENT}\s*:(?!:)", a)}
    if len(positional) + len(named) > len(params):
        return "arity"
    passed = []
    pi = 0
    for _ in positional:
        while pi < len(params) and params[pi][0] in named:
            pi += 1
        if pi < len(params):
            passed.append((params[pi], True))
            pi += 1
    for p in params:
        if p[0] in named:
            passed.append((p, False))
    non_fn = [(p, pos) for p, pos in passed if p[1] != FN]
    bad = []
    for (p, pos) in non_fn:
        others = [q for q, _ in non_fn if q is not p and (q[1] == p[1] or q[1] == G or p[1] == G)]
        if others and pos:
            bad.append(p[0])
    return bad or None


# ---------------------------------------------------------------------------
# Checks
# ---------------------------------------------------------------------------


def lint_text(src, extra_srcs=()):
    masked = mask(src)
    warns = []

    def warn(pos, msg):
        warns.append((line_of(src, pos), msg))

    # Imports
    for m in re.finditer(r"^use\s+([A-Za-z0-9_.]+)(?:\.\{([^}]*)\})?\s*$", masked, re.M):
        path, items = m.group(1), m.group(2)
        rest = masked[:m.start()] + masked[m.end():]
        names = []
        if items is None:
            names = [path.split(".")[-1]]
        else:
            for it in split_top(items):
                parts = it.split(" as ")
                names.append(parts[-1].strip())
        for nm in names:
            if not re.search(rf"\b{re.escape(nm)}\b", rest):
                warn(m.start(), f"unused import `{nm}` (E0115)")

    # Bindings: let/var single names
    for m in re.finditer(rf"\b(let|var)\s+({IDENT})\b", masked):
        name = m.group(2)
        if name.startswith("_"):
            continue
        after = masked[m.end():]
        uses = re.findall(rf"{NOT_FIELD}{re.escape(name)}\b(?!\s*:(?!:))", after)
        if not uses:
            warn(m.start(), f"`{name}` is never used (E0504)")
        if m.group(1) == "var":
            mut = re.search(
                rf"(?<![.\w]){re.escape(name)}\s*(\[|(\.\s*{IDENT}\s*)+(\(|=[^=]|[-+*/%&|^]=|\[)|([-+*/%&|^]|<<|>>)?=(?!=))",
                after,
            )
            if not mut:
                warn(m.start(), f"`var {name}` is never mutated (E0505)")
    # Tuple lets
    for m in re.finditer(r"\blet\s+\(([^)]*)\)\s*=", masked):
        for name in [x.strip() for x in m.group(1).split(",")]:
            if re.fullmatch(IDENT, name) and not name.startswith("_"):
                if not re.search(rf"{NOT_FIELD}{re.escape(name)}\b", masked[m.end():]):
                    warn(m.start(), f"`{name}` is never used (E0504)")

    # for-loop bindings
    for m in re.finditer(r"\bfor\s+(\([^)]*\)|[A-Za-z_]\w*)\s+in\b", masked):
        names = re.findall(IDENT, m.group(1))
        brace = masked.find("{", m.end())
        if brace < 0:
            continue
        body = masked[brace:balanced(masked, brace)]
        if masked[m.start() - 5:m.start()].strip().endswith('"') or "test" in masked[max(0, m.start() - 200):m.start()].split("\n")[-1]:
            # `test "..." for x: T` property inputs: checked below
            pass
        for nm in names:
            if nm.startswith("_") or nm in KEYWORDS:
                continue
            if not re.search(rf"{NOT_FIELD}{re.escape(nm)}\b", body):
                warn(m.start(), f"loop variable `{nm}` is never used (E0504)")

    # Lambda parameters
    for m in re.finditer(r"\bfn\s*\(([^()]*)\)\s*=>", masked):
        names = [re.match(rf"\s*({IDENT})", p).group(1) for p in split_top(m.group(1)) if re.match(rf"\s*{IDENT}", p)]
        j = m.end()
        while j < len(masked) and masked[j] in " \t":
            j += 1
        if j < len(masked) and masked[j] == "{":
            body = masked[j:balanced(masked, j)]
        else:
            depth, k = 0, j
            while k < len(masked):
                c = masked[k]
                if c in "([{":
                    depth += 1
                elif c in ")]}":
                    if depth == 0:
                        break
                    depth -= 1
                elif c == "," and depth == 0:
                    break
                elif c == "\n" and depth == 0 and not masked[k + 1:].lstrip(" \t").startswith("."):
                    break
                k += 1
            body = masked[j:k]
        for nm in names:
            if nm == "_" or nm.startswith("_"):
                continue
            if not re.search(rf"{NOT_FIELD}{re.escape(nm)}\b", body):
                warn(m.start(), f"lambda parameter `{nm}` is never used; name it `_` (E0504)")

    # Docs on pub items
    lines = src.split("\n")
    mlines = masked.split("\n")
    for i, ml in enumerate(mlines):
        if re.match(r"^\s*pub\s+(fn|struct|enum|const)\b", ml):
            j = i - 1
            while j >= 0 and lines[j].strip() == "":
                j -= 1
            if j < 0 or not lines[j].strip().startswith("///"):
                warns.append((i + 1, "`pub` item without a `///` doc comment (W0104)"))
        if re.match(r"^\s*-[^>=]", ml) and not re.match(r"^\s*->", ml):
            # Like the parser: only a statement after another statement in its block. A
            # line after an opening bracket, a comma or an operator isn't a statement start.
            j = i - 1
            while j >= 0 and mlines[j].strip() == "":
                j -= 1
            prev = mlines[j].rstrip() if j >= 0 else "{"
            if not prev.endswith(("{", "(", "[", ",", "=", ">", "|", "&", "+", "-", "*", "/", "%", ":", "!", "<")):
                warns.append((i + 1, "line starts with `-` (E0009)"))

    for m in re.finditer(r"\.unwrap\s*\(", masked):
        warn(m.start(), "`.unwrap()` doesn't exist; use `.expect(\"why\")`")
    for m in re.finditer(r"\.to_string\s*\(|\bstr\s*\(", masked):
        warn(m.start(), "no `to_string`/`str`; use interpolation")
    # `{{name}}` is template syntax (Mustache, Jinja), not a forgotten `$`.
    for m in re.finditer(r"(?<![$\\{])\{([a-z_][a-z0-9_]*)(\.[a-z_][a-z0-9_]*)*\}(?!\})", src):
        if masked[m.start()] == " ":  # inside a string
            warn(m.start(), f"`{{{m.group(1)}}}` in a string: mistaken interpolation if `{m.group(1)}` is in scope (E0007)")
    for m in re.finditer(r"(?<![\\$])\$([a-z_][a-z0-9_]*)", src):
        if masked[m.start()] == " ":
            warn(m.start(), f"`${m.group(1)}` in a string: mistaken interpolation if in scope (E0007)")

    # Named arguments
    funcs, methods, variants = collect_sigs(masked)
    for other in extra_srcs:
        f2, m2, v2 = collect_sigs(mask(other))
        for d, d2 in ((funcs, f2), (methods, m2), (variants, v2)):
            for k, v in d2.items():
                d.setdefault(k, [])
                for sig in v:
                    if sig not in d[k]:
                        d[k].append(sig)
    for m in re.finditer(rf"(?:(\b{IDENT})\s*\.\s*)?\b({IDENT})\s*\(", masked):
        qual, name = m.group(1), m.group(2)
        before = masked[max(0, m.start() - 4):m.start()]
        if re.search(r"\bfn\s*$", masked[max(0, m.start() - 10):m.start() + (0 if qual else 0)]) or name in KEYWORDS:
            continue
        if re.search(r"fn\s+$", masked[max(0, m.start() - 10):m.start()]):
            continue
        open_pos = m.end() - 1
        close = balanced(masked, open_pos)
        args = split_top(masked[open_pos + 1:close - 1])
        if len(args) < 2:
            continue
        tail = masked[close:].split("\n", 1)[0]
        if re.match(r"^[\s)]*(\|.*)?(if\b.*)?=>", tail) or any(a.strip() == ".." for a in args):
            continue  # a pattern in a match arm, not a call
        cands = []
        if qual and qual[0].isupper():
            cands = variants.get(f"{qual}.{name}", []) + methods.get(name, [])
        elif qual:
            cands = STD.get(name, []) + methods.get(name, []) + funcs.get(name, [])
        else:
            if before.endswith("."):
                cands = STD.get(name, []) + methods.get(name, [])
            else:
                cands = funcs.get(name, [])
        if not cands:
            continue
        verdicts = [call_violation(args, sig) for sig in cands]
        fitting = [v for v in verdicts if v != "arity"]
        if fitting and all(v for v in fitting):
            warn(m.start(), f"`{name}(...)`: name the same-typed arguments {', '.join(f'`{x}`' for x in fitting[0])} (E0207)")
    return sorted(set(warns))


def lint_file(path, extra=()):
    src = Path(path).read_text(encoding="utf-8")
    extra_srcs = [Path(p).read_text(encoding="utf-8") for p in extra if Path(p) != Path(path)]
    return [f"{ln}: {msg}" for ln, msg in lint_text(src, extra_srcs)]


if __name__ == "__main__":
    args = sys.argv[1:]
    files, extra = [], []
    target = files
    for a in args:
        if a == "--with":
            target = extra
            continue
        target.append(a)
    total = 0
    for f in files:
        for w in lint_file(f, extra=files + extra):
            print(f"{f}:{w}")
            total += 1
    sys.exit(1 if total else 0)
