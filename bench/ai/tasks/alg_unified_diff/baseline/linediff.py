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


NO_NEWLINE = "\\ No newline at end of file"


def diff_lines(a: list[str], b: list[str]) -> list[Edit]:
    """An edit script that turns `a` into `b`, chosen as the rules describe."""
    return _script(a, b, None)


def _script(a: list[str], b: list[str], context: int | None) -> list[Edit]:
    """The common prefix and suffix kept, then the best middle script; with a context, fewer
    hunks matter right after more keeps."""
    n, m = len(a), len(b)
    prefix = 0
    while prefix < n and prefix < m and a[prefix] == b[prefix]:
        prefix += 1
    suffix = 0
    while suffix < n - prefix and suffix < m - prefix and a[n - 1 - suffix] == b[m - 1 - suffix]:
        suffix += 1
    mid_a = a[prefix:n - suffix]
    mid_b = b[prefix:m - suffix]
    edits = [Edit("keep", line) for line in a[:prefix]]
    edits += _middle(mid_a, mid_b, context)
    edits += [Edit("keep", line) for line in a[n - suffix:]]
    return edits


def _middle(a: list[str], b: list[str], context: int | None) -> list[Edit]:
    """The best script for the middle part: most keeps, then (with a context) fewest hunks, then
    fewest changes, then kind order."""
    n, m = len(a), len(b)
    # States: 0 before any change, 1 right after a Delete or Insert, and 1 + g after g keeps that
    # follow a change, with g capped at `cap` (which then means "more than 2 * context").
    cap = 1 if context is None else min(2 * context + 1, min(n, m) + 1)

    def after_keep(state: int) -> int:
        return 0 if state == 0 else min(state + 1, 1 + cap)

    def change_cost(state: int) -> tuple[int, int]:
        """The hunks and changes that a Delete or Insert starts in `state`."""
        if state == 1:
            return 0, 0
        new_hunk = context is not None and (state == 0 or state - 1 > 2 * context)
        return (1 if new_hunk else 0), 1

    # best[state][i][j]: the best (keeps, -hunks, -changes) for a[i:] and b[j:].
    best = [[[(0, 0, 0)] * (m + 1) for _ in range(n + 1)] for _ in range(2 + cap)]

    def options(state: int, i: int, j: int) -> list[tuple[tuple[int, int, int], str]]:
        out = []
        if i < n and j < m and a[i] == b[j]:
            keeps, hunks, changes = best[after_keep(state)][i + 1][j + 1]
            out.append(((keeps + 1, hunks, changes), "keep"))
        new_hunks, new_changes = change_cost(state)
        if i < n:
            keeps, hunks, changes = best[1][i + 1][j]
            out.append(((keeps, hunks - new_hunks, changes - new_changes), "delete"))
        if j < m:
            keeps, hunks, changes = best[1][i][j + 1]
            out.append(((keeps, hunks - new_hunks, changes - new_changes), "insert"))
        return out

    for i in range(n, -1, -1):
        for j in range(m, -1, -1):
            if i < n or j < m:
                for state in range(2 + cap):
                    best[state][i][j] = max(score for score, _ in options(state, i, j))
    edits = []
    i = j = state = 0
    while i < n or j < m:
        # The smallest kind that still allows the best score.
        kind = next(kind for score, kind in options(state, i, j) if score == best[state][i][j])
        if kind == "keep":
            edits.append(Edit("keep", a[i]))
            i, j, state = i + 1, j + 1, after_keep(state)
        elif kind == "delete":
            edits.append(Edit("delete", a[i]))
            i, state = i + 1, 1
        else:
            edits.append(Edit("insert", b[j]))
            j, state = j + 1, 1
    return edits


def _split(text: str) -> list[str]:
    """The lines of `text`, each keeping its "\n"; the last may lack one."""
    lines = text.split("\n")
    out = [line + "\n" for line in lines[:-1]]
    if lines[-1] != "":
        out.append(lines[-1])
    return out


def _range(before: int, count: int) -> str:
    """A header range; `before` is the number of lines before the hunk."""
    start = before + 1 if count > 0 else before
    return f"{start}" if count == 1 else f"{start},{count}"


def _is_heading(line: str) -> bool:
    first = line[:1]
    return first != "" and ("a" <= first <= "z" or "A" <= first <= "Z" or first in "_$")


def _heading(old_lines: list[str], before: int) -> str:
    """" " and the last heading line among the first `before` old lines, or "" if there is none."""
    for line in reversed(old_lines[:before]):
        if _is_heading(line):
            text = line[:-1] if line.endswith("\n") else line
            return " " + text[:40]
    return ""


