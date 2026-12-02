from dataclasses import dataclass


@dataclass(frozen=True)
class Num:
    """A number literal, in units of 0.0001: 2.5 is Num(25000)."""
    units: int


@dataclass(frozen=True)
class Str:
    """A string literal, with "" already turned into "."""
    text: str


@dataclass(frozen=True)
class Ref:
    """A cell reference, normalized: Ref("B7") for b07."""
    cell: str


@dataclass(frozen=True)
class Range:
    """A range first:last, both corners normalized, in the order written."""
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
    """A binary operator: one of + - * / ^ & = <> < <= > >=."""
    op: str
    left: "Expr"
    right: "Expr"


@dataclass(frozen=True)
class Call:
    """A function call; name is upper-cased."""
    name: str
    args: list["Expr"]


Expr = Num | Str | Ref | Range | Neg | Percent | Binary | Call

SCALE = 10_000
DIV0, REF, NAME, VALUE, PARSE, CYCLE = "#DIV/0!", "#REF!", "#NAME?", "#VALUE!", "#PARSE!", "#CYCLE!"
AGGREGATES = ("SUM", "MIN", "MAX", "COUNT", "AVERAGE")
COMPARISONS = ("=", "<>", "<", "<=", ">", ">=")
DIGITS = "0123456789"
LETTERS = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz"


# ---------------------------------------------------------------------------
# Numbers
# ---------------------------------------------------------------------------


def div_round(n: int, d: int) -> int:
    """n / d rounded to an integer, half away from zero (d != 0)."""
    if d < 0:
        n, d = -n, -d
    q, r = divmod(abs(n), d)
    if 2 * r >= d:
        q += 1
    return -q if n < 0 else q


def mul(a: int, b: int) -> int:
    return div_round(a * b, SCALE)


def number_units(int_part: str, frac: str) -> int:
    """The units of int_part.frac (both ASCII digit strings), rounded to 4 places."""
    units = int(int_part) * SCALE
    kept = (frac + "0000")[:4]
    units += int(kept)
    if len(frac) > 4 and frac[4] >= "5":
        units += 1
    return units


def is_digits(s: str) -> bool:
    return s != "" and all(c in DIGITS for c in s)


def parse_number(text: str) -> int | None:
    """Units of a literal cell's number, or None if the text isn't one."""
    negative = text.startswith("-")
    body = text[1:] if negative else text
    int_part, dot, frac = body.partition(".")
    if not is_digits(int_part) or (dot and not is_digits(frac)):
        return None
    units = number_units(int_part, frac)
    return -units if negative else units


def format_number(units: int) -> str:
    """The display form of a number given in units of 0.0001."""
    sign = "-" if units < 0 else ""
    whole, frac = divmod(abs(units), SCALE)
    if frac == 0:
        return f"{sign}{whole}"
    return f"{sign}{whole}." + f"{frac:04d}".rstrip("0")


# ---------------------------------------------------------------------------
# Parsing
# ---------------------------------------------------------------------------


class Malformed(Exception):
    pass


def tokenize(text: str) -> list[tuple[str, object]]:
    tokens = []
    i, n = 0, len(text)
    while i < n:
        c = text[i]
        if c in " \t":
            i += 1
        elif c in DIGITS:
            j = i
            while j < n and text[j] in DIGITS:
                j += 1
            int_part, frac = text[i:j], ""
            if j < n and text[j] == ".":
                k = j + 1
                while k < n and text[k] in DIGITS:
                    k += 1
                frac = text[j + 1:k]
                if frac == "":
                    raise Malformed()
                j = k
            tokens.append(("num", number_units(int_part, frac)))
            i = j
        elif c == '"':
            out = []
            j = i + 1
            while True:
                if j >= n:
                    raise Malformed()
                if text[j] == '"':
                    if j + 1 < n and text[j + 1] == '"':
                        out.append('"')
                        j += 2
                        continue
                    break
                out.append(text[j])
                j += 1
            tokens.append(("str", "".join(out)))
            i = j + 1
        elif c in LETTERS:
            j = i
            while j < n and (text[j] in LETTERS or text[j] in DIGITS):
                j += 1
            tokens.append(("word", text[i:j]))
            i = j
        elif text.startswith(("<>", "<=", ">="), i):
            tokens.append(("op", text[i:i + 2]))
            i += 2
        elif c in "+-*/^%&=<>(),:":
            tokens.append(("op", c))
            i += 1
        else:
            raise Malformed()
    return tokens


