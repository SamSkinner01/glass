#!/usr/bin/env python3
"""Build the Glass documentation website from docs/ and PROMPT.md.

Uses only the Python standard library, so there is nothing to install.

    python3 tools/build_docs.py              # writes site/
    python3 tools/build_docs.py --out DIR    # writes DIR/

Then open site/index.html in a browser. The site works straight from disk;
no web server is needed. The build exits with status 1 if any internal link
or #anchor is broken (the site is still written).
"""

from __future__ import annotations

import argparse
import html
import json
import posixpath
import re
import shutil
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
ASSETS = Path(__file__).resolve().parent / "docs_assets"
SITE_MARKER = ".glass-docs-site"


# --------------------------------------------------------------------------
# Site map: navigation order, source files and output paths.
# Guide chapters are discovered automatically (docs/guide/NN-*.md).
# --------------------------------------------------------------------------

def site_map():
    guide = [("Introduction", "docs/guide/README.md", "guide/index.html")]
    for path in sorted((ROOT / "docs" / "guide").glob("[0-9][0-9]-*.md")):
        guide.append((first_heading(path), f"docs/guide/{path.name}", f"guide/{path.stem}.html"))
    return [
        (None, [("Home", "docs/README.md", "index.html")]),
        ("Guide", guide),
        ("Reference", [
            ("Language reference", "docs/LANGUAGE.md", "reference.html"),
            ("Standard library", "docs/STDLIB.md", "stdlib.html"),
            ("Diagnostics", "docs/DIAGNOSTICS.md", "diagnostics.html"),
            ("Editor setup", "docs/EDITORS.md", "editors.html"),
            ("Design decisions", "docs/DESIGN.md", "design.html"),
            ("Design spec", "PROMPT.md", "spec.html"),
        ]),
    ]


def first_heading(path: Path) -> str:
    for line in path.read_text(encoding="utf-8").splitlines():
        if line.startswith("# "):
            return strip_markdown(line[2:])
    return path.stem


def strip_markdown(text: str) -> str:
    text = re.sub(r"\[([^\]]+)\]\([^)]+\)", r"\1", text)
    text = text.replace("\\|", "|")
    return re.sub(r"[`*]", "", text).strip()


def slugify(plain: str) -> str:
    # GitHub-style heading ids, so links like file.md#a-web-server work.
    return re.sub(r"[^\w\- ]", "", plain.lower()).replace(" ", "-")


def rel_url(from_out: str, to_out: str) -> str:
    return posixpath.relpath(to_out, posixpath.dirname(from_out) or ".")


# --------------------------------------------------------------------------
# Markdown (the subset these docs use: headings, paragraphs, nested lists,
# fenced code, GFM tables, blockquotes, rules, inline code/bold/italic/links).
# --------------------------------------------------------------------------

FENCE_RE = re.compile(r"^(\s*)(`{3,})\s*([\w+-]*)\s*$")
HEADING_RE = re.compile(r"^(#{1,6})\s+(.+?)\s*$")
HR_RE = re.compile(r"^\s{0,3}(?:-{3,}|\*{3,}|_{3,})\s*$")
UL_RE = re.compile(r"^(\s*)-\s+(.*)$")
OL_RE = re.compile(r"^(\s*)(\d{1,9})\.\s+(.*)$")


def indent_of(line: str) -> int:
    return len(line) - len(line.lstrip(" "))


def strip_indent(line: str, k: int) -> str:
    return line[min(k, indent_of(line)):]


def is_table_sep(line: str) -> bool:
    s = line.strip()
    return "|" in s and "---" in s and re.fullmatch(r"[\s:|-]+", s) is not None


def is_block_start(line: str) -> bool:
    s = line.lstrip()
    return bool(
        FENCE_RE.match(line) or HEADING_RE.match(line) or HR_RE.match(line)
        or s.startswith(">") or s.startswith("|") or UL_RE.match(line) or OL_RE.match(line)
    )


