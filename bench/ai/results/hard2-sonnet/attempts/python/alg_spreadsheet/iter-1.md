```python path=sheet.py
import re
import sys
from dataclasses import dataclass

sys.setrecursionlimit(max(sys.getrecursionlimit(), 20000))


@dataclass(frozen=True)
class Num:
    """A number literal in units of 0.0001: 2.5 is Num(25000)."""
    units: int


@dataclass(frozen=True)
class Str:
    """A string literal, with "" already turned into "."""
    text: str


@dataclass(frozen=True)
class Ref:
    """A cell reference, normalized: b07 is Ref("B7")."""
    cell: str


@dataclass(frozen=True)
class Range:
    """first:last, both corners normalized, in the order written."""
    first: str
    last: str


@dataclass(frozen=True)
class Neg:
    """Unary minus."""
    operand: "Expr"


@dataclass(frozen=True)
class Percent:
    """Postfix %."""
    operand: "Expr"


@dataclass(frozen=True)
class Binary:
    """op is one of + - * / ^ & = <> < <= > >=."""
    op: str
    left: "Expr"
    right: "Expr"


@dataclass(frozen=True)
class Call:
    """A function call; name is upper-cased."""
    name: str
    args: list["Expr"]


Expr = Num | Str | Ref | Range | Neg | Percent | Binary | Call

UNIT = 10000

_NUM_RE = re.compile(r"-?[0-9]+(?:\.[0-9]+)?")
_REF_RE = re.compile(r"([A-Za-z]+)([0-9]+)")
_CELL_RE = re.compile(r"([A-Z])([0-9]+)")


def _decimal_units(s: str) -> int:
    neg = s.startswith("-")
    if neg:
        s = s[1:]
    ip, _, fp = s.partition(".")
    units = int(ip) * UNIT + int((fp + "0000")[:4])
    if len(fp) > 4 and fp[4] >= "5":
        units += 1
    return -units if neg else units


def _number_from_text(s: str):
    if _NUM_RE.fullmatch(s):
        return _decimal_units(s)
    return None


def _rdiv(n: int, d: int) -> int:
    """n / d rounded half away from zero (d != 0)."""
    neg = (n < 0) != (d < 0)
    q, r = divmod(abs(n), abs(d))
    if 2 * r >= abs(d):
        q += 1
    return -q if neg else q


def _rmul(a: int, b: int) -> int:
    return _rdiv(a * b, UNIT)


def format_number(units: int) -> str:
    """The display form of a number given in units of 0.0001."""
    sign = "-" if units < 0 else ""
    ip, fp = divmod(abs(units), UNIT)
    s = str(ip)
    if fp:
        s += "." + f"{fp:04d}".rstrip("0")
    return sign + s


def _valid_cell(name: str):
    m = _CELL_RE.fullmatch(name)
    if not m:
        return None
    row = int(m.group(2))
    if 1 <= row <= 99:
        return (ord(m.group(1)) - 65, row)
    return None


def _cell_name(col: int, row: int) -> str:
    return chr(65 + col) + str(row)


# ---------------------------------------------------------------- parsing

class _Malformed(Exception):
    pass


def _is_letter(c: str) -> bool:
    return "a" <= c <= "z" or "A" <= c <= "Z"


def _is_digit(c: str) -> bool:
    return "0" <= c <= "9"


def _tokenize(text: str):
    toks = []
    i = 0
    n = len(text)
    while i < n:
        c = text[i]
        if c in " \t":
            i += 1
        elif _is_digit(c):
            j = i
            while j < n and _is_digit(text[j]):
                j += 1
            if j < n and text[j] == "." and j + 1 < n and _is_digit(text[j + 1]):
                j += 1
                while j < n and _is_digit(text[j]):
                    j += 1
            toks.append(("num", _decimal_units(text[i:j])))
            i = j
        elif c == '"':
            j = i + 1
            buf = []
            while True:
                if j >= n:
                    raise _Malformed()
                if text[j] == '"':
                    if j + 1 < n and text[j + 1] == '"':
                        buf.append('"')
                        j += 2
                        continue
                    j += 1
                    break
                buf.append(text[j])
                j += 1
            toks.append(("str", "".join(buf)))
            i = j
        elif _is_letter(c):
            j = i
            while j < n and (_is_letter(text[j]) or _is_digit(text[j])):
                j += 1
            word = text[i:j]
            k = j
            while k < n and text[k] in " \t":
                k += 1
            if k < n and text[k] == "(":
                toks.append(("func", word.upper()))
            else:
                m = _REF_RE.fullmatch(word)
                if not m:
                    raise _Malformed()
                toks.append(("ref", m.group(1).upper() + (m.group(2).lstrip("0") or "0")))
            i = j
        elif c in "<>":
            nxt = text[i + 1] if i + 1 < n else ""
            if c == "<" and nxt in (">", "="):
                toks.append(("op", c + nxt))
                i += 2
            elif c == ">" and nxt == "=":
                toks.append(("op", ">="))
                i += 2
            else:
                toks.append(("op", c))
                i += 1
        elif c in "+-*/^%&=(),:":
            toks.append(("op", c))
            i += 1
        else:
            raise _Malformed()
    return toks


class _Parser:
    def __init__(self, toks):
        self.toks = toks
        self.i = 0

    def peek(self):
        return self.toks[self.i] if self.i < len(self.toks) else (None, None)

    def is_op(self, *ops):
        k, v = self.peek()
        return k == "op" and v in ops

    def take(self):
        t = self.toks[self.i]
        self.i += 1
        return t

    def expect_op(self, op):
        if not self.is_op(op):
            raise _Malformed()
        self.i += 1

    def parse(self):
        e = self.comparison()
        if self.i != len(self.toks):
            raise _Malformed()
        return e

    def comparison(self):
        left = self.concat()
        while self.is_op("=", "<>", "<", "<=", ">", ">="):
            op = self.take()[1]
            left = Binary(op, left, self.concat())
        return left

    def concat(self):
        left = self.additive()
        while self.is_op("&"):
            self.take()
            left = Binary("&", left, self.additive())
        return left

    def additive(self):
        left = self.mul()
        while self.is_op("+", "-"):
            op = self.take()[1]
            left = Binary(op, left, self.mul())
        return left

    def mul(self):
        left = self.power()
        while self.is_op("*", "/"):
            op = self.take()[1]
            left = Binary(op, left, self.power())
        return left

    def power(self):
        left = self.percent()
        while self.is_op("^"):
            self.take()
            left = Binary("^", left, self.percent())
        return left

    def percent(self):
        e = self.unary()
        while self.is_op("%"):
            self.take()
            e = Percent(e)
        return e

    def unary(self):
        if self.is_op("-"):
            self.take()
            return Neg(self.unary())
        return self.primary()

    def primary(self):
        k, v = self.peek()
        if k is None:
            raise _Malformed()
        if k == "num":
            self.take()
            return Num(v)
        if k == "str":
            self.take()
            return Str(v)
        if k == "ref":
            self.take()
            if self.is_op(":"):
                self.take()
                k2, v2 = self.peek()
                if k2 != "ref":
                    raise _Malformed()
                self.take()
                return Range(v, v2)
            return Ref(v)
        if k == "func":
            self.take()
            self.expect_op("(")
            args = []
            if self.is_op(")"):
                self.take()
                return Call(v, args)
            args.append(self.comparison())
            while self.is_op(","):
                self.take()
                args.append(self.comparison())
            self.expect_op(")")
            return Call(v, args)
        if k == "op" and v == "(":
            self.take()
            e = self.comparison()
            self.expect_op(")")
            return e
        raise _Malformed()


def parse_formula(text: str) -> Expr | None:
    """Parses a formula's text (everything after the leading =); None if it is malformed."""
    try:
        return _Parser(_tokenize(text)).parse()
    except _Malformed:
        return None


# ---------------------------------------------------------------- values

class _Err:
    def __init__(self, code: str):
        self.code = code


DIV0 = _Err("#DIV/0!")
REF = _Err("#REF!")
NAME = _Err("#NAME?")
VALUE = _Err("#VALUE!")
PARSE = _Err("#PARSE!")
CYCLE = _Err("#CYCLE!")


def _is_num(v) -> bool:
    return type(v) is int


def _to_num(v):
    if type(v) is int:
        return v
    if v is None:
        return 0
    if isinstance(v, _Err):
        return v
    n = _number_from_text(v)
    return VALUE if n is None else n


def _to_text(v):
    if type(v) is int:
        return format_number(v)
    if v is None:
        return ""
    return v


def _lower(s: str) -> str:
    return "".join(chr(ord(c) + 32) if "A" <= c <= "Z" else c for c in s)


def _cmp_values(l, r) -> int:
    if l is None and r is None:
        l = r = 0
    elif l is None:
        l = "" if type(r) is str else 0
    elif r is None:
        r = "" if type(l) is str else 0
    if type(l) is int and type(r) is int:
        return (l > r) - (l < r)
    if type(l) is str and type(r) is str:
        a, b = _lower(l), _lower(r)
        return (a > b) - (a < b)
    return -1 if type(l) is int else 1


def _apply_cmp(op: str, c: int) -> bool:
    return {"=": c == 0, "<>": c != 0, "<": c < 0, "<=": c <= 0, ">": c > 0, ">=": c >= 0}[op]


def _pattern_match(pattern: str, text: str) -> bool:
    items = []
    i = 0
    while i < len(pattern):
        c = pattern[i]
        if c == "~" and i + 1 < len(pattern) and pattern[i + 1] in "*?~":
            items.append(("lit", _lower(pattern[i + 1])))
            i += 2
            continue
        if c == "*":
            items.append(("star", ""))
        elif c == "?":
            items.append(("one", ""))
        else:
            items.append(("lit", _lower(c)))
        i += 1
    t = _lower(text)
    m = len(t)
    cur = [False] * (m + 1)
    cur[0] = True
    for kind, ch in items:
        nxt = [False] * (m + 1)
        if kind == "star":
            seen = False
            for j in range(m + 1):
                seen = seen or cur[j]
                nxt[j] = seen
        elif kind == "one":
            for j in range(m):
                if cur[j]:
                    nxt[j + 1] = True
        else:
            for j in range(m):
                if cur[j] and t[j] == ch:
                    nxt[j + 1] = True
        cur = nxt
    return cur[m]


_NOT_AREA = object()
_BAD_AREA = object()


def _area(e):
    if isinstance(e, Ref):
        corners = [e.cell]
    elif isinstance(e, Range):
        corners = [e.first, e.last]
    else:
        return _NOT_AREA
    pts = [_valid_cell(c) for c in corners]
    if any(p is None for p in pts):
        return _BAD_AREA
    cs = [p[0] for p in pts]
    rs = [p[1] for p in pts]
    return (min(cs), min(rs), max(cs), max(rs))


def _area_cells(area):
    c0, r0, c1, r1 = area
    return [_cell_name(c, r) for r in range(r0, r1 + 1) for c in range(c0, c1 + 1)]


def _refs_of(e, out: list):
    if isinstance(e, Ref):
        if _valid_cell(e.cell) is not None:
            out.append(e.cell)
    elif isinstance(e, Range):
        a = _area(e)
        if a is not _BAD_AREA:
            out.extend(_area_cells(a))
    elif isinstance(e, (Neg, Percent)):
        _refs_of(e.operand, out)
    elif isinstance(e, Binary):
        _refs_of(e.left, out)
        _refs_of(e.right, out)
    elif isinstance(e, Call):
        for a in e.args:
            _refs_of(a, out)
        if e.name == "SUMIF" and len(e.args) == 3:
            a1 = _area(e.args[0])
            a3 = _area(e.args[2])
            if a1 not in (_NOT_AREA, _BAD_AREA) and a3 not in (_NOT_AREA, _BAD_AREA):
                rows = a1[3] - a1[1] + 1
                cols = a1[2] - a1[0] + 1
                for dr in range(rows):
                    for dc in range(cols):
                        c = a3[0] + dc
                        r = a3[1] + dr
                        if c <= 25 and r <= 99:
                            out.append(_cell_name(c, r))


class _Evaluator:
    def __init__(self, vals: dict):
        self.vals = vals

    def ev(self, e):
        if isinstance(e, Num):
            return e.units
        if isinstance(e, Str):
            return e.text
        if isinstance(e, Ref):
            if _valid_cell(e.cell) is None:
                return REF
            return self.vals.get(e.cell)
        if isinstance(e, Range):
            return VALUE
        if isinstance(e, Neg):
            v = self.ev(e.operand)
            if isinstance(v, _Err):
                return v
            n = _to_num(v)
            if isinstance(n, _Err):
                return n
            return -n
        if isinstance(e, Percent):
            v = self.ev(e.operand)
            if isinstance(v, _Err):
                return v
            n = _to_num(v)
            if isinstance(n, _Err):
                return n
            return _rdiv(n, 100)
        if isinstance(e, Binary):
            return self.binary(e)
        if isinstance(e, Call):
            return self.call(e)
        raise AssertionError("unknown expression")

    def binary(self, e):
        l = self.ev(e.left)
        r = self.ev(e.right)
        if isinstance(l, _Err):
            return l
        if isinstance(r, _Err):
            return r
        op = e.op
        if op == "&":
            return _to_text(l) + _to_text(r)
        if op in ("=", "<>", "<", "<=", ">", ">="):
            return 1 * UNIT if _apply_cmp(op, _cmp_values(l, r)) else 0
        a = _to_num(l)
        if isinstance(a, _Err):
            return a
        b = _to_num(r)
        if isinstance(b, _Err):
            return b
        if op == "+":
            return a + b
        if op == "-":
            return a - b
        if op == "*":
            return _rmul(a, b)
        if op == "/":
            if b == 0:
                return DIV0
            return _rdiv(a * UNIT, b)
        if op == "^":
            if b % UNIT != 0:
                return VALUE
            n = b // UNIT
            p = UNIT
            for _ in range(abs(n)):
                p = _rmul(p, a)
            if n >= 0:
                return p
            if p == 0:
                return DIV0
            return _rdiv(UNIT * UNIT, p)
        raise AssertionError("unknown operator")

    def items(self, arg):
        """Items of an argument of SUM etc: list of ints and errors."""
        area = _area(arg)
        if area is _BAD_AREA:
            return [REF]
        if area is not _NOT_AREA:
            out = []
            for name in _area_cells(area):
                v = self.vals.get(name)
                if type(v) is int or isinstance(v, _Err):
                    out.append(v)
            return out
        v = self.ev(arg)
        if isinstance(v, _Err):
            return [v]
        return [_to_num(v)]

    def call(self, e):
        name = e.name
        args = e.args
        k = len(args)
        if name in ("SUM", "MIN", "MAX", "COUNT", "AVERAGE"):
            if k < 1:
                return VALUE
            items = []
            for a in args:
                items.extend(self.items(a))
            if name == "COUNT":
                return sum(1 for x in items if type(x) is int) * UNIT
            for x in items:
                if isinstance(x, _Err):
                    return x
            if name == "SUM":
                return sum(items)
            if name == "MIN":
                return min(items) if items else 0
            if name == "MAX":
                return max(items) if items else 0
            if not items:
                return DIV0
            return _rdiv(sum(items), len(items))
        if name == "ROUND":
            if k != 2:
                return VALUE
            x = self.ev(args[0])
            x = x if isinstance(x, _Err) else _to_num(x)
            if isinstance(x, _Err):
                return x
            d = self.ev(args[1])
            d = d if isinstance(d, _Err) else _to_num(d)
            if isinstance(d, _Err):
                return d
            digits = abs(d) // UNIT
            if d < 0:
                digits = -digits
            if digits >= 4:
                return x
            f = 10 ** (4 - digits)
            return _rdiv(x, f) * f
        if name == "IF":
            if k != 3:
                return VALUE
            c = self.ev(args[0])
            c = c if isinstance(c, _Err) else _to_num(c)
            if isinstance(c, _Err):
                return c
            return self.ev(args[1] if c != 0 else args[2])
        if name == "COUNTIF":
            if k != 2:
                return VALUE
            area = _area(args[0])
            if area is _NOT_AREA:
                return VALUE
            if area is _BAD_AREA:
                return REF
            crit = self.ev(args[1])
            if isinstance(crit, _Err):
                return crit
            op, operand = _criterion(crit)
            count = 0
            for cell in _area_cells(area):
                if _meets(self.vals.get(cell), op, operand):
                    count += 1
            return count * UNIT
        if name == "SUMIF":
            if k not in (2, 3):
                return VALUE
            area = _area(args[0])
            if area is _NOT_AREA:
                return VALUE
            if area is _BAD_AREA:
                return REF
            sarea = area
            if k == 3:
                sarea = _area(args[2])
                if sarea is _NOT_AREA:
                    return VALUE
                if sarea is _BAD_AREA:
                    return REF
            rows = area[3] - area[1] + 1
            cols = area[2] - area[0] + 1
            if sarea[0] + cols - 1 > 25 or sarea[1] + rows - 1 > 99:
                return REF
            crit = self.ev(args[1])
            if isinstance(crit, _Err):
                return crit
            op, operand = _criterion(crit)
            total = 0
            for dr in range(rows):
                for dc in range(cols):
                    v = self.vals.get(_cell_name(area[0] + dc, area[1] + dr))
                    if _meets(v, op, operand):
                        pv = self.vals.get(_cell_name(sarea[0] + dc, sarea[1] + dr))
                        if isinstance(pv, _Err):
                            return pv
                        if type(pv) is int:
                            total += pv
            return total
        return NAME


def _criterion(crit):
    if type(crit) is int:
        return "=", crit
    if crit is None:
        return "=", ""
    s = crit
    op = "="
    for p in ("<=", ">=", "<>", "<", ">", "="):
        if s.startswith(p):
            op = p
            s = s[len(p):]
            break
    n = _number_from_text(s)
    return op, (s if n is None else n)


def _meets(v, op: str, operand) -> bool:
    if isinstance(v, _Err):
        return op == "<>"
    if op in ("=", "<>"):
        if type(operand) is int:
            if type(v) is int:
                eq = v == operand
            elif type(v) is str:
                n = _number_from_text(v)
                eq = n is not None and n == operand
            else:
                eq = False
        elif operand == "":
            eq = v is None or v == ""
        else:
            eq = type(v) is str and _pattern_match(operand, v)
        return eq if op == "=" else not eq
    if type(operand) is int:
        if type(v) is int:
            return _apply_cmp(op, (v > operand) - (v < operand))
        return False
    if type(v) is str:
        return _apply_cmp(op, _cmp_values(v, operand))
    return False


def evaluate(cells: dict[str, str]) -> dict[str, str]:
    """Evaluates a sheet: cell name -> raw text in, cell name -> display text out."""
    kinds = {}      # name -> ("num", units) | ("text", s) | ("formula", expr or None)
    for key, raw in cells.items():
        name = key.upper()
        if raw == "":
            continue
        if raw.startswith("="):
            kinds[name] = ("formula", parse_formula(raw[1:]))
        else:
            n = _number_from_text(raw)
            if n is not None:
                kinds[name] = ("num", n)
            else:
                kinds[name] = ("text", raw)

    vals = {}
    for name, (kind, payload) in kinds.items():
        if kind == "num":
            vals[name] = payload
        elif kind == "text":
            vals[name] = payload

    graph = {}
    for name, (kind, payload) in kinds.items():
        if kind == "formula" and payload is not None:
            deps = []
            _refs_of(payload, deps)
            graph[name] = [d for d in dict.fromkeys(deps) if d in kinds and kinds[d][0] == "formula"
                           and kinds[d][1] is not None]
        elif kind == "formula":
            vals[name] = PARSE

    # Tarjan's algorithm; components come out dependencies first.
    index = {}
    low = {}
    on_stack = set()
    stack = []
    comps = []
    counter = [0]

    def strong(v):
        index[v] = low[v] = counter[0]
        counter[0] += 1
        stack.append(v)
        on_stack.add(v)
        for w in graph[v]:
            if w not in index:
                strong(w)
                low[v] = min(low[v], low[w])
            elif w in on_stack:
                low[v] = min(low[v], index[w])
        if low[v] == index[v]:
            comp = []
            while True:
                w = stack.pop()
                on_stack.discard(w)
                comp.append(w)
                if w == v:
                    break
            comps.append(comp)

    for v in graph:
        if v not in index:
            strong(v)

    ev = _Evaluator(vals)
    for comp in comps:
        if len(comp) > 1 or comp[0] in graph[comp[0]]:
            for v in comp:
                vals[v] = CYCLE
        else:
            v = comp[0]
            r = ev.ev(kinds[v][1])
            vals[v] = 0 if r is None else r

    out = {}
    for name, (kind, payload) in kinds.items():
        v = vals[name]
        if isinstance(v, _Err):
            out[name] = v.code
        elif type(v) is int:
            out[name] = format_number(v)
        else:
            out[name] = v
    return out
```
