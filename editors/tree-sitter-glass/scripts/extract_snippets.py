#!/usr/bin/env python3
"""Parse every Glass code block in the docs with the tree-sitter grammar.

Extracts each ```glass block from docs/**/*.md (and, with --outline, each
```glass-outline block), turns it into a .gls file and runs `tree-sitter parse`
on all of them. A block that has an ERROR or MISSING node is reported with the
markdown file and line of the problem.

Snippets are prepared the way PROMPT.md §9.2 describes for the real parser:
  - items (`fn`, `struct`, `enum`, `impl`, `test`, `use`, `const`, with their
    `///` docs) stay at the top level;
  - every other line is a loose statement, and those are wrapped, in order, in a
    synthetic `fn __snippet__() { ... }` (the name glass_syntax uses);
  - ```glass-outline blocks are declaration-only (`glass outline` syntax) and are
    parsed as they are.

Python standard library only. Needs the `tree-sitter` CLI on PATH; the parser is
built from this directory's grammar (run `tree-sitter generate` first).

    python3 scripts/extract_snippets.py                 # docs/**/*.md, ```glass blocks
    python3 scripts/extract_snippets.py --outline       # also ```glass-outline blocks
    python3 scripts/extract_snippets.py --also PROMPT.md --keep /tmp/snippets

Exit status: 0 if every snippet parsed cleanly, 1 otherwise, 2 on usage errors.
"""

from __future__ import annotations

import argparse
import json
import re
import shutil
import subprocess
import sys
import tempfile
from dataclasses import dataclass, field
from pathlib import Path

GRAMMAR_DIR = Path(__file__).resolve().parent.parent
REPO_ROOT = GRAMMAR_DIR.parent.parent
WRAPPER = "__snippet__"  # the name glass_syntax gives its synthetic function

FENCE_RE = re.compile(r"^(\s*)(`{3,})\s*([\w+-]*)\s*$")
ITEM_RE = re.compile(
    r"^(?:pub\s+)?(?:fn\s+[A-Za-z_]|struct\b|enum\b|impl\b|test\s*\"|use\b|const\b)"
)
# Items whose extent is "header, then a braced body".
BODY_ITEM_RE = re.compile(r"^(?:pub\s+)?(?:fn|struct|enum|impl|test)\b")
HEADER_CONTINUATION_RE = re.compile(r"^(?:\{|->|uses\b|requires\b|ensures\b)")
ERROR_RE = re.compile(r"\((ERROR|MISSING(?: \S+)?) \[(\d+), (\d+)\] - \[(\d+), (\d+)\]")


@dataclass
class Snippet:
    md_file: Path
    md_line: int  # 1-based line of the first line of code
    lang: str
    lines: list[str]
    out_text: str = ""
    # For each line of out_text, the 1-based markdown line it came from (0 = synthetic).
    line_map: list[int] = field(default_factory=list)
    errors: list[tuple[str, int, int]] = field(default_factory=list)

    @property
    def label(self) -> str:
        try:
            rel = self.md_file.relative_to(REPO_ROOT)
        except ValueError:
            rel = self.md_file
        return f"{rel}:{self.md_line}"


# --------------------------------------------------------------------------
# Markdown extraction
# --------------------------------------------------------------------------

def extract(md_file: Path, langs: set[str]) -> list[Snippet]:
    lines = md_file.read_text(encoding="utf-8").split("\n")
    out: list[Snippet] = []
    i = 0
    while i < len(lines):
        m = FENCE_RE.match(lines[i])
        if not m:
            i += 1
            continue
        indent, fence, lang = len(m.group(1)), m.group(2), m.group(3).lower()
        body: list[str] = []
        start = i + 2
        i += 1
        while i < len(lines) and not (
            lines[i].strip().startswith(fence) and set(lines[i].strip()) == {"`"}
        ):
            line = lines[i]
            body.append(line[indent:] if line[:indent].strip() == "" else line.lstrip())
            i += 1
        i += 1
        if lang in langs:
            out.append(Snippet(md_file, start, lang, body))
    return out


# --------------------------------------------------------------------------
# Splitting a snippet into items and loose statements
# --------------------------------------------------------------------------