def render_blocks(lines: list[str], ctx: "Page", tight: bool = False) -> str:
    out: list[str] = []
    i, n = 0, len(lines)
    while i < n:
        line = lines[i]
        if not line.strip():
            i += 1
            continue

        m = FENCE_RE.match(line)
        if m:
            indent, fence, lang = len(m.group(1)), m.group(2), m.group(3)
            body = []
            i += 1
            while i < n and not (lines[i].strip().startswith(fence) and set(lines[i].strip()) == {"`"}):
                body.append(strip_indent(lines[i], indent))
                i += 1
            i += 1
            out.append(render_code("\n".join(body), lang))
            continue

        m = HEADING_RE.match(line)
        if m:
            out.append(ctx.heading(len(m.group(1)), m.group(2)))
            i += 1
            continue

        if HR_RE.match(line):
            out.append("<hr>")
            i += 1
            continue

        if line.lstrip().startswith(">"):
            quote = []
            while i < n and lines[i].lstrip().startswith(">"):
                quote.append(re.sub(r"^\s*> ?", "", lines[i]))
                i += 1
            out.append("<blockquote>\n" + render_blocks(quote, ctx) + "\n</blockquote>")
            continue

        if line.lstrip().startswith("|") and i + 1 < n and is_table_sep(lines[i + 1]):
            header, rows = line, []
            i += 2
            while i < n and lines[i].lstrip().startswith("|"):
                rows.append(lines[i])
                i += 1
            out.append(render_table(header, rows, ctx))
            continue

        if UL_RE.match(line) or OL_RE.match(line):
            block, i = render_list(lines, i, ctx)
            out.append(block)
            continue

        para = [line.strip()]
        i += 1
        while i < n and lines[i].strip() and not is_block_start(lines[i]):
            para.append(lines[i].strip())
            i += 1
        text = ctx.inline("\n".join(para))
        out.append(text if tight else f"<p>{text}</p>")
    return "\n".join(out)


def render_list(lines: list[str], i: int, ctx: "Page") -> tuple[str, int]:
    first = lines[i]
    ordered = UL_RE.match(first) is None
    marker_re = OL_RE if ordered else UL_RE
    base = indent_of(first)
    start = int(OL_RE.match(first).group(2)) if ordered else 1
    items: list[list[str]] = []
    loose = False
    n = len(lines)

    while i < n:
        m = marker_re.match(lines[i])
        if not m or indent_of(lines[i]) != base:
            break
        content_col = m.start(m.lastindex)
        item = [m.group(m.lastindex)]
        i += 1
        while i < n:
            line = lines[i]
            if not line.strip():
                j = i
                while j < n and not lines[j].strip():
                    j += 1
                if j < n and indent_of(lines[j]) >= content_col:
                    item.extend([""] * (j - i))
                    loose = True
                    i = j
                    continue
                break
            if indent_of(line) >= content_col:
                item.append(strip_indent(line, content_col))
                i += 1
                continue
            if is_block_start(line):
                break
            item.append(line.strip())  # lazy continuation line
            i += 1
        items.append(item)

        j = i
        while j < n and not lines[j].strip():
            j += 1
        if j > i:
            nxt = marker_re.match(lines[j]) if j < n else None
            if nxt and indent_of(lines[j]) == base:
                loose = True
                i = j
                continue
            break

    tag = "ol" if ordered else "ul"
    attr = f' start="{start}"' if ordered and start != 1 else ""
    body = "\n".join(f"<li>{render_blocks(item, ctx, tight=not loose)}</li>" for item in items)
    return f"<{tag}{attr}>\n{body}\n</{tag}>", i


def split_row(row: str) -> list[str]:
    s = row.strip()
    if s.startswith("|"):
        s = s[1:]
    if s.endswith("|") and not s.endswith("\\|"):
        s = s[:-1]
    return [cell.strip().replace("\\|", "|") for cell in re.split(r"(?<!\\)\|", s)]


def render_table(header: str, rows: list[str], ctx: "Page") -> str:
    head = "".join(f"<th>{ctx.inline(c)}</th>" for c in split_row(header))
    body = "\n".join(
        "<tr>" + "".join(f"<td>{ctx.inline(c)}</td>" for c in split_row(r)) + "</tr>" for r in rows
    )
    return f'<div class="table-wrap"><table>\n<thead><tr>{head}</tr></thead>\n<tbody>\n{body}\n</tbody>\n</table></div>'


# --------------------------------------------------------------------------
# Syntax highlighting
# --------------------------------------------------------------------------