def reference_name(word: str) -> str | None:
    """The normalized reference for a word, or None if the word isn't letters then digits."""
    i = 0
    while i < len(word) and word[i] in LETTERS:
        i += 1
    letters, digits = word[:i], word[i:]
    if letters == "" or not is_digits(digits):
        return None
    return letters.upper() + (digits.lstrip("0") or "0")


class Parser:
    def __init__(self, tokens):
        self.tokens = tokens
        self.pos = 0

    def peek(self, offset=0):
        k = self.pos + offset
        return self.tokens[k] if k < len(self.tokens) else (None, None)

    def take_op(self, ops):
        kind, value = self.peek()
        if kind == "op" and value in ops:
            self.pos += 1
            return value
        return None

    def expect(self, op):
        if self.take_op((op,)) is None:
            raise Malformed()

    def left_assoc(self, ops, operand):
        left = operand()
        while (op := self.take_op(ops)) is not None:
            left = Binary(op, left, operand())
        return left

    def comparison(self):
        return self.left_assoc(COMPARISONS, self.concat)

    def concat(self):
        return self.left_assoc(("&",), self.additive)

    def additive(self):
        return self.left_assoc(("+", "-"), self.term)

    def term(self):
        return self.left_assoc(("*", "/"), self.power)

    def power(self):
        return self.left_assoc(("^",), self.percent)

    def percent(self):
        operand = self.unary()
        while self.take_op(("%",)) is not None:
            operand = Percent(operand)
        return operand

    def unary(self):
        if self.take_op(("-",)) is not None:
            return Neg(self.unary())
        return self.primary()

    def reference(self):
        kind, value = self.peek()
        if kind != "word":
            raise Malformed()
        name = reference_name(value)
        if name is None:
            raise Malformed()
        self.pos += 1
        return name

    def primary(self):
        kind, value = self.peek()
        if kind == "num":
            self.pos += 1
            return Num(value)
        if kind == "str":
            self.pos += 1
            return Str(value)
        if kind == "op" and value == "(":
            self.pos += 1
            inner = self.comparison()
            self.expect(")")
            return inner
        if kind == "word":
            if self.peek(1) == ("op", "("):
                self.pos += 2
                args = []
                if self.take_op((")",)) is None:
                    args.append(self.comparison())
                    while self.take_op((",",)) is not None:
                        args.append(self.comparison())
                    self.expect(")")
                return Call(value.upper(), args)
            first = self.reference()
            if self.take_op((":",)) is not None:
                return Range(first, self.reference())
            return Ref(first)
        raise Malformed()


def parse_formula(text: str) -> Expr | None:
    """Parses a formula's text (everything after the leading =); None if it is malformed."""
    try:
        parser = Parser(tokenize(text))
        expr = parser.comparison()
        if parser.pos != len(parser.tokens):
            raise Malformed()
        return expr
    except Malformed:
        return None


# ---------------------------------------------------------------------------
# Cells and references
# ---------------------------------------------------------------------------


def is_valid(cell: str) -> bool:
    return len(cell) in (2, 3) and cell[0] in LETTERS and is_digits(cell[1:]) and 1 <= int(cell[1:]) <= 99


def range_cells(first: str, last: str) -> list[str]:
    """The cells of a rectangle, row by row (both corners valid)."""
    cols = sorted((first[0], last[0]))
    rows = sorted((int(first[1:]), int(last[1:])))
    return [chr(c) + str(r)
            for r in range(rows[0], rows[1] + 1)
            for c in range(ord(cols[0]), ord(cols[1]) + 1)]


