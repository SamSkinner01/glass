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


def _split(text: str) -> list[str]:
    if text == "":
        return []
    parts = text.split("\n")
    out = [p + "\n" for p in parts[:-1]]
    if parts[-1] != "":
        out.append(parts[-1])
    return out


def _middle(A: list[str], B: list[str], context: int | None) -> list[Edit]:
    n, m = len(A), len(B)
    L = n + m + 2
    hunk_mode = context is not None
    cap = 2 * context + 1 if hunk_mode else 1
    cap = min(cap, n + 1)
    NONE = cap + 1
    S = cap + 2
    KEEP = -(L * L)
    keep_next = [0] * S
    for s in range(S):
        keep_next[s] = NONE if s == NONE else min(s + 1, cap)
    cc = [0] * S
    for s in range(S):
        if s == 0:
            cc[s] = 0
        else:
            c = 1
            if hunk_mode and (s == NONE or s >= cap):
                c += L
            cc[s] = c
    best = [[None] * (m + 1) for _ in range(n + 1)]
    for i in range(n, -1, -1):
        bi = best[i]
        for j in range(m, -1, -1):
            if i == n and j == m:
                bi[j] = [0] * S
                continue
            dl = best[i + 1][j][0] if i < n else None
            ins = bi[j + 1][0] if j < m else None
            kp = best[i + 1][j + 1] if (i < n and j < m and A[i] == B[j]) else None
            row = [0] * S
            for s in range(S):
                v = None
                if kp is not None:
                    v = KEEP + kp[keep_next[s]]
                if dl is not None:
                    c = cc[s] + dl
                    if v is None or c < v:
                        v = c
                if ins is not None:
                    c = cc[s] + ins
                    if v is None or c < v:
                        v = c
                row[s] = v
            bi[j] = row
    out: list[Edit] = []
    i = j = 0
    s = NONE
    while i < n or j < m:
        cur = best[i][j][s]
        if i < n and j < m and A[i] == B[j] and KEEP + best[i + 1][j + 1][keep_next[s]] == cur:
            out.append(Edit("keep", A[i]))
            i += 1
            j += 1
            s = keep_next[s]
        elif i < n and cc[s] + best[i + 1][j][0] == cur:
            out.append(Edit("delete", A[i]))
            i += 1
            s = 0
        else:
            out.append(Edit("insert", B[j]))
            j += 1
            s = 0
    return out


def _script(a: list[str], b: list[str], context: int | None) -> list[Edit]:
    p = 0
    while p < len(a) and p < len(b) and a[p] == b[p]:
        p += 1
    s = 0
    while s < len(a) - p and s < len(b) - p and a[len(a) - 1 - s] == b[len(b) - 1 - s]:
        s += 1
    A = a[p:len(a) - s]
    B = b[p:len(b) - s]
    mid = _middle(A, B, context)
    return ([Edit("keep", x) for x in a[:p]] + mid
            + [Edit("keep", x) for x in a[len(a) - s:]])


def diff_lines(a: list[str], b: list[str]) -> list[Edit]:
    """The edit script that turns `a` into `b`, as described under "Diffing lines"."""
    return _script(list(a), list(b), None)


def _range(before: int, count: int) -> str:
    if count == 0:
        return f"{before},0"
    if count == 1:
        return f"{before + 1}"
    return f"{before + 1},{count}"


def _heading_ok(line: str) -> bool:
    if not line:
        return False
    c = line[0]
    return ("a" <= c <= "z") or ("A" <= c <= "Z") or c == "_" or c == "$"