def line_depths(lines: list[str]) -> list[tuple[int, bool]]:
    """For each line, (bracket depth at its end, whether it ends inside a string).

    A small Glass lexer: it knows strings with `${...}` interpolation, \"\"\" strings,
    raw strings, char literals and `//` comments, so braces inside them don't count.
    """
    result = []
    depth = 0
    # Mode stack: "code", '"', '"""'. An interpolation pushes ("interp", depth).
    stack: list = ["code"]
    for line in lines:
        j, n = 0, len(line)
        while j < n:
            mode = stack[-1]
            c = line[j]
            if mode in ('"', '"""'):
                if c == "\\":
                    j += 2
                    continue
                if line.startswith("${", j):
                    stack.append(("interp", depth))
                    depth += 1
                    j += 2
                    continue
                if mode == '"""' and line.startswith('"""', j):
                    stack.pop()
                    j += 3
                    continue
                if mode == '"' and c == '"':
                    stack.pop()
                j += 1
                continue
            # code, or code inside an interpolation
            if line.startswith("//", j):
                break
            if line.startswith('r"', j) and (j == 0 or not (line[j - 1].isalnum() or line[j - 1] == "_")):
                end = line.find('"', j + 2)
                j = n if end < 0 else end + 1
                continue
            if line.startswith('"""', j):
                stack.append('"""')
                j += 3
                continue
            if c == '"':
                stack.append('"')
                j += 1
                continue
            if c == "'":
                m = re.match(r"'(?:\\u\{[0-9A-Fa-f]+\}|\\.|[^'\\])'", line[j:])
                if m:
                    j += m.end()
                    continue
            if c in "([{":
                depth += 1
            elif c in ")]}":
                depth -= 1
                top = stack[-1]
                if isinstance(top, tuple) and top[0] == "interp" and depth == top[1]:
                    stack.pop()
            j += 1
        if stack[-1] == '"':  # an unterminated "..." ends at the newline
            stack.pop()
        result.append((depth, stack[-1] != "code" and not isinstance(stack[-1], tuple)))
    return result


def split_snippet(lines: list[str]) -> tuple[list[list[int]], list[int]]:
    """Return (item chunks, statement line indexes), as indexes into `lines`."""
    depths = line_depths(lines)
    items: list[list[int]] = []
    statements: list[int] = []
    pending_comments: list[int] = []
    i, n = 0, len(lines)
    depth_before = 0
    while i < n:
        text = lines[i].strip()
        if depth_before != 0:  # shouldn't happen at a chunk boundary; be forgiving
            statements.append(i)
            depth_before = depths[i][0]
            i += 1
            continue
        if not text or text.startswith("//"):
            pending_comments.append(i)
            depth_before = depths[i][0]
            i += 1
            continue
        chunk = list(range(i, i + 1))
        if ITEM_RE.match(text):
            seen_body = False
            needs_body = bool(BODY_ITEM_RE.match(text))
            j = i
            while True:
                if "{" in lines[j]:
                    seen_body = True
                d, in_string = depths[j]
                if d <= 0 and not in_string:
                    if not needs_body or seen_body:
                        break
                    # A header line at depth 0: does the next line continue it?
                    k = j + 1
                    while k < n and (not lines[k].strip() or lines[k].strip().startswith("//")):
                        k += 1
                    if k >= n or not HEADER_CONTINUATION_RE.match(lines[k].strip()):
                        break  # a body-less signature
                j += 1
                if j >= n:
                    break
            chunk = list(range(i, min(j, n - 1) + 1))
            # `///` docs and `//` comments right above an item belong to it.
            items.append(pending_comments + chunk)
            pending_comments = []
            depth_before = depths[chunk[-1]][0]
            i = chunk[-1] + 1
            continue
        statements.extend(pending_comments)
        pending_comments = []
        statements.append(i)
        depth_before = depths[i][0]
        i += 1
    statements.extend(pending_comments)
    return items, statements


def prepare(snippet: Snippet) -> None:
    lines = snippet.lines
    out: list[str] = []
    line_map: list[int] = []

    def emit(text: str, src: int | None) -> None:
        out.append(text)
        line_map.append(0 if src is None else snippet.md_line + src)

    if snippet.lang == "glass-outline":
        for k, line in enumerate(lines):
            emit(line, k)
    else:
        items, statements = split_snippet(lines)
        for chunk in items:
            for k in chunk:
                emit(lines[k], k)
            emit("", None)
        if any(lines[k].strip() and not lines[k].strip().startswith("//") for k in statements):
            emit(f"fn {WRAPPER}() {{", None)
            for k in statements:
                emit(("    " + lines[k]) if lines[k].strip() else "", k)
            emit("}", None)
        elif statements:  # comments only
            for k in statements:
                emit(lines[k], k)
    snippet.out_text = "\n".join(out) + "\n"
    snippet.line_map = line_map