def references(expr) -> list[str]:
    """Every valid cell the expression mentions, anywhere."""
    match expr:
        case Ref(cell):
            return [cell] if is_valid(cell) else []
        case Range(first, last):
            return range_cells(first, last) if is_valid(first) and is_valid(last) else []
        case Neg(operand) | Percent(operand):
            return references(operand)
        case Binary(_, left, right):
            return references(left) + references(right)
        case Call(name, args):
            cells = [c for a in args for c in references(a)]
            if name == "SUMIF" and len(args) == 3:
                cells += sum_area_cells(args[0], args[2])
            return cells
        case _:
            return []


def rectangle(expr):
    """(left, top, right, bottom) for a Ref or Range with valid corners, else the error it gives."""
    match expr:
        case Ref(cell):
            first, last = cell, cell
        case Range(first, last):
            pass
        case _:
            return err(VALUE)
    if not (is_valid(first) and is_valid(last)):
        return err(REF)
    left, right = sorted((ord(first[0]), ord(last[0])))
    top, bottom = sorted((int(first[1:]), int(last[1:])))
    return left, top, right, bottom


def sum_area(range_expr, sum_expr):
    """The sum area as (left, top, right, bottom), possibly outside the grid, or an error."""
    area = rectangle(range_expr)
    if area[0] == "err":
        return area
    target = rectangle(sum_expr)
    if target[0] == "err":
        return target
    left, top, right, bottom = area
    return target[0], target[1], target[0] + right - left, target[1] + bottom - top


def sum_area_cells(range_expr, sum_expr) -> list[str]:
    area = sum_area(range_expr, sum_expr)
    if area[0] == "err":
        return []
    left, top, right, bottom = area
    return [f"{chr(c)}{r}" for r in range(top, min(bottom, 99) + 1) for c in range(left, min(right, ord("Z")) + 1)]


# ---------------------------------------------------------------------------
# Values: ("num", units), ("text", s), ("err", code), ("empty",)
# ---------------------------------------------------------------------------

EMPTY = ("empty",)


def err(code):
    return ("err", code)


def to_number(v):
    match v:
        case ("num", _) | ("err", _):
            return v
        case ("empty",):
            return ("num", 0)
        case ("text", text):
            units = parse_number(text)
            return err(VALUE) if units is None else ("num", units)


def to_text(v):
    match v:
        case ("num", units):
            return ("text", format_number(units))
        case ("empty",):
            return ("text", "")
        case _:
            return v


def fold(s: str) -> str:
    return "".join(chr(ord(c) + 32) if "A" <= c <= "Z" else c for c in s)


def compare(op, a, b):
    if a == EMPTY:
        a = ("text", "") if b[0] == "text" else ("num", 0)
    if b == EMPTY:
        b = ("text", "") if a[0] == "text" else ("num", 0)
    if a[0] == b[0]:
        x, y = (a[1], b[1]) if a[0] == "num" else (fold(a[1]), fold(b[1]))
        c = (x > y) - (x < y)
    else:
        c = -1 if a[0] == "num" else 1
    result = {"=": c == 0, "<>": c != 0, "<": c < 0, "<=": c <= 0, ">": c > 0, ">=": c >= 0}[op]
    return ("num", SCALE if result else 0)


def criterion(v):
    """The (operator, operand) of a criterion value; the operand is a number or text value."""
    if v[0] == "num":
        return "=", v
    if v == EMPTY:
        return "=", ("text", "")
    text = v[1]
    op = "="
    for prefix in ("<=", ">=", "<>", "<", ">", "="):
        if text.startswith(prefix):
            op, text = prefix, text[len(prefix):]
            break
    units = parse_number(text)
    return op, ("text", text) if units is None else ("num", units)