GLASS_KEYWORDS = frozenset(
    "fn let var const if else match for in while break continue return struct enum impl "
    "pub use as test requires ensures uses scope spawn self".split()
)
GLASS_LITERALS = frozenset({"true", "false"})
GLASS_BUILTINS = frozenset({"print", "eprint", "panic", "todo", "assert", "dbg", "Some", "None", "Ok", "Err"})
GLASS_EFFECTS = frozenset({"io", "fs", "net", "env", "clock", "random", "proc", "state"})
IDENT_RE = re.compile(r"[A-Za-z_][A-Za-z0-9_]*")
NUMBER_RE = re.compile(r"0x[0-9A-Fa-f_]+|0b[01_]+|\d[\d_]*(?:\.\d[\d_]*)?(?:[eE][+-]?\d+)?")
CHAR_RE = re.compile(r"'(?:\\u\{[0-9A-Fa-f]+\}|\\.|[^'\\\n])'")
JSON_TOKEN_RE = re.compile(r'"(?:\\.|[^"\\])*"(\s*:)?|-?\d+(?:\.\d+)?(?:[eE][+-]?\d+)?|\btrue\b|\bfalse\b|\bnull\b')


def tok(cls: str, text: str) -> str:
    return f'<span class="t-{cls}">{html.escape(text, quote=False)}</span>'


def render_code(code: str, lang: str) -> str:
    lang = (lang or "").lower()
    if lang in ("glass", "glass-outline"):
        body = highlight_glass(code)
    elif lang == "json":
        body = highlight_json(code)
    elif lang in ("sh", "bash", "shell", "toml", "lua"):
        body = "\n".join(highlight_line(line, lang) for line in code.split("\n"))
    else:
        body = html.escape(code, quote=False)
    cls = f' class="language-{lang}"' if lang else ""
    return f"<pre><code{cls}>{body}</code></pre>"


def scan_string_end(src: str, i: int) -> int:
    """src[i] is an opening quote; return the index just past the closing one."""
    j, n = i + 1, len(src)
    while j < n:
        if src[j] == "\\":
            j += 2
        elif src.startswith("${", j):
            depth = 0
            while j < n:
                if src[j] == "{":
                    depth += 1
                elif src[j] == "}":
                    depth -= 1
                    if depth == 0:
                        break
                j += 1
            j += 1
        elif src[j] == '"':
            return j + 1
        elif src[j] == "\n":
            return j
        else:
            j += 1
    return n


def highlight_string(s: str) -> str:
    out: list[str] = []
    buf: list[str] = []
    j, n = 0, len(s)

    def flush():
        if buf:
            out.append(tok("str", "".join(buf)))
            buf.clear()

    while j < n:
        if s[j] == "\\" and j + 1 < n:
            buf.append(s[j:j + 2])
            j += 2
        elif s.startswith("${", j):
            depth, k = 0, j + 1
            while k < n:
                if s[k] == "{":
                    depth += 1
                elif s[k] == "}":
                    depth -= 1
                    if depth == 0:
                        break
                k += 1
            flush()
            out.append(tok("subst", "${") + highlight_glass(s[j + 2:k]))
            if k < n:
                out.append(tok("subst", "}"))
            j = k + 1
        else:
            buf.append(s[j])
            j += 1
    flush()
    return "".join(out)


def highlight_glass(src: str) -> str:
    out: list[str] = []
    i, n = 0, len(src)
    prev_word = None
    in_uses = False
    while i < n:
        c = src[i]
        if src.startswith("//", i):
            j = src.find("\n", i)
            j = n if j < 0 else j
            out.append(tok("doc" if src.startswith("///", i) else "com", src[i:j]))
            i = j
            continue
        if src.startswith('r"', i) and not (i and (src[i - 1].isalnum() or src[i - 1] == "_")):
            j = src.find('"', i + 2)
            j = n if j < 0 else j + 1
            out.append(tok("str", src[i:j]))
            i, prev_word, in_uses = j, None, False
            continue
        if src.startswith('"""', i):
            j = src.find('"""', i + 3)
            j = n if j < 0 else j + 3
            out.append(highlight_string(src[i:j]))
            i, prev_word, in_uses = j, None, False
            continue
        if c == '"':
            j = scan_string_end(src, i)
            out.append(highlight_string(src[i:j]))
            i, prev_word, in_uses = j, None, False
            continue
        if c == "'":
            m = CHAR_RE.match(src, i)
            if m:
                out.append(tok("str", m.group()))
                i, prev_word, in_uses = m.end(), None, False
                continue
        if c.isdigit():
            m = NUMBER_RE.match(src, i)
            out.append(tok("num", m.group()))
            i, prev_word, in_uses = m.end(), None, False
            continue
        if c.isascii() and (c.isalpha() or c == "_"):
            m = IDENT_RE.match(src, i)
            word = m.group()
            if word in GLASS_KEYWORDS:
                cls = "kw"
            elif word in GLASS_LITERALS:
                cls = "lit"
            elif in_uses and word in GLASS_EFFECTS:
                cls = "eff"
            elif prev_word == "fn":
                cls = "fn"
            elif word in GLASS_BUILTINS:
                cls = "bi"
            elif len(word) > 1 and word.isupper():
                cls = "const"
            elif word[0].isupper():
                cls = "ty"
            else:
                cls = None
            out.append(tok(cls, word) if cls else word)
            in_uses = word == "uses" or (in_uses and word in GLASS_EFFECTS)
            prev_word = word
            i = m.end()
            continue
        if c not in " \t":
            prev_word = None
        if c not in " \t,":
            in_uses = False
        out.append(html.escape(c, quote=False))
        i += 1
    return "".join(out)