# --------------------------------------------------------------------------
# Parsing
# --------------------------------------------------------------------------

def run_tree_sitter(args: list[str]) -> subprocess.CompletedProcess:
    return subprocess.run(
        ["tree-sitter", *args], cwd=GRAMMAR_DIR, capture_output=True, text=True, check=False
    )


def parse_all(snippets: list[Snippet], work: Path) -> None:
    paths = []
    for k, s in enumerate(snippets):
        p = work / f"snippet_{k:03d}.gls"
        p.write_text(s.out_text, encoding="utf-8")
        paths.append(p)
    for s, p in zip(snippets, paths):
        proc = run_tree_sitter(["parse", str(p)])
        if proc.returncode not in (0, 1):
            sys.exit(f"tree-sitter parse failed on {p}:\n{proc.stderr}")
        for m in ERROR_RE.finditer(proc.stdout):
            row = int(m.group(2))
            md_line = s.line_map[row] if row < len(s.line_map) else 0
            s.errors.append((m.group(1), row, md_line))


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--docs", type=Path, default=REPO_ROOT / "docs", help="docs directory (default: docs/)")
    ap.add_argument("--also", type=Path, nargs="*", default=[], help="extra markdown files, e.g. PROMPT.md")
    ap.add_argument("--outline", action="store_true", help="also parse ```glass-outline blocks")
    ap.add_argument("--keep", type=Path, help="write the generated .gls files here and keep them")
    ap.add_argument("--json", action="store_true", help="print a JSON summary")
    ap.add_argument("-v", "--verbose", action="store_true", help="print each failing snippet's text")
    args = ap.parse_args()

    if shutil.which("tree-sitter") is None:
        print("error: the tree-sitter CLI is not on PATH", file=sys.stderr)
        return 2
    if not (GRAMMAR_DIR / "src" / "parser.c").exists():
        print("error: run `tree-sitter generate` in editors/tree-sitter-glass first", file=sys.stderr)
        return 2

    langs = {"glass"} | ({"glass-outline"} if args.outline else set())
    md_files = sorted(args.docs.rglob("*.md")) + [p.resolve() for p in args.also]
    snippets = [s for md in md_files for s in extract(md.resolve(), langs)]
    for s in snippets:
        prepare(s)

    if args.keep:
        args.keep.mkdir(parents=True, exist_ok=True)
        parse_all(snippets, args.keep)
    else:
        with tempfile.TemporaryDirectory(prefix="glass-snippets-") as tmp:
            parse_all(snippets, Path(tmp))

    failing = [s for s in snippets if s.errors]
    if args.json:
        print(json.dumps({
            "snippets": len(snippets),
            "failing": [
                {"snippet": s.label, "lang": s.lang,
                 "errors": [{"kind": kind, "md_line": md_line} for kind, _, md_line in s.errors]}
                for s in failing
            ],
        }, indent=2))
    else:
        by_lang: dict[str, int] = {}
        for s in snippets:
            by_lang[s.lang] = by_lang.get(s.lang, 0) + 1
        counts = ", ".join(f"{v} {k}" for k, v in sorted(by_lang.items()))
        print(f"parsed {len(snippets)} snippets ({counts}) from {len(md_files)} files")
        for s in failing:
            where = ", ".join(
                f"{kind} at {'line ' + str(md) if md else 'synthetic line ' + str(row + 1)}"
                for kind, row, md in s.errors[:5]
            )
            print(f"  FAIL {s.label} [{s.lang}]: {where}")
            if args.verbose:
                for k, text in enumerate(s.out_text.rstrip("\n").split("\n")):
                    print(f"      {k + 1:3d} | {text}")
        print(f"{len(snippets) - len(failing)} clean, {len(failing)} with ERROR/MISSING nodes")
    return 1 if failing else 0


if __name__ == "__main__":
    sys.exit(main())