def pattern_matches(pattern: str, text: str) -> bool:
    tokens = []
    i = 0
    while i < len(pattern):
        if pattern[i] == "~" and i + 1 < len(pattern) and pattern[i + 1] in "*?~":
            tokens.append(("char", pattern[i + 1]))
            i += 2
            continue
        tokens.append({"*": ("any",), "?": ("one",)}.get(pattern[i], ("char", pattern[i])))
        i += 1
    text = fold(text)
    # matched[j]: the tokens so far can match text[:j]
    matched = [True] + [False] * len(text)
    for token in tokens:
        if token[0] == "any":
            for j in range(1, len(text) + 1):
                matched[j] = matched[j] or matched[j - 1]
        else:
            matched = [False] + [
                matched[j] and (token[0] == "one" or text[j] == fold(token[1])) for j in range(len(text))
            ]
    return matched[len(text)]


def meets(v, op, operand) -> bool:
    if op == "<>":
        return not meets(v, "=", operand)
    if v[0] == "err":
        return False
    if op == "=":
        if operand[0] == "num":
            if v[0] == "text":
                return parse_number(v[1]) == operand[1]
            return v[0] == "num" and v[1] == operand[1]
        if operand[1] == "":
            return v == EMPTY or v == ("text", "")
        return v[0] == "text" and pattern_matches(operand[1], v[1])
    if v[0] != operand[0]:
        return False
    return compare(op, v, operand) == ("num", SCALE)


def power(base: int, exp_units: int):
    if exp_units % SCALE != 0:
        return err(VALUE)
    n = abs(exp_units) // SCALE
    result = SCALE
    for _ in range(n):
        result = mul(result, base)
    if exp_units >= 0:
        return ("num", result)
    if result == 0:
        return err(DIV0)
    return ("num", div_round(SCALE * SCALE, result))


def arithmetic(op, a, b):
    a, b = to_number(a), to_number(b)
    if a[0] == "err":
        return a
    if b[0] == "err":
        return b
    x, y = a[1], b[1]
    if op == "+":
        return ("num", x + y)
    if op == "-":
        return ("num", x - y)
    if op == "*":
        return ("num", mul(x, y))
    if op == "/":
        return err(DIV0) if y == 0 else ("num", div_round(x * SCALE, y))
    return power(x, y)