def highlight_line(line: str, lang: str) -> str:
    if lang == "toml" and re.match(r"^\s*\[.*\]\s*$", line):
        return tok("kw", line)
    comment = "--" if lang == "lua" else "#"
    out: list[str] = []
    i, n = 0, len(line)
    first_word = lang in ("sh", "bash", "shell")
    while i < n:
        c = line[i]
        if line.startswith(comment, i) and (i == 0 or line[i - 1] in " \t"):
            out.append(tok("com", line[i:]))
            break
        if c in "\"'":
            j = i + 1
            while j < n and line[j] != c:
                j += 2 if line[j] == "\\" else 1
            j = min(j + 1, n)
            out.append(tok("str", line[i:j]))
            i = j
            continue
        m = re.compile(r"[A-Za-z_][\w.-]*").match(line, i)
        if m and (i == 0 or not (line[i - 1].isalnum() or line[i - 1] in "_-./")):
            word = m.group()
            if first_word:
                out.append(tok("fn", word))
                first_word = False
            elif lang == "toml" and re.match(r"\s*=", line[m.end():]):
                out.append(tok("attr", word))
            elif lang == "toml" and word in ("true", "false"):
                out.append(tok("lit", word))
            elif lang == "lua" and word in ("local", "function", "end", "return", "if", "then", "else"):
                out.append(tok("kw", word))
            else:
                out.append(html.escape(word, quote=False))
            i = m.end()
            continue
        out.append(html.escape(c, quote=False))
        i += 1
    return "".join(out)


def highlight_json(code: str) -> str:
    out, last = [], 0
    for m in JSON_TOKEN_RE.finditer(code):
        out.append(html.escape(code[last:m.start()], quote=False))
        t = m.group()
        if t.startswith('"'):
            if m.group(1):
                key = t[: len(t) - len(m.group(1))]
                out.append(tok("attr", key) + html.escape(m.group(1), quote=False))
            else:
                out.append(tok("str", t))
        elif t[0] in "-0123456789":
            out.append(tok("num", t))
        else:
            out.append(tok("lit", t))
        last = m.end()
    out.append(html.escape(code[last:], quote=False))
    return "".join(out)


# --------------------------------------------------------------------------
# Pages
# --------------------------------------------------------------------------

HEADING_HTML_RE = re.compile(r'<h([1-6]) id="([^"]+)">(.*?)</h\1>', re.S)
TAG_RE = re.compile(r"<[^>]+>")


def plain_text(fragment: str) -> str:
    return re.sub(r"\s+", " ", html.unescape(TAG_RE.sub(" ", fragment))).strip()


