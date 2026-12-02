```python path=sheet.py
import re
from dataclasses import dataclass
from fractions import Fraction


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


class _Empty:
    """The empty value."""

    def __repr__(self):
        return "EMPTY"


EMPTY = _Empty()


@dataclass(frozen=True)
class _Error:
    """An error value; code is how it is shown."""
    code: str


DIV0 = _Error("#DIV/0!")
REF = _Error("#REF!")
NAME = _Error("#NAME?")
VALUE = _Error("#VALUE!")
PARSE = _Error("#PARSE!")
CYCLE = _Error("#CYCLE!")

_NUM_RE = re.compile(r"-?[0-9]+(?:\.[0-9]+)?")
_CELL_RE = re.compile(r"([A-Z])([0-9]+)")
_WORD_REF_RE = re.compile(r"([A-Za-z]+)([0-9]+)")
_CMP_OPS = ("=", "<>", "<", "<=", ">", ">=")
_ARITY = {"SUM": (1, None), "MIN": (1, None), "MAX": (1, None), "COUNT": (1, None),
          "AVERAGE": (1, None), "ROUND": (2, 2), "IF": (3, 3), "COUNTIF": (2, 2),
          "SUMIF": (2, 3)}
_AGGREGATES = ("SUM", "MIN", "MAX", "COUNT", "AVERAGE")


# ----------------------------------------------------------------------------------------------
# Numbers


def _round_half_away(x: Fraction) -> int:
    """x rounded to a whole number, halves away from zero."""
    n, d = x.numerator, x.denominator
    q = (2 * abs(n) + d) // (2 * d)
    return q if n >= 0 else -q


def _units_of_text(text: str) -> int:
    """A number written in number-cell syntax, in units of 0.0001, rounded."""
    return _round_half_away(Fraction(text) * 10000)


def _mul(x: int, y: int) -> int:
    return _round_half_away(Fraction(x * y, 10000))


def _div(x: int, y: int) -> int:
    """x / y for nonzero y, rounded."""
    return _round_half_away(Fraction(x * 10000, y))


def _power(x: int, y: int):
    if y % 10000 != 0:
        return VALUE
    n = y // 10000
    p = 10000
    for _ in range(abs(n)):
        p = _mul(p, x)
    if n >= 0:
        return p
    if p == 0:
        return DIV0
    return _div(10000, p)


def format_number(units: int) -> str:
    """The display form of a number given in units of 0.0001."""
    whole, frac = divmod(abs(units), 10000)
    text = str(whole)
    if frac:
        text += "." + f"{frac:04d}".rstrip("0")
    return "-" + text if units < 0 else text


# ----------------------------------------------------------------------------------------------
# Formulas


class _Malformed(Exception):
    """A formula that doesn't parse."""


def _is_letter(c: str) -> bool:
    return ("a" <= c <= "z") or ("A" <= c <= "Z")


def _is_digit(c: str) -> bool:
    return "0" <= c <= "9"


def _tokenize(text: str) -> list[tuple[str, str]]:
    toks: list[tuple[str, str]] = []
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
            if j < n and text[j] == ".":
                k = j + 1
                if k >= n or not _is_digit(text[k]):
                    raise _Malformed()
                while k < n and _is_digit(text[k]):
                    k += 1
                j = k
            toks.append(("num", text[i:j]))
            i = j
        elif c == '"':
            buf = []
            j = i + 1
            while True:
                if j >= n:
                    raise _Malformed()
                if text[j] == '"':
                    if j + 1 < n and text[j + 1] == '"':
                        buf.append('"')
                        j += 2
                    else:
                        j += 1
                        break
                else:
                    buf.append(text[j])
                    j += 1
            toks.append(("str", "".join(buf)))
            i = j
        elif _is_letter(c):
            j = i
            while j < n and (_is_letter(text[j]) or _is_digit(text[j])):
                j += 1
            toks.append(("word", text[i:j]))
            i = j
        elif text[i:i + 2] in ("<>", "<=", ">="):
            toks.append(("op", text[i:i + 2]))
            i += 2
        elif c in "+-*/^&=<>(),:%":
            toks.append(("op", c))
            i += 1
        else:
            raise _Malformed()
    return toks


def _normal_ref(letters: str, digits: str) -> str:
    return letters.upper() + str(int(digits))


class _Parser:
    def __init__(self, toks: list[tuple[str, str]]):
        self.toks = toks
        self.pos = 0

    def next(self) -> tuple[str, str]:
        if self.pos >= len(self.toks):
            raise _Malformed()
        tok = self.toks[self.pos]
        self.pos += 1
        return tok

    def at_op(self, *ops: str) -> bool:
        return (self.pos < len(self.toks) and self.toks[self.pos][0] == "op"
                and self.toks[self.pos][1] in ops)

    def expect_op(self, op: str):
        if not self.at_op(op):
            raise _Malformed()
        self.pos += 1

    def comparison(self):
        left = self.concat()
        while self.at_op(*_CMP_OPS):
            op = self.next()[1]
            left = Binary(op, left, self.concat())
        return left

    def concat(self):
        left = self.additive()
        while self.at_op("&"):
            self.pos += 1
            left = Binary("&", left, self.additive())
        return left

    def additive(self):
        left = self.multiplicative()
        while self.at_op("+", "-"):
            op = self.next()[1]
            left = Binary(op, left, self.multiplicative())
        return left

    def multiplicative(self):
        left = self.power()
        while self.at_op("*", "/"):
            op = self.next()[1]
            left = Binary(op, left, self.power())
        return left

    def power(self):
        left = self.percent()
        while self.at_op("^"):
            self.pos += 1
            left = Binary("^", left, self.percent())
        return left

    def percent(self):
        e = self.unary()
        while self.at_op("%"):
            self.pos += 1
            e = Percent(e)
        return e

    def unary(self):
        if self.at_op("-"):
            self.pos += 1
            return Neg(self.unary())
        return self.primary()

    def primary(self):
        kind, text = self.next()
        if kind == "num":
            return Num(_units_of_text(text))
        if kind == "str":
            return Str(text)
        if kind == "word":
            if self.at_op("("):
                self.pos += 1
                args = []
                if self.at_op(")"):
                    self.pos += 1
                else:
                    args.append(self.comparison())
                    while self.at_op(","):
                        self.pos += 1
                        args.append(self.comparison())
                    self.expect_op(")")
                return Call(text.upper(), args)
            m = _WORD_REF_RE.fullmatch(text)
            if m is None:
                raise _Malformed()
            first = _normal_ref(m.group(1), m.group(2))
            if self.at_op(":"):
                self.pos += 1
                nkind, ntext = self.next()
                mm = _WORD_REF_RE.fullmatch(ntext) if nkind == "word" else None
                if mm is None:
                    raise _Malformed()
                return Range(first, _normal_ref(mm.group(1), mm.group(2)))
            return Ref(first)
        if kind == "op" and text == "(":
            inner = self.comparison()
            self.expect_op(")")
            return inner
        raise _Malformed()


def parse_formula(text: str) -> Expr | None:
    """Parses a formula's text (everything after the leading =); None if it is malformed."""
    try:
        toks = _tokenize(text)
        parser = _Parser(toks)
        expr = parser.comparison()
        if parser.pos != len(toks):
            return None
        return expr
    except _Malformed:
        return None


# ----------------------------------------------------------------------------------------------
# Cells and references


def _coord(name: str):
    """(column number, row) of a valid cell name, or None."""
    m = _CELL_RE.fullmatch(name)
    if m is None:
        return None
    row = int(m.group(2))
    if not 1 <= row <= 99:
        return None
    return ord(m.group(1)) - 64, row


def _cell(col: int, row: int) -> str:
    return f"{chr(64 + col)}{row}"


def _bounds(e):
    """(first column, first row, last column, last row) of a Ref or Range with valid corners,
    or None for anything else, or for an invalid reference."""
    if isinstance(e, Ref):
        p = _coord(e.cell)
        return None if p is None else (p[0], p[1], p[0], p[1])
    if isinstance(e, Range):
        p = _coord(e.first)
        q = _coord(e.last)
        if p is None or q is None:
            return None
        return (min(p[0], q[0]), min(p[1], q[1]), max(p[0], q[0]), max(p[1], q[1]))
    return None


def _names(b) -> list[str]:
    """The cells of bounds, row by row from the top and left to right."""
    return [_cell(c, r) for r in range(b[1], b[3] + 1) for c in range(b[0], b[2] + 1)]


def _reaches_self(start: str, adj: dict) -> bool:
    seen: set = set()
    stack = list(adj.get(start, ()))
    while stack:
        c = stack.pop()
        if c == start:
            return True
        if c in seen:
            continue
        seen.add(c)
        stack.extend(adj.get(c, ()))
    return False


def _refs(expr) -> set:
    """The cells a formula refers to."""
    out: set = set()
    stack = [expr]
    while stack:
        e = stack.pop()
        if isinstance(e, (Ref, Range)):
            b = _bounds(e)
            if b is not None:
                out.update(_names(b))
        elif isinstance(e, (Neg, Percent)):
            stack.append(e.operand)
        elif isinstance(e, Binary):
            stack.append(e.left)
            stack.append(e.right)
        elif isinstance(e, Call):
            stack.extend(e.args)
            if e.name == "SUMIF" and len(e.args) == 3:
                rb = _bounds(e.args[0])
                sb = _bounds(e.args[2])
                if rb is not None and sb is not None:
                    w = rb[2] - rb[0] + 1
                    h = rb[3] - rb[1] + 1
                    for r in range(sb[1], sb[1] + h):
                        for c in range(sb[0], sb[0] + w):
                            if c <= 26 and r <= 99:
                                out.add(_cell(c, r))
    return out


# ----------------------------------------------------------------------------------------------
# Values


def _fold(s: str) -> str:
    """Lower case for ASCII letters only."""
    return "".join(chr(ord(ch) + 32) if "A" <= ch <= "Z" else ch for ch in s)


def _to_number(v):
    if v is EMPTY:
        return 0
    if type(v) is int or isinstance(v, _Error):
        return v
    if _NUM_RE.fullmatch(v):
        return _units_of_text(v)
    return VALUE


def _to_text(v):
    if v is EMPTY:
        return ""
    if type(v) is int:
        return format_number(v)
    return v


def _truth(b: bool) -> int:
    return 10000 if b else 0


def _holds(op: str, c: int) -> bool:
    """Whether the comparison result c (negative, zero, positive) satisfies op."""
    if op == "=":
        return c == 0
    if op == "<>":
        return c != 0
    if op == "<":
        return c < 0
    if op == "<=":
        return c <= 0
    if op == ">":
        return c > 0
    return c >= 0


def _text_cmp(a: str, b: str) -> int:
    fa, fb = _fold(a), _fold(b)
    return (fa > fb) - (fa < fb)


def _compare(op: str, a, b) -> int:
    if a is EMPTY:
        a = "" if type(b) is str else 0
    if b is EMPTY:
        b = "" if type(a) is str else 0
    if type(a) is int and type(b) is int:
        c = (a > b) - (a < b)
    elif type(a) is str and type(b) is str:
        c = _text_cmp(a, b)
    elif type(a) is int:
        c = -1
    else:
        c = 1
    return _truth(_holds(op, c))


# ----------------------------------------------------------------------------------------------
# Criteria


def _pattern_tokens(pattern: str) -> list[tuple]:
    toks: list[tuple] = []
    i = 0
    while i < len(pattern):
        c = pattern[i]
        if c == "~" and i + 1 < len(pattern) and pattern[i + 1] in "*?~":
            toks.append(("lit", _fold(pattern[i + 1])))
            i += 2
            continue
        if c == "*":
            toks.append(("star",))
        elif c == "?":
            toks.append(("any",))
        else:
            toks.append(("lit", _fold(c)))
        i += 1
    return toks


def _pattern_matches(pattern: str, text: str) -> bool:
    t = _fold(text)
    cur = {0}
    for tok in _pattern_tokens(pattern):
        nxt: set = set()
        if tok[0] == "star":
            if cur:
                nxt = set(range(min(cur), len(t) + 1))
        else:
            for p in cur:
                if p < len(t) and (tok[0] == "any" or t[p] == tok[1]):
                    nxt.add(p + 1)
        cur = nxt
        if not cur:
            return False
    return len(t) in cur


def _criterion(v):
    """The (operator, operand) of a criterion value."""
    if type(v) is int:
        return "=", v
    if v is EMPTY:
        return "=", ""
    op = "="
    rest = v
    for prefix in ("<=", ">=", "<>", "<", ">", "="):
        if v.startswith(prefix):
            op = prefix
            rest = v[len(prefix):]
            break
    if _NUM_RE.fullmatch(rest):
        return op, _units_of_text(rest)
    return op, rest


def _meets(value, op: str, operand) -> bool:
    if op == "<>":
        return not _meets(value, "=", operand)
    if type(operand) is int:
        if op == "=":
            if type(value) is int:
                return value == operand
            if type(value) is str and _NUM_RE.fullmatch(value):
                return _units_of_text(value) == operand
            return False
        if type(value) is not int:
            return False
        return _holds(op, (value > operand) - (value < operand))
    if op == "=":
        if operand == "":
            return value is EMPTY or (type(value) is str and value == "")
        return type(value) is str and _pattern_matches(operand, value)
    if type(value) is not str:
        return False
    return _holds(op, _text_cmp(value, operand))


# ----------------------------------------------------------------------------------------------
# Evaluation


class _Sheet:
    """The values of the cells while a sheet is evaluated."""

    def __init__(self, constants: dict, cyclic: set):
        self.values = dict(constants)
        self.cyclic = cyclic

    def value(self, cell: str):
        if cell in self.cyclic:
            return CYCLE
        return self.values.get(cell, EMPTY)


def _ev(e, sheet: _Sheet):
    if isinstance(e, Num):
        return e.units
    if isinstance(e, Str):
        return e.text
    if isinstance(e, Ref):
        if _coord(e.cell) is None:
            return REF
        return sheet.value(e.cell)
    if isinstance(e, Range):
        return VALUE
    if isinstance(e, Neg):
        v = _ev(e.operand, sheet)
        if isinstance(v, _Error):
            return v
        n = _to_number(v)
        return n if isinstance(n, _Error) else -n
    if isinstance(e, Percent):
        v = _ev(e.operand, sheet)
        if isinstance(v, _Error):
            return v
        n = _to_number(v)
        return n if isinstance(n, _Error) else _round_half_away(Fraction(n, 100))
    if isinstance(e, Binary):
        return _binary(e, sheet)
    return _call(e, sheet)


def _binary(e: Binary, sheet: _Sheet):
    a = _ev(e.left, sheet)
    b = _ev(e.right, sheet)
    if isinstance(a, _Error):
        return a
    if isinstance(b, _Error):
        return b
    op = e.op
    if op == "&":
        return _to_text(a) + _to_text(b)
    if op in _CMP_OPS:
        return _compare(op, a, b)
    x = _to_number(a)
    if isinstance(x, _Error):
        return x
    y = _to_number(b)
    if isinstance(y, _Error):
        return y
    if op == "+":
        return x + y
    if op == "-":
        return x - y
    if op == "*":
        return _mul(x, y)
    if op == "/":
        return DIV0 if y == 0 else _div(x, y)
    return _power(x, y)


def _call(e: Call, sheet: _Sheet):
    arity = _ARITY.get(e.name)
    if arity is None:
        return NAME
    lo, hi = arity
    n = len(e.args)
    if n < lo or (hi is not None and n > hi):
        return VALUE
    if e.name in _AGGREGATES:
        return _aggregate(e.name, e.args, sheet)
    if e.name == "ROUND":
        return _round_fn(e.args, sheet)
    if e.name == "IF":
        return _if_fn(e.args, sheet)
    if e.name == "COUNTIF":
        return _countif(e.args, sheet)
    return _sumif(e.args, sheet)


def _aggregate(name: str, args: list, sheet: _Sheet):
    items = []
    for arg in args:
        if isinstance(arg, (Ref, Range)):
            b = _bounds(arg)
            if b is None:
                items.append(REF)
                continue
            for cell in _names(b):
                v = sheet.value(cell)
                if isinstance(v, _Error) or type(v) is int:
                    items.append(v)
        else:
            items.append(_to_number(_ev(arg, sheet)))
    if name == "COUNT":
        return sum(1 for i in items if type(i) is int) * 10000
    for i in items:
        if isinstance(i, _Error):
            return i
    if name == "SUM":
        return sum(items)
    if name == "MIN":
        return min(items) if items else 0
    if name == "MAX":
        return max(items) if items else 0
    if not items:
        return DIV0
    return _round_half_away(Fraction(sum(items), len(items)))


def _round_to(x: int, k: int) -> int:
    """x rounded to k fractional digits (k may be negative), halves away from zero."""
    if k >= 4:
        return x
    t = Fraction(x, 10000) * Fraction(10) ** k
    return _round_half_away(t) * 10 ** (4 - k)


def _round_fn(args: list, sheet: _Sheet):
    x = _to_number(_ev(args[0], sheet))
    if isinstance(x, _Error):
        return x
    d = _to_number(_ev(args[1], sheet))
    if isinstance(d, _Error):
        return d
    k = abs(d) // 10000
    if d < 0:
        k = -k
    return _round_to(x, k)


def _if_fn(args: list, sheet: _Sheet):
    c = _to_number(_ev(args[0], sheet))
    if isinstance(c, _Error):
        return c
    return _ev(args[1], sheet) if c != 0 else _ev(args[2], sheet)


def _range_arg(e):
    """The bounds of a range argument of COUNTIF or SUMIF, or the error for it."""
    if not isinstance(e, (Ref, Range)):
        return VALUE
    b = _bounds(e)
    return REF if b is None else b


def _countif(args: list, sheet: _Sheet):
    b = _range_arg(args[0])
    if isinstance(b, _Error):
        return b
    crit = _ev(args[1], sheet)
    if isinstance(crit, _Error):
        return crit
    op, operand = _criterion(crit)
    count = sum(1 for cell in _names(b) if _meets(sheet.value(cell), op, operand))
    return count * 10000


def _sumif(args: list, sheet: _Sheet):
    rb = _range_arg(args[0])
    if isinstance(rb, _Error):
        return rb
    sb = rb
    if len(args) == 3:
        sb = _range_arg(args[2])
        if isinstance(sb, _Error):
            return sb
    w = rb[2] - rb[0] + 1
    h = rb[3] - rb[1] + 1
    if sb[0] + w - 1 > 26 or sb[1] + h - 1 > 99:
        return REF
    crit = _ev(args[1], sheet)
    if isinstance(crit, _Error):
        return crit
    op, operand = _criterion(crit)
    total = 0
    for r in range(rb[1], rb[3] + 1):
        for c in range(rb[0], rb[2] + 1):
            if _meets(sheet.value(_cell(c, r)), op, operand):
                partner = sheet.value(_cell(sb[0] + c - rb[0], sb[1] + r - rb[1]))
                if isinstance(partner, _Error):
                    return partner
                if type(partner) is int:
                    total += partner
    return total


def _display(v) -> str:
    if type(v) is int:
        return format_number(v)
    if isinstance(v, _Error):
        return v.code
    return v


def evaluate(cells: dict[str, str]) -> dict[str, str]:
    """Evaluates a sheet: cell name -> raw text in, cell name -> display text out."""
    raw: dict[str, str] = {}
    for key, text in cells.items():
        if text != "":
            raw[key.upper()] = text
    constants: dict = {}
    formulas: dict[str, Expr] = {}
    for name, text in raw.items():
        if text.startswith("="):
            expr = parse_formula(text[1:])
            if expr is None:
                constants[name] = PARSE
            else:
                formulas[name] = expr
        elif _NUM_RE.fullmatch(text):
            constants[name] = _units_of_text(text)
        else:
            constants[name] = text
    adj = {name: {d for d in _refs(expr) if d in formulas} for name, expr in formulas.items()}
    cyclic = {name for name in formulas if _reaches_self(name, adj)}
    sheet = _Sheet(constants, cyclic)
    pending: dict[str, set] = {}
    dependents: dict[str, list] = {}
    ready: list[str] = []
    for name in formulas:
        if name in cyclic:
            continue
        pending[name] = {d for d in adj[name] if d not in cyclic}
        for d in pending[name]:
            dependents.setdefault(d, []).append(name)
        if not pending[name]:
            ready.append(name)
    while ready:
        name = ready.pop()
        v = _ev(formulas[name], sheet)
        sheet.values[name] = 0 if v is EMPTY else v
        for dep in dependents.get(name, ()):
            pending[dep].discard(name)
            if not pending[dep]:
                ready.append(dep)
    result: dict[str, str] = {}
    for name in raw:
        if name in cyclic:
            v = CYCLE
        elif name in formulas:
            v = sheet.values[name]
        else:
            v = constants[name]
        result[name] = _display(v)
    return result
```
