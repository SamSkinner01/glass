#!/usr/bin/env python3
"""Check that the tree-sitter grammar agrees with the real Glass parser (PROMPT.md §7).

For every .gls file in the corpus, both parsers must
  1. agree on whether the file is syntactically valid, and
  2. when both accept it, report the same top-level items: the same kinds and
     names, in the same order.

ASSUMPTION ABOUT THE REAL PARSER (written before `glass outline --json` existed)
-------------------------------------------------------------------------------
The script runs, for each file,

    glass outline --json FILE

(change it with --cmd; `{glass}` and `{file}` are substituted) and expects:

  * On success: JSON describing **every** top-level item of the file, `pub` or
    not, including `use` and `test` items, in source order. Any of these shapes
    is accepted:
        {"items": [{"kind": "fn", "name": "main"}, ...]}       one document
        [{"kind": "fn", "name": "main"}, ...]                  a bare list
        {"kind": "fn", "name": "main"}  (one per line)          JSON Lines
    `kind` is one of fn, struct, enum, impl, const, test, use (case-insensitive;
    "function", "constant" and "import" are accepted as synonyms). `name` is:
        fn/struct/enum/const   the declared name           `main`
        impl                   the target type as written  `List[T]` (spaces ignored)
        test                   the description, unquoted   `adds two numbers`
        use                    the module path             `std.json`
    Nested items (methods in an `impl`) are not compared.
  * On a syntax error: one or more Diagnostic objects (schemas/diagnostic.json)
    with "severity": "error", anywhere in the output (top level, one per line,
    or under a "diagnostics" key). Only diagnostics whose code matches
    --parse-codes (default: E0001-E0099, the lexer/parser range) count as a
    rejection, so a file that parses but fails type-checking still counts as
    accepted.
  * `{"error": "not implemented", ...}` (what the CLI stub prints today) makes
    the script report SKIPPED and exit with status 3.

If `glass outline` ends up listing only `pub` items, point --cmd at a command
that lists all of them (for example a `glass parse --json` debug command).

Tree-sitter side: files are parsed with the `tree-sitter` CLI from this
directory's grammar. A file counts as rejected if its tree has an ERROR or
MISSING node, or if it uses outline-only syntax (a `fn` without a body or a
`const` without a value), which the grammar accepts so editors can highlight
`glass outline` output but the real parser rejects in a normal source file.

Usage (Python standard library only):

    python3 scripts/conformance.py                       # default corpus
    python3 scripts/conformance.py path/to/dir file.gls  # explicit corpus
    python3 scripts/conformance.py --snippets            # also the docs' glass blocks
    python3 scripts/conformance.py --glass target/debug/glass --json

The default corpus is every .gls file under examples/, tests/, crates/glass_std/
and bench/ (whichever exist). Exit status: 0 all agree, 1 disagreements,
2 usage or tool errors, 3 skipped because the real parser isn't available yet.
"""

from __future__ import annotations

import argparse
import json
import re
import shlex
import shutil
import subprocess
import sys
import tempfile
import xml.etree.ElementTree as ET
from dataclasses import dataclass, field
from pathlib import Path

GRAMMAR_DIR = Path(__file__).resolve().parent.parent
REPO_ROOT = GRAMMAR_DIR.parent.parent
DEFAULT_CORPUS = ["examples", "tests", "crates/glass_std", "bench"]
DEFAULT_CMD = "{glass} outline --json {file}"

ITEM_KINDS = {
    "use_declaration": "use",
    "const_item": "const",
    "function_item": "fn",
    "function_signature": "fn",
    "struct_item": "struct",
    "enum_item": "enum",
    "impl_item": "impl",
    "test_item": "test",
}
KIND_SYNONYMS = {"function": "fn", "constant": "const", "import": "use"}
OUTLINE_ONLY = "outline-only syntax"
ESCAPES = {"n": "\n", "t": "\t", "r": "\r", "0": "\0", "\\": "\\", '"': '"', "'": "'", "$": "$", "{": "{"}