class Page:
    def __init__(self, label: str, src: str, out: str, section: str | None):
        self.label, self.src, self.out, self.section = label, src, out, section
        self.title: str | None = None
        self.content = ""
        self.headings: list[tuple[int, str, str]] = []
        self.ids: set[str] = set()
        self.warnings: list[str] = []
        self.anchor_refs: list[tuple[str, str, str]] = []
        self.out_by_src: dict[str, str] = {}

    def render(self, out_by_src: dict[str, str]) -> None:
        self.out_by_src = out_by_src
        text = (ROOT / self.src).read_text(encoding="utf-8")
        self.content = render_blocks(text.split("\n"), self)
        self.title = self.title or self.label

    def heading(self, level: int, text: str) -> str:
        plain = strip_markdown(text)
        base = slugify(plain) or "section"
        hid, k = base, 1
        while hid in self.ids:
            hid, k = f"{base}-{k}", k + 1
        self.ids.add(hid)
        if level == 1 and self.title is None:
            self.title = plain
        if level in (2, 3):
            self.headings.append((level, hid, plain))
        anchor = f' <a class="anchor" href="#{hid}" aria-label="Link to this section">#</a>' if level > 1 else ""
        return f'<h{level} id="{hid}">{self.inline(text)}{anchor}</h{level}>'

    def inline(self, text: str) -> str:
        stash: list[str] = []

        def keep(fragment: str) -> str:
            stash.append(fragment)
            return f"\x00{len(stash) - 1}\x00"

        def code(m: re.Match) -> str:
            body = m.group(2)
            if len(body) > 1 and body[0] == " " and body[-1] == " " and body.strip():
                body = body[1:-1]
            return keep("<code>" + html.escape(body, quote=False) + "</code>")

        text = re.sub(r"(`+)(.+?)(?<!`)\1(?!`)", code, text)
        text = re.sub(r"\\([\\`*_{}\[\]()#+\-.!|$<>~])", lambda m: keep(html.escape(m.group(1))), text)
        text = html.escape(text, quote=False)

        def link(m: re.Match) -> str:
            label, url = m.group(1), html.unescape(m.group(2))
            href = html.escape(self.rewrite(url), quote=True)
            external = ' target="_blank" rel="noopener"' if re.match(r"https?:", url) else ""
            return f'<a href="{href}"{external}>{label}</a>'

        text = re.sub(r"\[([^\]]+)\]\(([^)\s]+)\)", link, text)
        text = re.sub(r"\*\*(?=\S)(.+?)(?<=\S)\*\*", r"<strong>\1</strong>", text)
        text = re.sub(r"(?<![*\w])\*(?=\S)(.+?)(?<=\S)\*(?![*\w])", r"<em>\1</em>", text)
        return re.sub(r"\x00(\d+)\x00", lambda m: stash[int(m.group(1))], text)

    def rewrite(self, url: str) -> str:
        if re.match(r"[a-zA-Z][\w+.-]*:", url):
            return url
        if url.startswith("#"):
            self.anchor_refs.append((self.out, url[1:], url))
            return url
        path, _, frag = url.partition("#")
        target = posixpath.normpath(posixpath.join(posixpath.dirname(self.src), path))
        out = self.out_by_src.get(target)
        if out is None:
            self.warnings.append(f"broken link: {url}")
            return url
        if frag:
            self.anchor_refs.append((out, frag, url))
        return rel_url(self.out, out) + (f"#{frag}" if frag else "")

    def search_entries(self) -> list[dict]:
        matches = [m for m in HEADING_HTML_RE.finditer(self.content) if m.group(1) in "123"]
        entries = []
        for k, m in enumerate(matches):
            end = matches[k + 1].start() if k + 1 < len(matches) else len(self.content)
            heading = plain_text(m.group(3)).rstrip("#").strip()
            url = self.out if m.group(1) == "1" else f"{self.out}#{m.group(2)}"
            entries.append({"t": self.label, "h": heading, "u": url,
                            "x": plain_text(self.content[m.end():end])[:4000]})
        return entries or [{"t": self.label, "h": self.label, "u": self.out,
                            "x": plain_text(self.content)[:4000]}]


# --------------------------------------------------------------------------
# HTML template
# --------------------------------------------------------------------------

THEME_BOOT = (
    "(function(){var t;try{t=localStorage.getItem('glass-theme')}catch(e){}"
    "if(!t){t=matchMedia('(prefers-color-scheme: dark)').matches?'dark':'light'}"
    "document.documentElement.dataset.theme=t})();"
)