def unified(old_name: str, new_name: str, old_text: str, new_text: str, context: int) -> str:
    """A unified diff from `old_text` to `new_text`, or "" if they are equal."""
    old_lines = _split(old_text)
    edits = _script(old_lines, _split(new_text), context)
    changes = []  # [start, end) index ranges of maximal runs of non-keep edits
    k = 0
    while k < len(edits):
        if edits[k].kind == "keep":
            k += 1
            continue
        start = k
        while k < len(edits) and edits[k].kind != "keep":
            k += 1
        changes.append([start, k])
    if not changes:
        return ""
    groups = [changes[0][:]]
    for start, end in changes[1:]:
        if start - groups[-1][1] <= 2 * context:
            groups[-1][1] = end
        else:
            groups.append([start, end])
    # Old and new line counts before each edit index.
    old_before = [0] * (len(edits) + 1)
    new_before = [0] * (len(edits) + 1)
    for idx, e in enumerate(edits):
        old_before[idx + 1] = old_before[idx] + (e.kind != "insert")
        new_before[idx + 1] = new_before[idx] + (e.kind != "delete")
    out = [f"--- {old_name}\n", f"+++ {new_name}\n"]
    for start, end in groups:
        lo = max(0, start - context)
        hi = min(len(edits), end + context)
        old_range = _range(old_before[lo], old_before[hi] - old_before[lo])
        new_range = _range(new_before[lo], new_before[hi] - new_before[lo])
        out.append(f"@@ -{old_range} +{new_range} @@{_heading(old_lines, old_before[lo])}\n")
        for e in edits[lo:hi]:
            mark = {"keep": " ", "delete": "-", "insert": "+"}[e.kind]
            if e.line.endswith("\n"):
                out.append(mark + e.line)
            else:
                out.append(mark + e.line + "\n" + NO_NEWLINE + "\n")
    return "".join(out)


def _parse_range(text: str) -> tuple[int, int] | None:
    parts = text.split(",")
    if len(parts) > 2 or not all(p and all("0" <= c <= "9" for c in p) for p in parts):
        return None
    start = int(parts[0])
    count = int(parts[1]) if len(parts) == 2 else 1
    return start, count


def _parse_hunk_header(line: str) -> tuple[int, int, int, int] | None:
    if not line.startswith("@@ -"):
        return None
    end = line.find(" @@", 4)
    if end < 0 or (len(line) > end + 3 and line[end + 3] != " "):
        return None
    pieces = line[4:end].split(" +")
    if len(pieces) != 2:
        return None
    old = _parse_range(pieces[0])
    new = _parse_range(pieces[1])
    if old is None or new is None:
        return None
    return old + new


class _Hunk:
    def __init__(self, number, header):
        self.number = number
        self.old_start, self.old_count, self.new_start, self.new_count = header
        self.old_lines: list[str] = []
        self.new_lines: list[str] = []
        self.context = 0  # context lines, which are in both lists


def _read_patch(lines: list[str]) -> list[tuple[str, list[_Hunk]]]:
    """The file sections of a patch (its lines without "\n"); raises PatchError for syntax problems."""
    sections = []
    k = 0
    number = 0
    while True:
        # A file section: "--- ", "+++ ", then one or more hunks.
        if k >= len(lines) or not lines[k].startswith("--- "):
            raise PatchError("bad_header", line=k + 1)
        if k + 1 >= len(lines) or not lines[k + 1].startswith("+++ "):
            raise PatchError("bad_header", line=k + 2)
        name = lines[k + 1][4:]
        k += 2
        hunks = []
        while True:
            header = _parse_hunk_header(lines[k]) if k < len(lines) else None
            if header is None:
                raise PatchError("bad_header", line=k + 1)
            number += 1
            hunk = _Hunk(number, header)
            k += 1
            last = None  # where the previous body line went: (old?, new?), None after a marker
            while True:
                if len(hunk.old_lines) == hunk.old_count and len(hunk.new_lines) == hunk.new_count:
                    if k < len(lines) and lines[k].startswith("\\"):
                        if last is None:
                            raise PatchError("bad_line", line=k + 1)
                        _drop_newline(hunk, last)
                        k += 1
                    break
                if k >= len(lines) or lines[k].startswith("@@"):
                    raise PatchError("bad_count", hunk=number)
                line = lines[k]
                mark, content = line[:1], line[1:] + "\n"
                if mark == " ":
                    if len(hunk.old_lines) == hunk.old_count or len(hunk.new_lines) == hunk.new_count:
                        raise PatchError("bad_count", hunk=number)
                    hunk.old_lines.append(content)
                    hunk.new_lines.append(content)
                    hunk.context += 1
                    last = (True, True)
                elif mark == "-":
                    if len(hunk.old_lines) == hunk.old_count:
                        raise PatchError("bad_count", hunk=number)
                    hunk.old_lines.append(content)
                    last = (True, False)
                elif mark == "+":
                    if len(hunk.new_lines) == hunk.new_count:
                        raise PatchError("bad_count", hunk=number)
                    hunk.new_lines.append(content)
                    last = (False, True)
                elif mark == "\\" and last is not None:
                    _drop_newline(hunk, last)
                    last = None
                else:
                    raise PatchError("bad_line", line=k + 1)
                k += 1
            hunks.append(hunk)
            if k >= len(lines):
                sections.append((name, hunks))
                return sections
            if lines[k].startswith("--- "):
                break
            if not lines[k].startswith("@@"):
                raise PatchError("bad_header", line=k + 1)
        sections.append((name, hunks))