def unified(old_name: str, new_name: str, old_text: str, new_text: str, context: int) -> str:
    """A unified diff from `old_text` to `new_text`, or "" if they are equal."""
    if old_text == new_text:
        return ""
    a = _split(old_text)
    b = _split(new_text)
    edits = _script(a, b, context)
    total = len(edits)
    old_before = [0] * (total + 1)
    new_before = [0] * (total + 1)
    for k, e in enumerate(edits):
        old_before[k + 1] = old_before[k] + (1 if e.kind != "insert" else 0)
        new_before[k + 1] = new_before[k] + (1 if e.kind != "delete" else 0)
    changes = []
    k = 0
    while k < total:
        if edits[k].kind != "keep":
            st = k
            while k < total and edits[k].kind != "keep":
                k += 1
            changes.append((st, k))
        else:
            k += 1
    groups: list[list[int]] = []
    for st, en in changes:
        if groups and st - groups[-1][1] <= 2 * context:
            groups[-1][1] = en
        else:
            groups.append([st, en])
    out = [f"--- {old_name}\n", f"+++ {new_name}\n"]
    for st, en in groups:
        lo = max(st - context, 0)
        hi = min(en + context, total)
        ob = old_before[lo]
        nb = new_before[lo]
        oc = old_before[hi] - ob
        nc = new_before[hi] - nb
        heading = ""
        for idx in range(ob - 1, -1, -1):
            if _heading_ok(a[idx]):
                h = a[idx]
                if h.endswith("\n"):
                    h = h[:-1]
                heading = h[:40]
                break
        header = f"@@ -{_range(ob, oc)} +{_range(nb, nc)} @@"
        if heading:
            header += " " + heading
        out.append(header + "\n")
        for e in edits[lo:hi]:
            mark = " " if e.kind == "keep" else ("-" if e.kind == "delete" else "+")
            if e.line.endswith("\n"):
                out.append(mark + e.line[:-1] + "\n")
            else:
                out.append(mark + e.line + "\n")
                out.append("\\ No newline at end of file\n")
    return "".join(out)


_HEADER_RE = re.compile(r"@@ -([0-9]+)(?:,([0-9]+))? \+([0-9]+)(?:,([0-9]+))? @@(?: .*)?", re.DOTALL)


def _parse(patch: str):
    """Returns a list of sections (name, hunks); a hunk is a dict."""
    raw = _split(patch)
    lines = [x[:-1] if x.endswith("\n") else x for x in raw]
    n = len(lines)
    sections = []
    i = 0
    hunk_no = 0
    while True:
        # file header
        if i >= n or not lines[i].startswith("--- "):
            raise PatchError("bad_header", line=i + 1)
        if i + 1 >= n or not lines[i + 1].startswith("+++ "):
            raise PatchError("bad_header", line=i + 2)
        name = lines[i + 1][4:]
        i += 2
        hunks = []
        while True:
            if i >= n:
                raise PatchError("bad_header", line=i + 1)
            mt = _HEADER_RE.fullmatch(lines[i])
            if mt is None:
                raise PatchError("bad_header", line=i + 1)
            hunk_no += 1
            S = int(mt.group(1))
            C = 1 if mt.group(2) is None else int(mt.group(2))
            T = int(mt.group(3))
            N = 1 if mt.group(4) is None else int(mt.group(4))
            i += 1
            body = []  # [kind, text, has_newline]
            olds = news = 0
            last_marker = False
            while True:
                complete = olds == C and news == N
                if complete:
                    if i < n and lines[i].startswith("\\"):
                        if not body or last_marker:
                            raise PatchError("bad_line", line=i + 1)
                        body[-1][2] = False
                        i += 1
                    break
                if i >= n:
                    raise PatchError("bad_count", hunk=hunk_no)
                line = lines[i]
                if line.startswith("@@"):
                    raise PatchError("bad_count", hunk=hunk_no)
                c0 = line[:1]
                if c0 == " ":
                    if olds >= C or news >= N:
                        raise PatchError("bad_count", hunk=hunk_no)
                    body.append([" ", line[1:], True])
                    olds += 1
                    news += 1
                    last_marker = False
                elif c0 == "-":
                    if olds >= C:
                        raise PatchError("bad_count", hunk=hunk_no)
                    body.append(["-", line[1:], True])
                    olds += 1
                    last_marker = False
                elif c0 == "+":
                    if news >= N:
                        raise PatchError("bad_count", hunk=hunk_no)
                    body.append(["+", line[1:], True])
                    news += 1
                    last_marker = False
                elif c0 == "\\":
                    if not body or last_marker:
                        raise PatchError("bad_line", line=i + 1)
                    body[-1][2] = False
                    last_marker = True
                else:
                    raise PatchError("bad_line", line=i + 1)
                i += 1
            old_lines = [(t, nl) for k, t, nl in body if k != "+"]
            new_lines = [t + ("\n" if nl else "") for k, t, nl in body if k != "-"]
            hunks.append({
                "no": hunk_no, "S": S, "C": C, "T": T, "N": N,
                "old": old_lines, "new": new_lines,
                "ins": sum(1 for k, _, _ in body if k == "+"),
                "dels": sum(1 for k, _, _ in body if k == "-"),
            })
            if i >= n:
                sections.append((name, hunks))
                return sections
            if lines[i].startswith("@@"):
                continue
            if lines[i].startswith("--- "):
                sections.append((name, hunks))
                break
            raise PatchError("bad_header", line=i + 1)