def page_html(page: Page, nav, prev_page: Page | None, next_page: Page | None) -> str:
    depth = posixpath.relpath(".", posixpath.dirname(page.out) or ".")
    root = "" if depth == "." else depth + "/"
    esc = html.escape

    nav_parts = []
    for section, entries in nav:
        if section:
            nav_parts.append(f'<div class="section">{esc(section)}</div>')
        nav_parts.append("<ul>")
        for label, _src, out in entries:
            current = ' class="active" aria-current="page"' if out == page.out else ""
            nav_parts.append(f'<li><a href="{rel_url(page.out, out)}"{current}>{esc(label)}</a></li>')
        nav_parts.append("</ul>")

    toc = ""
    if len(page.headings) >= 2:
        items = "\n".join(
            f'<li class="l{level}"><a href="#{hid}">{esc(text)}</a></li>' for level, hid, text in page.headings
        )
        toc = f'<div class="title">On this page</div>\n<ul>\n{items}\n</ul>'

    pager = ""
    if prev_page:
        pager += (f'<a class="prev" href="{rel_url(page.out, prev_page.out)}">'
                  f'<span class="dir">← Previous</span>{esc(prev_page.label)}</a>')
    if next_page:
        pager += (f'<a class="next" href="{rel_url(page.out, next_page.out)}">'
                  f'<span class="dir">Next →</span>{esc(next_page.label)}</a>')

    return f"""<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>{esc(page.title)} · Glass docs</title>
<link rel="stylesheet" href="{root}assets/style.css">
<script>{THEME_BOOT}</script>
</head>
<body>
<header class="topbar">
  <button class="icon-btn menu-toggle" type="button" aria-label="Toggle navigation">☰</button>
  <a class="brand" href="{root}index.html">Glass</a>
  <span class="badge">v0.1 design draft</span>
  <div class="search">
    <input type="search" placeholder="Search the docs   ( / )" aria-label="Search the docs" autocomplete="off">
    <div class="results" hidden></div>
  </div>
  <button class="icon-btn theme-toggle" type="button" aria-label="Toggle dark mode" title="Toggle dark mode">
    <svg width="16" height="16" viewBox="0 0 16 16" aria-hidden="true"><circle cx="8" cy="8" r="6.5" fill="none" stroke="currentColor" stroke-width="1.5"/><path d="M8 1.5a6.5 6.5 0 0 1 0 13z" fill="currentColor"/></svg>
  </button>
</header>
<div class="layout">
  <nav class="sidebar" aria-label="Documentation">
{chr(10).join(nav_parts)}
  </nav>
  <main>
    <article>
{page.content}
    </article>
    <nav class="pager" aria-label="Previous and next page">{pager}</nav>
    <footer class="foot">Generated from <code>{esc(page.src)}</code> by <code>tools/build_docs.py</code></footer>
  </main>
  <aside class="toc">
{toc}
  </aside>
</div>
<script>window.GLASS_ROOT = "{root}";</script>
<script src="{root}assets/search-index.js"></script>
<script src="{root}assets/site.js"></script>
</body>
</html>
"""


# --------------------------------------------------------------------------
# Build
# --------------------------------------------------------------------------

def build(out_dir: Path) -> tuple[list[Page], list[str]]:
    nav = site_map()
    pages = [Page(label, src, out, section) for section, entries in nav for label, src, out in entries]
    out_by_src = {p.src: p.out for p in pages}
    for p in pages:
        p.render(out_by_src)

    ids_by_out = {p.out: p.ids for p in pages}
    problems = []
    for p in pages:
        problems += [f"{p.src}: {w}" for w in p.warnings]
        for target_out, frag, url in p.anchor_refs:
            if frag not in ids_by_out.get(target_out, set()):
                problems.append(f"{p.src}: link to a missing anchor: {url}")

    if out_dir.exists():
        if not (out_dir / SITE_MARKER).exists():
            sys.exit(f"refusing to overwrite {out_dir}: it wasn't created by this script")
        shutil.rmtree(out_dir)
    (out_dir / "assets").mkdir(parents=True)
    (out_dir / SITE_MARKER).write_text("Generated by tools/build_docs.py; safe to delete.\n")
    for asset in ASSETS.iterdir():
        shutil.copy(asset, out_dir / "assets" / asset.name)

    search = []
    for k, p in enumerate(pages):
        prev_page = pages[k - 1] if k > 0 else None
        next_page = pages[k + 1] if k + 1 < len(pages) else None
        dest = out_dir / p.out
        dest.parent.mkdir(parents=True, exist_ok=True)
        dest.write_text(page_html(p, nav, prev_page, next_page), encoding="utf-8")
        search += p.search_entries()
    index = json.dumps(search, ensure_ascii=False, separators=(",", ":"))
    (out_dir / "assets" / "search-index.js").write_text(f"window.GLASS_SEARCH = {index};\n", encoding="utf-8")
    return pages, problems


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    parser.add_argument("--out", type=Path, default=ROOT / "site", help="output directory (default: site/)")
    args = parser.parse_args()
    pages, problems = build(args.out.resolve())
    print(f"Built {len(pages)} pages into {args.out}")
    print(f"Open {(args.out / 'index.html').resolve()} in a browser.")
    for problem in problems:
        print(f"warning: {problem}", file=sys.stderr)
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main())