@dataclass
class Result:
    accepted: bool | None = None  # None: the tool failed
    items: list[tuple[str, str]] = field(default_factory=list)
    detail: str = ""


# --------------------------------------------------------------------------
# Tree-sitter
# --------------------------------------------------------------------------

def node_text(src: bytes, line_starts: list[int], el: ET.Element) -> str:
    start = line_starts[int(el.get("srow"))] + int(el.get("scol"))
    end = line_starts[int(el.get("erow"))] + int(el.get("ecol"))
    return src[start:end].decode("utf-8", errors="replace")


def unescape(literal: str) -> str:
    if literal.startswith("r\""):
        return literal[2:-1]
    body = literal[3:-3] if literal.startswith('"""') else literal[1:-1]
    body = re.sub(r"\\u\{([0-9a-fA-F]+)\}", lambda m: chr(int(m.group(1), 16)), body)
    return re.sub(r"\\(.)", lambda m: ESCAPES.get(m.group(1), m.group(0)), body)


def child(el: ET.Element, field_name: str) -> ET.Element | None:
    for c in el:
        if c.get("field") == field_name:
            return c
    return None


def has_outline_only_syntax(el: ET.Element) -> bool:
    for node in el.iter():
        if node.tag == "function_signature":
            return True
        if node.tag == "const_item" and child(node, "value") is None:
            return True
    return False


def tree_sitter_results(files: list[Path]) -> dict[Path, Result]:
    results: dict[Path, Result] = {f: Result() for f in files}
    with tempfile.NamedTemporaryFile("w", suffix=".txt", delete=False) as listing:
        listing.write("\n".join(str(f) for f in files))
    # -q prints one line per file that has an ERROR or MISSING node.
    quiet = subprocess.run(["tree-sitter", "parse", "-q", "--paths", listing.name],
                           cwd=GRAMMAR_DIR, capture_output=True, text=True, check=False)
    failing = {}
    for line in quiet.stdout.splitlines():
        path, _, rest = line.partition("\t")
        m = re.search(r"\((ERROR|MISSING[^\[]*)\s*\[(\d+), (\d+)\]", rest)
        failing[Path(path).resolve()] = (
            f"{m.group(1).strip()} at {int(m.group(2)) + 1}:{int(m.group(3)) + 1}" if m else "parse error")

    xml_out = subprocess.run(["tree-sitter", "parse", "-x", "--paths", listing.name],
                             cwd=GRAMMAR_DIR, capture_output=True, text=True, check=False)
    Path(listing.name).unlink()
    if xml_out.returncode not in (0, 1):
        sys.exit(f"error: tree-sitter parse failed:\n{xml_out.stderr}")
    root = ET.fromstring(xml_out.stdout)
    for source in root.iter("source"):
        path = Path(source.get("name")).resolve()
        res = results.get(path)
        if res is None:
            continue
        src = path.read_bytes()
        line_starts = [0] + [i + 1 for i, b in enumerate(src) if b == 0x0A]
        sf = source.find("source_file")
        if path in failing:
            res.accepted, res.detail = False, failing[path]
            continue
        if sf is not None and has_outline_only_syntax(sf):
            res.accepted, res.detail = False, OUTLINE_ONLY
            continue
        res.accepted = True
        for item in (sf if sf is not None else []):
            kind = ITEM_KINDS.get(item.tag)
            if kind is None:
                continue  # comments
            if kind == "use":
                name = node_text(src, line_starts, child(item, "path"))
            elif kind == "impl":
                name = node_text(src, line_starts, child(item, "type"))
            elif kind == "test":
                name = unescape(node_text(src, line_starts, child(item, "name")))
            else:
                name = node_text(src, line_starts, child(item, "name"))
            res.items.append((kind, normalize_name(kind, name)))
    return results


