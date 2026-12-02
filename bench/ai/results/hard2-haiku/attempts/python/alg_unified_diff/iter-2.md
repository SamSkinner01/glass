```python path=linediff.py
import re
from dataclasses import dataclass


@dataclass(frozen=True)
class Edit:
    """One step of an edit script. kind is "keep", "delete" or "insert"."""
    kind: str
    line: str


class PatchError(Exception):
    """Why a patch couldn't be applied.

    kind is "bad_header" or "bad_line" (line is a patch line number),
    "bad_count" or "bad_range" (hunk is set),
    or "mismatch" (hunk is set, and line is a line number of the text).
    Patch lines, hunks and text lines are numbered from 1. Unused attributes are None.
    """

    def __init__(self, kind: str, hunk: int | None = None, line: int | None = None):
        super().__init__(kind, hunk, line)
        self.kind = kind
        self.hunk = hunk
        self.line = line


# Modes of the search for the edit script: no change yet, inside a change, or 1 + r after a
# change, where r is the number of keeps since it ended (capped).
_NONE = 0
_IN = 1
_HEADING_START = re.compile(r"[A-Za-z_$]")
_HUNK_HEADER = re.compile(r"@@ -([0-9]+)(?:,([0-9]+))? \+([0-9]+)(?:,([0-9]+))? @@(?: .*)?")


def diff_lines(a: list[str], b: list[str]) -> list[Edit]:
    """The edit script that turns `a` into `b`, as described under "Diffing lines"."""
    return _script(a, b, None)


def unified(old_name: str, new_name: str, old_text: str, new_text: str, context: int) -> str:
    """A unified diff from `old_text` to `new_text`, or "" if they are equal."""
    if old_text == new_text:
        return ""
    script = _script(_lines(old_text), _lines(new_text), context)
    old_lines = [e.line for e in script if e.kind != "insert"]
    before_old = [0]
    before_new = [0]
    for e in script:
        before_old.append(before_old[-1] + (e.kind != "insert"))
        before_new.append(before_new[-1] + (e.kind != "delete"))
    out = [f"--- {old_name}\n", f"+++ {new_name}\n"]
    marks = {"keep": " ", "delete": "-", "insert": "+"}
    for hs, he in _hunk_ranges(script, context):
        bo = before_old[hs]
        bn = before_new[hs]
        co = before_old[he] - bo
        cn = before_new[he] - bn
        header = f"@@ -{_span(bo, co)} +{_span(bn, cn)} @@"
        heading = _heading(old_lines[:bo])
        if heading:
            header += " " + heading
        out.append(header + "\n")
        for e in script[hs:he]:
            if e.line.endswith("\n"):
                out.append(marks[e.kind] + e.line[:-1] + "\n")
            else:
                out.append(marks[e.kind] + e.line + "\n\\ No newline at end of file\n")
    return "".join(out)


def apply_patch(files: dict[str, str], patch: str) -> dict[str, str]:
    """Applies a unified diff to `files` (file name to text) and returns the files afterwards,
    as a new dict; raises PatchError."""
    result = dict(files)
    if patch == "":
        return result
    for name, hunks in _parse(patch):
        result[name] = _apply_section(result.get(name, ""), hunks)
    return result


def diffstat(patch: str, width: int) -> str:
    """A summary of the files `patch` changes, as described under "Patch statistics";
    raises PatchError."""
    if patch == "":
        return ""
    stats: dict[str, list[int]] = {}
    for name, hunks in _parse(patch):
        counts = stats.setdefault(name, [0, 0])
        for _no, _start, _count, _new_start, _new_count, body in hunks:
            for kind, _text, _nl in body:
                if kind == "+":
                    counts[0] += 1
                elif kind == "-":
                    counts[1] += 1
    names = list(stats)
    name_width = max(len(name) for name in names)
    biggest = max(ins + dele for ins, dele in stats.values())
    digits = len(str(biggest))
    out = []
    for name in names:
        ins, dele = stats[name]
        total = ins + dele
        if biggest <= width:
            p, q = ins, dele
        else:
            p, q = _scale(ins, width, biggest), _scale(dele, width, biggest)
        bar = "+" * p + "-" * q
        line = f" {name.ljust(name_width)} | {str(total).rjust(digits)}"
        if bar:
            line += " " + bar
        out.append(line + "\n")
    files = len(names)
    total_ins = sum(v[0] for v in stats.values())
    total_del = sum(v[1] for v in stats.values())
    summary = f" {files} file{'' if files == 1 else 's'} changed"
    if not (total_ins == 0 and total_del != 0):
        summary += f", {total_ins} insertion{'' if total_ins == 1 else 's'}(+)"
    if not (total_del == 0 and total_ins != 0):
        summary += f", {total_del} deletion{'' if total_del == 1 else 's'}(-)"
    out.append(summary + "\n")
    return "".join(out)


# ----------------------------------------------------------------------------------------------
# Text lines and the edit script


def _lines(text: str) -> list[str]:
    """The lines of a text, each with its newline, except a last line that has none."""
    parts = text.split("\n")
    out = [p + "\n" for p in parts[:-1]]
    if parts[-1]:
        out.append(parts[-1])
    return out


def _plain_lines(text: str) -> list[str]:
    """The lines of a patch, without their newlines."""
    parts = text.split("\n")
    if parts[-1] == "":
        parts.pop()
    return parts


def _script(a: list[str], b: list[str], ctx: int | None) -> list[Edit]:
    """The edit script for two lists of lines: the common prefix and suffix are kept, and the
    middle is found by _middle. ctx None means the rule about hunks does not apply."""
    p = 0
    while p < len(a) and p < len(b) and a[p] == b[p]:
        p += 1
    s = 0
    while s < len(a) - p and s < len(b) - p and a[len(a) - 1 - s] == b[len(b) - 1 - s]:
        s += 1
    middle = _middle(a[p:len(a) - s], b[p:len(b) - s], ctx)
    return ([Edit("keep", x) for x in a[:p]] + middle
            + [Edit("keep", x) for x in a[len(a) - s:]])


def _trans(mode: int, keep: bool, ctx: int | None, cap: int) -> tuple[int, int, int]:
    """The mode after one edit, and what the edit starts: (mode, hunks, changes)."""
    if keep:
        if mode == _IN:
            return (_NONE if ctx is None else 2), 0, 0
        if mode == _NONE or ctx is None:
            return _NONE, 0, 0
        return 1 + min(mode, cap), 0, 0
    if mode == _IN:
        return _IN, 0, 0
    if mode == _NONE:
        return _IN, (0 if ctx is None else 1), 1
    gap = mode - 1
    return _IN, (1 if ctx is not None and gap > 2 * ctx else 0), 1


def _middle(a: list[str], b: list[str], ctx: int | None) -> list[Edit]:
    """The edit script for the middle of two texts, with the rules of "Diffing lines" (and of
    "Choosing the script" when ctx is given). Each kind is a digit: keep 0, delete 1, insert 2,
    so comparing two strings of digits compares two scripts in kind order."""
    n, m = len(a), len(b)
    cap = 1 if ctx is None else 2 * ctx + 1
    width = cap + 2
    # table[i][j][mode] is the best (-keeps, hunks, changes, kinds) for a[i:], b[j:].
    table = [[None] * (m + 1) for _ in range(n + 1)]
    for i in range(n, -1, -1):
        for j in range(m, -1, -1):
            row = [None] * width
            for mode in range(width):
                if i == n and j == m:
                    row[mode] = (0, 0, 0, "")
                    continue
                options = []
                if i < n and j < m and a[i] == b[j]:
                    nm, hunks, changes = _trans(mode, True, ctx, cap)
                    k = table[i + 1][j + 1][nm]
                    options.append((k[0] - 1, k[1] + hunks, k[2] + changes, "0" + k[3]))
                if i < n:
                    nm, hunks, changes = _trans(mode, False, ctx, cap)
                    k = table[i + 1][j][nm]
                    options.append((k[0], k[1] + hunks, k[2] + changes, "1" + k[3]))
                if j < m:
                    nm, hunks, changes = _trans(mode, False, ctx, cap)
                    k = table[i][j + 1][nm]
                    options.append((k[0], k[1] + hunks, k[2] + changes, "2" + k[3]))
                row[mode] = min(options)
            table[i][j] = row
    out: list[Edit] = []
    i = 0
    j = 0
    mode = _NONE
    for code in table[0][0][_NONE][3]:
        if code == "0":
            out.append(Edit("keep", a[i]))
            mode = _trans(mode, True, ctx, cap)[0]
            i += 1
            j += 1
        elif code == "1":
            out.append(Edit("delete", a[i]))
            mode = _trans(mode, False, ctx, cap)[0]
            i += 1
        else:
            out.append(Edit("insert", b[j]))
            mode = _trans(mode, False, ctx, cap)[0]
            j += 1
    return out


def _hunk_ranges(script: list[Edit], context: int) -> list[tuple[int, int]]:
    """The hunks of a script, as ranges [start, end) of its edits."""
    changes = []
    i = 0
    while i < len(script):
        if script[i].kind == "keep":
            i += 1
            continue
        j = i
        while j < len(script) and script[j].kind != "keep":
            j += 1
        changes.append([i, j])
        i = j
    groups: list[list[int]] = []
    for start, end in changes:
        if groups and start - groups[-1][1] <= 2 * context:
            groups[-1][1] = end
        else:
            groups.append([start, end])
    n = len(script)
    return [(max(0, s - context), min(n, e + context)) for s, e in groups]


def _span(before: int, count: int) -> str:
    """The range of a hunk header for a text: start,count, or just start, or before,0."""
    if count == 0:
        return f"{before},0"
    if count == 1:
        return str(before + 1)
    return f"{before + 1},{count}"


def _heading(old_before: list[str]) -> str:
    """The last old line before a hunk that starts with a letter, _ or $, cut to 40 characters."""
    for line in reversed(old_before):
        if _HEADING_START.match(line):
            text = line[:-1] if line.endswith("\n") else line
            return text[:40]
    return ""


# ----------------------------------------------------------------------------------------------
# Reading and applying patches


def _parse(patch: str) -> list[tuple[str, list[tuple]]]:
    """The file sections of a patch: (file name, hunks). A hunk is (number, start, count,
    new start, new count, body), and a body line is [kind, text, has newline]."""
    lines = _plain_lines(patch)
    sections = []
    hunk_no = 0
    i = 0
    while i < len(lines):
        if not lines[i].startswith("--- "):
            raise PatchError("bad_header", line=i + 1)
        i += 1
        if i >= len(lines) or not lines[i].startswith("+++ "):
            raise PatchError("bad_header", line=i + 1)
        name = lines[i][4:]
        i += 1
        if i >= len(lines) or not lines[i].startswith("@@"):
            raise PatchError("bad_header", line=i + 1)
        hunks = []
        while i < len(lines) and lines[i].startswith("@@"):
            hunk_no += 1
            m = _HUNK_HEADER.fullmatch(lines[i])
            if m is None:
                raise PatchError("bad_header", line=i + 1)
            start = int(m.group(1))
            count = int(m.group(2)) if m.group(2) is not None else 1
            new_start = int(m.group(3))
            new_count = int(m.group(4)) if m.group(4) is not None else 1
            i += 1
            body, i = _read_body(lines, i, count, new_count, hunk_no)
            hunks.append((hunk_no, start, count, new_start, new_count, body))
        sections.append((name, hunks))
    return sections


def _read_body(lines: list[str], i: int, old_count: int, new_count: int, hunk_no: int):
    """The body of a hunk, from line index i. Returns the body and the index after it."""
    body: list[list] = []
    old_seen = 0
    new_seen = 0
    last_content = False
    while old_seen != old_count or new_seen != new_count:
        if i >= len(lines) or lines[i].startswith("@@"):
            raise PatchError("bad_count", hunk=hunk_no)
        line = lines[i]
        if line.startswith("\\"):
            if not last_content:
                raise PatchError("bad_line", line=i + 1)
            body[-1][2] = False
            last_content = False
        else:
            kind = line[:1]
            if kind == " ":
                if old_seen == old_count or new_seen == new_count:
                    raise PatchError("bad_count", hunk=hunk_no)
                old_seen += 1
                new_seen += 1
            elif kind == "-":
                if old_seen == old_count:
                    raise PatchError("bad_count", hunk=hunk_no)
                old_seen += 1
            elif kind == "+":
                if new_seen == new_count:
                    raise PatchError("bad_count", hunk=hunk_no)
                new_seen += 1
            else:
                raise PatchError("bad_line", line=i + 1)
            body.append([kind, line[1:], True])
            last_content = True
        i += 1
    # After a complete body, one "\" line may still belong to its last line. A second one
    # doesn't: it is left for the headers, which reject it.
    if i < len(lines) and lines[i].startswith("\\"):
        if not last_content:
            raise PatchError("bad_line", line=i + 1)
        body[-1][2] = False
        i += 1
    return body, i


def _apply_section(text: str, hunks: list[tuple]) -> str:
    """The text with the hunks of one file section applied."""
    orig = _lines(text)
    out: list[str] = []
    nxt = 1
    delta = 0
    for hunk_no, start, count, new_start, new_count, body in hunks:
        pos = start if count > 0 else start + 1
        if pos < nxt or pos + count - 1 > len(orig):
            raise PatchError("bad_range", hunk=hunk_no)
        want_new = pos + delta if new_count > 0 else pos + delta - 1
        if new_start != want_new:
            raise PatchError("bad_range", hunk=hunk_no)
        old = [t + ("\n" if nl else "") for kind, t, nl in body if kind != "+"]
        for k, want in enumerate(old):
            if orig[pos - 1 + k] != want:
                raise PatchError("mismatch", hunk=hunk_no, line=pos + k)
        new = [t + ("\n" if nl else "") for kind, t, nl in body if kind != "-"]
        out.extend(orig[nxt - 1:pos - 1])
        out.extend(new)
        nxt = pos + count
        delta += new_count - count
    out.extend(orig[nxt - 1:])
    return "".join(out)


def _scale(x: int, width: int, biggest: int) -> int:
    """A bar length: x scaled to width, rounded half up, but at least 1 unless x is 0."""
    if x == 0:
        return 0
    q, r = divmod(x * width, biggest)
    rounded = q + (1 if 2 * r >= biggest else 0)
    return max(1, rounded)
```