def _drop_newline(hunk: _Hunk, last: tuple[bool, bool]) -> None:
    if last[0]:
        hunk.old_lines[-1] = hunk.old_lines[-1][:-1]
    if last[1]:
        hunk.new_lines[-1] = hunk.new_lines[-1][:-1]


def apply_patch(files: dict[str, str], patch: str) -> dict[str, str]:
    """Applies a unified diff to `files`, returning the new files; raises PatchError."""
    result = dict(files)
    if patch == "":
        return result
    lines = [line[:-1] if line.endswith("\n") else line for line in _split(patch)]
    for name, hunks in _read_patch(lines):
        original = _split(result.get(name, ""))
        out: list[str] = []
        next_line = 1  # first original line not yet copied
        shift = 0
        for hunk in hunks:
            first = hunk.old_start if hunk.old_count > 0 else hunk.old_start + 1
            landing = first + shift
            expected_new = landing if hunk.new_count > 0 else landing - 1
            if (
                first < next_line
                or first + hunk.old_count - 1 > len(original)
                or hunk.new_start != expected_new
            ):
                raise PatchError("bad_range", hunk=hunk.number)
            for offset, line in enumerate(hunk.old_lines):
                if original[first - 1 + offset] != line:
                    raise PatchError("mismatch", hunk=hunk.number, line=first + offset)
            out += original[next_line - 1:first - 1]
            out += hunk.new_lines
            next_line = first + hunk.old_count
            shift += hunk.new_count - hunk.old_count
        out += original[next_line - 1:]
        result[name] = "".join(out)
    return result


def _plural(count: int, word: str) -> str:
    return f"{count} {word}" if count == 1 else f"{count} {word}s"


def diffstat(patch: str, width: int) -> str:
    """A line per file of `patch` with its changed lines and a bar, then a total; raises PatchError."""
    if patch == "":
        return ""
    lines = [line[:-1] if line.endswith("\n") else line for line in _split(patch)]
    counts: dict[str, list[int]] = {}  # name -> [insertions, deletions], in order of appearance
    for name, hunks in _read_patch(lines):
        entry = counts.setdefault(name, [0, 0])
        for hunk in hunks:
            entry[0] += hunk.new_count - hunk.context
            entry[1] += hunk.old_count - hunk.context
    longest = max(len(name) for name in counts)
    most = max(insertions + deletions for insertions, deletions in counts.values())
    digits = len(str(most))

    def scaled(count: int) -> int:
        if most <= width or count == 0:
            return count
        # count * width / most, rounded half up, but at least 1.
        return max(1, (2 * count * width + most) // (2 * most))

    out = []
    for name, (insertions, deletions) in counts.items():
        line = f" {name.ljust(longest)} | {str(insertions + deletions).rjust(digits)}"
        bar = "+" * scaled(insertions) + "-" * scaled(deletions)
        out.append(line + (" " + bar if bar else "") + "\n")
    insertions = sum(entry[0] for entry in counts.values())
    deletions = sum(entry[1] for entry in counts.values())
    summary = f" {_plural(len(counts), 'file')} changed"
    if insertions > 0 or deletions == 0:
        summary += f", {_plural(insertions, 'insertion')}(+)"
    if deletions > 0 or insertions == 0:
        summary += f", {_plural(deletions, 'deletion')}(-)"
    out.append(summary + "\n")
    return "".join(out)