# --------------------------------------------------------------------------
# The real parser
# --------------------------------------------------------------------------

def normalize_name(kind: str, name: str) -> str:
    return re.sub(r"\s+", "", name) if kind in ("impl", "use") else name


def json_values(stdout: str) -> list:
    stdout = stdout.strip()
    if not stdout:
        return []
    try:
        return [json.loads(stdout)]
    except json.JSONDecodeError:
        values = []
        for line in stdout.splitlines():
            line = line.strip()
            if line:
                values.append(json.loads(line))  # may raise; the caller reports it
        return values


def walk(value):
    yield value
    if isinstance(value, dict):
        for v in value.values():
            yield from walk(v)
    elif isinstance(value, list):
        for v in value:
            yield from walk(v)


class NotImplementedYet(Exception):
    pass


def glass_result(cmd: list[str], parse_codes: re.Pattern) -> Result:
    try:
        proc = subprocess.run(cmd, capture_output=True, text=True, check=False, timeout=60)
    except (OSError, subprocess.TimeoutExpired) as e:
        return Result(None, detail=f"could not run {cmd[0]}: {e}")
    try:
        values = json_values(proc.stdout)
    except json.JSONDecodeError:
        return Result(None, detail=f"output isn't JSON (exit {proc.returncode}): {proc.stdout[:200]!r}")

    if any(isinstance(v, dict) and v.get("error") == "not implemented" for v in values):
        raise NotImplementedYet()

    diagnostics = [v for top in values for v in walk(top)
                   if isinstance(v, dict) and "code" in v and "severity" in v]
    errors = [d for d in diagnostics
              if d.get("severity") == "error" and parse_codes.match(str(d.get("code", "")))]
    if errors:
        d = errors[0]
        span = d.get("span", {}).get("start", {})
        where = f" at {span.get('line')}:{span.get('col')}" if span else ""
        return Result(False, detail=f"{d.get('code')}{where}: {d.get('message', '')}")

    raw_items: list = []
    for v in values:
        if isinstance(v, dict) and isinstance(v.get("items"), list):
            raw_items.extend(v["items"])
        elif isinstance(v, list):
            raw_items.extend(v)
        elif isinstance(v, dict) and "kind" in v and "name" in v:
            raw_items.append(v)
    if proc.returncode != 0 and not raw_items:
        return Result(None, detail=f"exit {proc.returncode} without items or parse errors: "
                                   f"{(proc.stderr or proc.stdout)[:200]!r}")
    items = []
    for it in raw_items:
        if not isinstance(it, dict) or "kind" not in it:
            continue
        kind = str(it["kind"]).lower()
        kind = KIND_SYNONYMS.get(kind, kind)
        items.append((kind, normalize_name(kind, str(it.get("name", "")))))
    return Result(True, items=items)


def find_glass(explicit: str | None) -> str | None:
    if explicit:
        return explicit
    for candidate in (REPO_ROOT / "target/release/glass", REPO_ROOT / "target/debug/glass"):
        if candidate.exists():
            return str(candidate)
    return shutil.which("glass")


# --------------------------------------------------------------------------
# Corpus
# --------------------------------------------------------------------------

def collect(paths: list[str]) -> list[Path]:
    files: list[Path] = []
    for p in paths:
        path = Path(p)
        if not path.is_absolute():
            path = (Path.cwd() / path) if path.exists() else (REPO_ROOT / path)
        if path.is_dir():
            files.extend(sorted(path.rglob("*.gls")))
        elif path.suffix == ".gls" and path.exists():
            files.append(path)
    return sorted({f.resolve() for f in files})


# Display names for generated snippet files: "docs/guide/02-basics.md:157".
LABELS: dict[Path, str] = {}