class Sheet:
    def __init__(self, cells: dict[str, str]):
        self.raw = {k.upper(): v for k, v in cells.items() if v != ""}
        self.formulas = {k: parse_formula(v[1:]) for k, v in self.raw.items() if v.startswith("=")}
        self.edges = {k: set(references(e)) if e is not None else set() for k, e in self.formulas.items()}
        self.on_cycle = {k for k in self.formulas if self.reaches_itself(k)}
        self.values = {}

    def reaches_itself(self, start: str) -> bool:
        seen = set()
        stack = list(self.edges[start])
        while stack:
            cell = stack.pop()
            if cell == start:
                return True
            if cell in seen or cell not in self.edges:
                continue
            seen.add(cell)
            stack.extend(self.edges[cell])
        return False

    def value(self, cell: str):
        if cell in self.values:
            return self.values[cell]
        raw = self.raw.get(cell)
        if raw is None:
            v = EMPTY
        elif cell in self.on_cycle:
            v = err(CYCLE)
        elif cell in self.formulas:
            expr = self.formulas[cell]
            v = err(PARSE) if expr is None else self.eval(expr)
            if v == EMPTY:
                v = ("num", 0)
        else:
            units = parse_number(raw)
            v = ("text", raw) if units is None else ("num", units)
        self.values[cell] = v
        return v

    def eval(self, expr):
        match expr:
            case Num(units):
                return ("num", units)
            case Str(text):
                return ("text", text)
            case Ref(cell):
                return self.value(cell) if is_valid(cell) else err(REF)
            case Range():
                return err(VALUE)
            case Neg(operand):
                v = to_number(self.eval(operand))
                return ("num", -v[1]) if v[0] == "num" else v
            case Percent(operand):
                v = to_number(self.eval(operand))
                return ("num", div_round(v[1], 100)) if v[0] == "num" else v
            case Binary(op, left, right):
                a, b = self.eval(left), self.eval(right)
                if a[0] == "err":
                    return a
                if b[0] == "err":
                    return b
                if op == "&":
                    return ("text", to_text(a)[1] + to_text(b)[1])
                if op in COMPARISONS:
                    return compare(op, a, b)
                return arithmetic(op, a, b)
            case Call(name, args):
                return self.call(name, args)

    def call(self, name, args):
        if name in AGGREGATES:
            if not args:
                return err(VALUE)
            return self.aggregate(name, args)
        if name == "ROUND":
            if len(args) != 2:
                return err(VALUE)
            x = to_number(self.eval(args[0]))
            if x[0] == "err":
                return x
            d = to_number(self.eval(args[1]))
            if d[0] == "err":
                return d
            digits = abs(d[1]) // SCALE * (1 if d[1] >= 0 else -1)
            if digits >= 4:
                return x
            if 4 - digits > 18:
                return ("num", 0)
            factor = 10 ** (4 - digits)
            return ("num", div_round(x[1], factor) * factor)
        if name == "IF":
            if len(args) != 3:
                return err(VALUE)
            cond = to_number(self.eval(args[0]))
            if cond[0] == "err":
                return cond
            return self.eval(args[1] if cond[1] != 0 else args[2])
        if name == "COUNTIF":
            if len(args) != 2:
                return err(VALUE)
            return self.conditional(args[0], args[1], None)
        if name == "SUMIF":
            if len(args) not in (2, 3):
                return err(VALUE)
            return self.conditional(args[0], args[1], args[2] if len(args) == 3 else args[0])
        return err(NAME)

    def conditional(self, range_expr, criterion_expr, sum_expr):
        """COUNTIF when sum_expr is None, else SUMIF."""
        area = rectangle(range_expr)
        if area[0] == "err":
            return area
        if sum_expr is not None:
            target = sum_area(range_expr, sum_expr)
            if target[0] == "err":
                return target
            if target[2] > ord("Z") or target[3] > 99:
                return err(REF)
        crit = self.eval(criterion_expr)
        if crit[0] == "err":
            return crit
        op, operand = criterion(crit)
        left, top, right, bottom = area
        total = 0
        for row in range(top, bottom + 1):
            for col in range(left, right + 1):
                if not meets(self.value(f"{chr(col)}{row}"), op, operand):
                    continue
                if sum_expr is None:
                    total += SCALE
                    continue
                partner = self.value(f"{chr(target[0] + col - left)}{target[1] + row - top}")
                if partner[0] == "err":
                    return partner
                if partner[0] == "num":
                    total += partner[1]
        return ("num", total)

    def items(self, arg):
        match arg:
            case Ref(cell):
                cells = [cell] if is_valid(cell) else None
            case Range(first, last):
                cells = range_cells(first, last) if is_valid(first) and is_valid(last) else None
            case _:
                return [to_number(self.eval(arg))]
        if cells is None:
            return [err(REF)]
        return [v for v in map(self.value, cells) if v[0] in ("num", "err")]

    def aggregate(self, name, args):
        items = [item for arg in args for item in self.items(arg)]
        numbers = [v[1] for v in items if v[0] == "num"]
        if name == "COUNT":
            return ("num", len(numbers) * SCALE)
        for item in items:
            if item[0] == "err":
                return item
        if name == "SUM":
            return ("num", sum(numbers))
        if name == "MIN":
            return ("num", min(numbers, default=0))
        if name == "MAX":
            return ("num", max(numbers, default=0))
        if not numbers:
            return err(DIV0)
        return ("num", div_round(sum(numbers), len(numbers)))


def display(v) -> str:
    match v:
        case ("num", units):
            return format_number(units)
        case ("text", text) | ("err", text):
            return text
    raise AssertionError(v)


def evaluate(cells: dict[str, str]) -> dict[str, str]:
    """Evaluates a sheet: cell name -> raw text in, cell name -> display text out."""
    sheet = Sheet(cells)
    return {cell: display(sheet.value(cell)) for cell in sheet.raw}