def apply_patch(files: dict[str, str], patch: str) -> dict[str, str]:
    """Applies a unified diff to `files` (file name to text) and returns the files afterwards,
    as a new dict; raises PatchError."""
    result = dict(files)
    if patch == "":
        return result
    sections = _parse(patch)
    for name, hunks in sections:
        text = result.get(name, "")
        lines = _split(text)
        out: list[str] = []
        ptr = 0
        E = 1
        D = 0
        for h in hunks:
            S, C, T, N = h["S"], h["C"], h["T"], h["N"]
            P = S if C > 0 else S + 1
            if P < E or P + C - 1 > len(lines):
                raise PatchError("bad_range", hunk=h["no"])
            want = P + D if N > 0 else P + D - 1
            if T != want:
                raise PatchError("bad_range", hunk=h["no"])
            for k, (t, nl) in enumerate(h["old"]):
                if lines[P - 1 + k] != t + ("\n" if nl else ""):
                    raise PatchError("mismatch", hunk=h["no"], line=P + k)
            out.extend(lines[ptr:P - 1])
            out.extend(h["new"])
            ptr = P - 1 + C
            E = P + C
            D += N - C
        out.extend(lines[ptr:])
        result[name] = "".join(out)
    return result


def diffstat(patch: str, width: int) -> str:
    """A summary of the files `patch` changes, as described under "Patch statistics";
    raises PatchError."""
    if patch == "":
        return ""
    sections = _parse(patch)
    stats: dict[str, list[int]] = {}
    for name, hunks in sections:
        st = stats.setdefault(name, [0, 0])
        for h in hunks:
            st[0] += h["ins"]
            st[1] += h["dels"]
    names = list(stats)
    maxlen = max(len(x) for x in names)
    M = max(v[0] + v[1] for v in stats.values())
    digits = len(str(M))

    def scale(x: int) -> int:
        if x == 0:
            return 0
        return max(1, (2 * x * width + M) // (2 * M))

    out = []
    for name in names:
        ins, dels = stats[name]
        if M <= width:
            p, q = ins, dels
        else:
            p, q = scale(ins), scale(dels)
        bar = "+" * p + "-" * q
        line = " " + name.ljust(maxlen) + " | " + str(ins + dels).rjust(digits)
        if bar:
            line += " " + bar
        out.append(line + "\n")
    X = sum(v[0] for v in stats.values())
    Y = sum(v[1] for v in stats.values())
    nf = len(names)
    summary = f" {nf} file{'' if nf == 1 else 's'} changed"
    if not (X == 0 and Y != 0):
        summary += f", {X} insertion{'' if X == 1 else 's'}(+)"
    if not (Y == 0 and X != 0):
        summary += f", {Y} deletion{'' if Y == 1 else 's'}(-)"
    out.append(summary + "\n")
    return "".join(out)
```