def write_snippets(dest: Path) -> list[Path]:
    """The docs' ```glass blocks, prepared as extract_snippets.py does."""
    sys.path.insert(0, str(Path(__file__).resolve().parent))
    import extract_snippets as ex  # noqa: E402

    out = []
    for k, md in enumerate(sorted((REPO_ROOT / "docs").rglob("*.md"))):
        for j, s in enumerate(ex.extract(md.resolve(), {"glass"})):
            ex.prepare(s)
            p = (dest / f"{md.stem}_{k:02d}_{j:02d}.gls").resolve()
            p.write_text(s.out_text, encoding="utf-8")
            LABELS[p] = s.label
            out.append(p)
    return out


def rel(p: Path) -> str:
    if p in LABELS:
        return LABELS[p]
    try:
        return str(p.relative_to(REPO_ROOT))
    except ValueError:
        return str(p)


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("paths", nargs="*", help=f"files or directories (default: {', '.join(DEFAULT_CORPUS)})")
    ap.add_argument("--glass", help="the glass binary (default: target/{release,debug}/glass, then PATH)")
    ap.add_argument("--cmd", default=DEFAULT_CMD, help=f"command for the real parser (default: {DEFAULT_CMD!r})")
    ap.add_argument("--parse-codes", default=r"^E00\d\d$",
                    help="regex for diagnostic codes that mean a syntax error (default: E0001-E0099)")
    ap.add_argument("--snippets", action="store_true", help="also check the docs' ```glass blocks")
    ap.add_argument("--json", action="store_true", help="print a JSON report")
    args = ap.parse_args()

    if shutil.which("tree-sitter") is None:
        print("error: the tree-sitter CLI is not on PATH", file=sys.stderr)
        return 2
    if not (GRAMMAR_DIR / "src" / "parser.c").exists():
        print("error: run `tree-sitter generate` in editors/tree-sitter-glass first", file=sys.stderr)
        return 2
    glass = find_glass(args.glass)
    if glass is None:
        print("SKIPPED: no glass binary (build it, or pass --glass)")
        return 3

    tmp = tempfile.TemporaryDirectory(prefix="glass-conformance-")
    files = collect(args.paths or DEFAULT_CORPUS)
    if args.snippets:
        files += write_snippets(Path(tmp.name))
    if not files:
        print("no .gls files found; nothing to compare", file=sys.stderr)
        return 2

    parse_codes = re.compile(args.parse_codes)
    ts = tree_sitter_results(files)
    report = []
    try:
        for f in files:
            cmd = [part.replace("{glass}", glass).replace("{file}", str(f)) for part in shlex.split(args.cmd)]
            g, t = glass_result(cmd, parse_codes), ts[f]
            problem = None
            if g.accepted is None:
                problem = f"real parser failed: {g.detail}"
            elif g.accepted != t.accepted:
                problem = (f"acceptance differs: glass {'accepts' if g.accepted else 'rejects (' + g.detail + ')'}, "
                           f"tree-sitter {'accepts' if t.accepted else 'rejects (' + t.detail + ')'}")
            elif g.accepted and g.items != t.items:
                problem = f"top-level items differ:\n      glass:       {g.items}\n      tree-sitter: {t.items}"
            report.append({"file": rel(f), "ok": problem is None, "problem": problem,
                           "accepted": t.accepted, "items": len(t.items)})
    except NotImplementedYet:
        msg = f"SKIPPED: `{args.cmd.format(glass=Path(glass).name, file='FILE')}` is not implemented yet"
        print(json.dumps({"skipped": msg}) if args.json else msg)
        return 3
    finally:
        tmp.cleanup()

    bad = [r for r in report if not r["ok"]]
    if args.json:
        print(json.dumps({"files": len(report), "disagreements": bad}, indent=2))
    else:
        for r in bad:
            print(f"MISMATCH {r['file']}: {r['problem']}")
        accepted = sum(1 for r in report if r["accepted"])
        print(f"{len(report)} files ({accepted} accepted by tree-sitter): "
              f"{len(report) - len(bad)} agree, {len(bad)} disagree")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
