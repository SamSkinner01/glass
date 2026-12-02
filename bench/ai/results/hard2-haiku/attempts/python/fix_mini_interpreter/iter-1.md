```python path=lexer.py
from errors import Diagnostic
from position import Pos, advance, start, step
from tokens import Token, is_keyword

# Operators and punctuation two characters long. They win over their first character alone.
TWO_CHAR = {"==", "!=", "<=", ">=", "**"}

# Operators and punctuation one character long.
ONE_CHAR = set("()[]{},;=<>+-*/%")

ESCAPES = {"n": "\n", "t": "\t", "\\": "\\", '"': '"'}


def tokenize(source: str) -> list[Token]:
    """Splits a program into tokens; raises Diagnostic. The last token is always an "end" token,
    at the position just after the last character of the source.
    - Spaces, tabs, carriage returns and newlines separate tokens, and `#` starts a comment that
      runs to the end of the line.
    - A name is an ASCII letter or `_`, then ASCII letters, digits and `_`; keywords are names too.
    - An integer is a run of ASCII digits, at most 9223372036854775807.
    - A string is in double quotes, may span lines, and knows the escapes `\\n`, `\\t`, `\\\\`, `\\"`.
    """
    out: list[Token] = []
    pos = start()
    i = 0
    while i < len(source):
        c = source[i]
        if c in " \t\r\n":
            pos = step(pos, c)
            i += 1
        elif c == "#":
            while i < len(source) and source[i] != "\n":
                pos = step(pos, source[i])
                i += 1
        elif c == '"':
            value, end = _scan_string(source, i, pos)
            out.append(Token("str", source[i:end], pos, value))
            pos = advance(pos, source[i:end])
            i = end
        elif _is_digit(c):
            end = i
            while end < len(source) and _is_digit(source[end]):
                end += 1
            text = source[i:end]
            value = int(text)
            if value > 9223372036854775807:
                raise Diagnostic(pos, "integer literal too large")
            out.append(Token("int", text, pos, value))
            pos = Pos(pos.line, pos.column + end - i)
            i = end
        elif _starts_name(c):
            end = i + 1
            while end < len(source) and (_starts_name(source[end]) or _is_digit(source[end])):
                end += 1
            text = source[i:end]
            out.append(Token("keyword" if is_keyword(text) else "name", text, pos))
            pos = Pos(pos.line, pos.column + end - i)
            i = end
        else:
            pair = source[i:i + 2]
            if pair in TWO_CHAR:
                text = pair
            elif c in ONE_CHAR:
                text = c
            else:
                raise Diagnostic(pos, f"unexpected character `{c}`")
            out.append(Token("symbol", text, pos))
            pos = Pos(pos.line, pos.column + len(text))
            i += len(text)
    out.append(Token("end", "", pos))
    return out


def _scan_string(source: str, start_at: int, pos: Pos) -> tuple[str, int]:
    """Reads the string literal whose opening quote is source[start_at], at `pos`. Returns its value
    and the index just after its closing quote."""
    value = ""
    p = step(pos, '"')
    i = start_at + 1
    while i < len(source):
        c = source[i]
        if c == '"':
            return value, i + 1
        if c == "\\":
            if i + 1 >= len(source):
                break
            e = source[i + 1]
            if e not in ESCAPES:
                raise Diagnostic(p, f"invalid escape `\\{e}`")
            value += ESCAPES[e]
            p = advance(p, c + e)
            i += 2
        else:
            value += c
            p = step(p, c)
            i += 1
    raise Diagnostic(pos, "unterminated string")


def _starts_name(c: str) -> bool:
    return "a" <= c <= "z" or "A" <= c <= "Z" or c == "_"


def _is_digit(c: str) -> bool:
    return "0" <= c <= "9"
```

```python path=evaluator.py
from errors import Diagnostic
from frames import Frame
from natives import BUILTINS, arity_message, call_builtin, print_line
from ops import binary, unary
from position import Pos
from syntax import (Assign, Binary, BinOp, Block, BoolLit, Call, Eval, Expr, FnDecl, For, Func, If,
                    Index, IntLit, Let, ListLit, Name, NilLit, Return, Stmt, StrLit, Unary, While)
from values import Builtin, Closure, is_bool, is_int, is_list, is_str, type_name


class _Returning(Exception):
    """A `return` ran, with this value."""

    def __init__(self, value):
        super().__init__()
        self.value = value


class Machine:
    """A running program: its frames, the scope depths the resolver found, and the output so far."""

    def __init__(self, depths: dict[Pos, int]):
        self.depths = depths
        self.out = ""
        builtins = Frame(None)
        for name in BUILTINS:
            builtins.define(name, Builtin(name))
        # The frame of the program's top level, inside the builtins' frame.
        self.globals = Frame(builtins)

    def run(self, program: list[Stmt]):
        """Runs a resolved program's statements in the top-level frame; raises Diagnostic."""
        self.statements(program, self.globals)

    def statements(self, body: list[Stmt], env: Frame):
        for s in body:
            self.statement(s, env)

    def block(self, body: list[Stmt], env: Frame):
        """Runs a block's statements in a new frame inside `env`."""
        self.statements(body, Frame(env))

    def statement(self, s: Stmt, env: Frame):
        match s:
            case Let(name, value, _):
                env.define(name, self.eval(value, env))
            case Assign(name, value, pos):
                env.set(self.depths[pos], name, self.eval(value, env))
            case FnDecl(name, params, body, _):
                env.define(name, Closure(name, params, body, env))
            case If(cond, then_body, else_body, pos):
                if self.condition(cond, env, pos):
                    self.block(then_body, env)
                elif else_body is not None:
                    self.block(else_body, env)
            case While(cond, body, pos):
                while self.condition(cond, env, pos):
                    self.block(body, env)
            case For(name, items, body, pos):
                values = self.eval(items, env)
                if not is_list(values):
                    raise Diagnostic(pos, f"`for` needs a list, got {type_name(values)}")
                # Each iteration gets a loop variable of its own, in a frame around the body's frame.
                for item in values:
                    frame = Frame(env)
                    frame.define(name, item)
                    self.block(body, frame)
            case Return(value, _):
                raise _Returning(None if value is None else self.eval(value, env))
            case Block(body):
                self.block(body, env)
            case Eval(expr):
                self.eval(expr, env)

    def condition(self, cond: Expr, env: Frame, pos: Pos) -> bool:
        """An `if` or `while` condition, which must be a bool. `pos` is the keyword's position."""
        v = self.eval(cond, env)
        if not is_bool(v):
            raise Diagnostic(pos, f"condition must be a bool, got {type_name(v)}")
        return v

    def eval(self, e: Expr, env: Frame):
        match e:
            case IntLit(value, _) | StrLit(value, _) | BoolLit(value, _):
                return value
            case NilLit():
                return None
            case Name(name, pos):
                return env.get(self.depths[pos], name)
            case ListLit(items, _):
                return [self.eval(item, env) for item in items]
            case Func(params, body, _):
                return Closure("", params, body, env)
            case Unary(op, operand, pos):
                return unary(op, self.eval(operand, env), pos)
            case Binary(op, left, right, pos):
                if op in (BinOp.AND, BinOp.OR):
                    return self.logical(op, left, right, env, pos)
                a = self.eval(left, env)
                b = self.eval(right, env)
                return binary(op, a, b, pos)
            case Call(callee, args, pos):
                f = self.eval(callee, env)
                values = [self.eval(arg, env) for arg in args]
                return self.call(f, values, pos)
            case Index(target, index, pos):
                t = self.eval(target, env)
                i = self.eval(index, env)
                return _index_value(t, i, pos)
        raise AssertionError(f"unknown expression {e!r}")

    def logical(self, op: BinOp, left: Expr, right: Expr, env: Frame, pos: Pos) -> bool:
        """`and` and `or`: the left operand decides alone when it can, and the right one isn't
        evaluated then. Both must be bools."""
        a = _expect_bool(self.eval(left, env), op, pos)
        if (op == BinOp.AND and not a) or (op == BinOp.OR and a):
            return a
        return _expect_bool(self.eval(right, env), op, pos)

    def call(self, f, args: list, pos: Pos):
        if isinstance(f, Builtin):
            if f.name == "print":
                self.out += print_line(args)
                return None
            return call_builtin(f.name, args, pos)
        if isinstance(f, Closure):
            if len(args) != len(f.params):
                raise Diagnostic(pos, arity_message(len(f.params), len(args)))
            frame = Frame(f.env)
            for p, v in zip(f.params, args):
                frame.define(p.name, v)
            try:
                self.statements(f.body, frame)
            except _Returning as r:
                return r.value
            return None
        raise Diagnostic(pos, f"cannot call {type_name(f)}")


def _expect_bool(v, op: BinOp, pos: Pos) -> bool:
    if not is_bool(v):
        raise Diagnostic(pos, f"cannot apply `{op.value}` to {type_name(v)}")
    return v


def _index_value(target, index, pos: Pos):
    """target[index] for a list or a string (whose items are one-character strings)."""
    if not (is_list(target) or is_str(target)):
        raise Diagnostic(pos, f"cannot index {type_name(target)}")
    if not is_int(index):
        raise Diagnostic(pos, f"index must be an int, got {type_name(index)}")
    if index < 0 or index >= len(target):
        raise Diagnostic(pos, f"index {index} is out of range for length {len(target)}")
    return target[index]
```

```python path=ops.py
from errors import Diagnostic
from position import Pos
from prec import symbol
from syntax import BinOp, UnOp
from values import equal, is_bool, is_int, is_list, is_str, type_name


def binary(op: BinOp, left, right, pos: Pos):
    """Applies a binary operator other than `and` and `or`, which the evaluator handles itself, to
    two values; raises Diagnostic. `pos` is the operator's position, for errors."""
    if op == BinOp.EQ:
        return equal(left, right)
    if op == BinOp.NE:
        return not equal(left, right)
    if op in (BinOp.LT, BinOp.LE, BinOp.GT, BinOp.GE):
        return _compare(op, left, right, pos)
    if op == BinOp.ADD:
        return _add(left, right, pos)
    if op in (BinOp.SUB, BinOp.MUL, BinOp.DIV, BinOp.MOD, BinOp.POW):
        return _arithmetic(op, left, right, pos)
    raise AssertionError("`and` and `or` are evaluated by the evaluator")


def unary(op: UnOp, operand, pos: Pos):
    """Applies `-` to an int or `not` to a bool; raises Diagnostic."""
    if op == UnOp.NEG and is_int(operand):
        return -operand
    if op == UnOp.NOT and is_bool(operand):
        return not operand
    raise Diagnostic(pos, f"cannot apply `{op.value}` to {type_name(operand)}")


def floor_div(a: int, b: int) -> int:
    """a / b rounded down, toward negative infinity: 7 / 2 is 3 and -7 / 2 is -4."""
    return a // b


def floor_mod(a: int, b: int) -> int:
    """What is left of a after floor_div: it has the sign of b."""
    return a - b * floor_div(a, b)


def _mismatch(op: BinOp, left, right, pos: Pos) -> Diagnostic:
    return Diagnostic(pos, f"cannot apply `{symbol(op)}` to {type_name(left)} and {type_name(right)}")


def _compare(op: BinOp, left, right, pos: Pos) -> bool:
    if not ((is_int(left) and is_int(right)) or (is_str(left) and is_str(right))):
        raise _mismatch(op, left, right, pos)
    if op == BinOp.LT:
        return left < right
    if op == BinOp.LE:
        return left <= right
    if op == BinOp.GT:
        return left > right
    return left >= right


def _add(left, right, pos: Pos):
    if (is_int(left) and is_int(right)) or (is_str(left) and is_str(right)) or \
            (is_list(left) and is_list(right)):
        return left + right
    raise _mismatch(BinOp.ADD, left, right, pos)


def _arithmetic(op: BinOp, a, b, pos: Pos) -> int:
    if not (is_int(a) and is_int(b)):
        raise _mismatch(op, a, b, pos)
    if op == BinOp.SUB:
        return a - b
    if op == BinOp.MUL:
        return a * b
    if op in (BinOp.DIV, BinOp.MOD):
        if b == 0:
            raise Diagnostic(pos, "division by zero")
        return floor_div(a, b) if op == BinOp.DIV else floor_mod(a, b)
    if b < 0:
        raise Diagnostic(pos, "negative exponent")
    return a ** b
```

```python path=parsing.py
from errors import Diagnostic
from prec import LEVEL_NEG, LEVEL_NOT, Assoc, assoc, binop_of, is_comparison, level
from syntax import (Assign, Binary, Block, BoolLit, Call, Eval, Expr, FnDecl, For, Func, If, Index,
                    IntLit, Let, ListLit, Name, NilLit, Param, Return, Stmt, StrLit, Unary, UnOp, While)
from tokens import Token, describe_token, token_is

# The level that admits every expression.
LOWEST = 1


def parse_program(tokens: list[Token]) -> list[Stmt]:
    """Builds the syntax tree of a program from its tokens, which end with an "end" token; raises
    Diagnostic."""
    p = Parser(tokens)
    out: list[Stmt] = []
    while not p.at_end():
        out.append(p.statement())
    return out


def _right_level(op) -> int:
    """The level of the right operand of `op`: one above the operator's own level, except for the
    right-associative `**`, whose right operand is read like the operand of a prefix `-`."""
    if assoc(op) == Assoc.RIGHT:
        return LEVEL_NEG
    return level(op) + 1


def _binop_token(t: Token):
    """The binary operator a token stands for, if any."""
    if t.kind in ("symbol", "keyword"):
        return binop_of(t.text)
    return None


class Parser:
    """Reads tokens from left to right."""

    def __init__(self, tokens: list[Token]):
        self.tokens = tokens
        self.at = 0

    def peek(self) -> Token:
        return self.tokens[self.at]

    def peek_second(self) -> Token:
        """The token after the next one (the "end" token if there is none)."""
        return self.tokens[min(self.at + 1, len(self.tokens) - 1)]

    def at_end(self) -> bool:
        return self.peek().kind == "end"

    def check(self, text: str) -> bool:
        """Whether the next token is the symbol or keyword `text`."""
        return token_is(self.peek(), text)

    def bump(self) -> Token:
        """Takes the next token. The "end" token is never passed."""
        t = self.tokens[self.at]
        if self.at < len(self.tokens) - 1:
            self.at += 1
        return t

    def unexpected(self, what: str) -> Diagnostic:
        """"expected WHAT, found TOKEN", at the next token."""
        t = self.peek()
        return Diagnostic(t.pos, f"expected {what}, found {describe_token(t)}")

    def expect(self, text: str) -> Token:
        """Takes the symbol or keyword `text`."""
        if self.check(text):
            return self.bump()
        raise self.unexpected(f"`{text}`")

    def name(self) -> Param:
        """Takes a name."""
        t = self.peek()
        if t.kind != "name":
            raise self.unexpected("a name")
        self.bump()
        return Param(t.text, t.pos)

    def statement(self) -> Stmt:
        t = self.peek()
        if self.check("let"):
            self.bump()
            name = self.name()
            self.expect("=")
            value = self.expression(LOWEST)
            self.expect(";")
            return Let(name.name, value, name.pos)
        if self.check("fn") and self.peek_second().kind == "name":
            self.bump()
            name = self.name()
            params = self.params()
            body = self.block()
            return FnDecl(name.name, params, body, name.pos)
        if self.check("if"):
            return self.if_statement()
        if self.check("while"):
            self.bump()
            cond = self.expression(LOWEST)
            body = self.block()
            return While(cond, body, t.pos)
        if self.check("for"):
            self.bump()
            name = self.name()
            self.expect("in")
            items = self.expression(LOWEST)
            body = self.block()
            return For(name.name, items, body, t.pos)
        if self.check("return"):
            self.bump()
            if self.check(";"):
                self.bump()
                return Return(None, t.pos)
            value = self.expression(LOWEST)
            self.expect(";")
            return Return(value, t.pos)
        if self.check("{"):
            return Block(self.block())
        if t.kind == "name" and token_is(self.peek_second(), "="):
            name = self.name()
            self.bump()
            value = self.expression(LOWEST)
            self.expect(";")
            return Assign(name.name, value, name.pos)
        e = self.expression(LOWEST)
        self.expect(";")
        return Eval(e)

    def if_statement(self) -> Stmt:
        t = self.bump()
        cond = self.expression(LOWEST)
        then_body = self.block()
        else_body = None
        if self.check("else"):
            self.bump()
            if self.check("if"):
                else_body = [self.if_statement()]
            else:
                else_body = self.block()
        return If(cond, then_body, else_body, t.pos)

    def block(self) -> list[Stmt]:
        """`{`, statements, `}`."""
        self.expect("{")
        body: list[Stmt] = []
        while not self.check("}"):
            if self.at_end():
                raise self.unexpected("`}`")
            body.append(self.statement())
        self.bump()
        return body

    def params(self) -> list[Param]:
        """`(`, names separated by commas, `)`."""
        self.expect("(")
        out: list[Param] = []
        if self.check(")"):
            self.bump()
            return out
        out.append(self.name())
        while self.check(","):
            self.bump()
            out.append(self.name())
        self.expect(")")
        return out

    def expressions(self, close: str) -> list[Expr]:
        """Expressions separated by commas, then `close`."""
        out: list[Expr] = []
        if self.check(close):
            self.bump()
            return out
        out.append(self.expression(LOWEST))
        while self.check(","):
            self.bump()
            out.append(self.expression(LOWEST))
        self.expect(close)
        return out

    def expression(self, min_level: int) -> Expr:
        """An expression whose binary operators outside parentheses all have a level of at least
        `min_level`. Operators of one level group as `assoc` says, and a comparison can't follow
        another comparison of the same chain."""
        left = self.prefix()
        after_comparison = False
        while True:
            t = self.peek()
            op = _binop_token(t)
            if op is None or level(op) < min_level:
                break
            if is_comparison(op) and after_comparison:
                raise Diagnostic(t.pos, "comparison operators cannot be chained")
            self.bump()
            right = self.expression(_right_level(op))
            left = Binary(op, left, right, t.pos)
            after_comparison = is_comparison(op)
        return left

    def prefix(self) -> Expr:
        """A prefix operator and its operand, or a primary expression and its calls and indexing."""
        t = self.peek()
        if self.check("-"):
            self.bump()
            operand = self.expression(LEVEL_NEG)
            return Unary(UnOp.NEG, operand, t.pos)
        if self.check("not"):
            self.bump()
            operand = self.expression(LEVEL_NOT)
            return Unary(UnOp.NOT, operand, t.pos)
        return self.postfix(self.primary())

    def primary(self) -> Expr:
        t = self.peek()
        if t.kind == "int":
            self.bump()
            return IntLit(t.value, t.pos)
        if t.kind == "str":
            self.bump()
            return StrLit(t.value, t.pos)
        if t.kind == "name":
            self.bump()
            return Name(t.text, t.pos)
        if t.kind == "keyword":
            if t.text in ("true", "false"):
                self.bump()
                return BoolLit(t.text == "true", t.pos)
            if t.text == "nil":
                self.bump()
                return NilLit(t.pos)
            if t.text == "fn":
                self.bump()
                params = self.params()
                body = self.block()
                return Func(params, body, t.pos)
        if t.kind == "symbol":
            if t.text == "(":
                self.bump()
                inner = self.expression(LOWEST)
                self.expect(")")
                return inner
            if t.text == "[":
                self.bump()
                items = self.expressions("]")
                return ListLit(items, t.pos)
        raise self.unexpected("an expression")

    def postfix(self, e: Expr) -> Expr:
        """Calls `f(a, b)` and indexing `xs[i]` after `e`, any number of them."""
        while self.check("(") or self.check("["):
            t = self.bump()
            if t.text == "(":
                args = self.expressions(")")
                e = Call(e, args, t.pos)
            else:
                index = self.expression(LOWEST)
                self.expect("]")
                e = Index(e, index, t.pos)
        return e
```

```python path=pretty.py
from prec import LEVEL_NEG, LEVEL_NOT, LEVEL_POSTFIX, is_comparison, level, symbol
from syntax import (Assign, Binary, BinOp, Block, Call, Eval, Expr, FnDecl, For, Func, If, Index,
                    IntLit, Let, ListLit, Name, NilLit, BoolLit, Param, Return, Stmt, StrLit, Unary,
                    UnOp, While)
from tokens import quote


def format_program(program: list[Stmt]) -> str:
    """Writes a program in the canonical layout: one statement per line, four spaces of indentation
    per block, single spaces around binary operators and after commas, and only the parentheses
    the tree needs. Every line ends with a newline."""
    return "".join(_statement(s, 0) for s in program)


def _indent(depth: int) -> str:
    return "    " * depth


def _statement(s: Stmt, depth: int) -> str:
    """A statement at `depth` levels of indentation, with its newline."""
    match s:
        case Let(name, value, _):
            text = f"let {name} = {_expr(value, depth)};"
        case Assign(name, value, _):
            text = f"{name} = {_expr(value, depth)};"
        case FnDecl(name, params, body, _):
            text = f"fn {name}({_param_list(params)}) {_block(body, depth)}"
        case If(cond, then_body, else_body, _):
            text = _if_chain(cond, then_body, else_body, depth)
        case While(cond, body, _):
            text = f"while {_expr(cond, depth)} {_block(body, depth)}"
        case For(name, items, body, _):
            text = f"for {name} in {_expr(items, depth)} {_block(body, depth)}"
        case Return(value, _):
            text = "return;" if value is None else f"return {_expr(value, depth)};"
        case Block(body):
            text = _block(body, depth)
        case Eval(e):
            text = f"{_expr(e, depth)};"
        case _:
            raise AssertionError(f"unknown statement {s!r}")
    return f"{_indent(depth)}{text}\n"


def _if_chain(cond: Expr, then_body: list[Stmt], else_body: list[Stmt] | None, depth: int) -> str:
    """`if ... { ... }`, then ` else if ...` for an else body that is just one `if`, or
    ` else { ... }`."""
    head = f"if {_expr(cond, depth)} {_block(then_body, depth)}"
    if else_body is None:
        return head
    if len(else_body) == 1 and isinstance(else_body[0], If):
        inner = else_body[0]
        return f"{head} else {_if_chain(inner.cond, inner.then_body, inner.else_body, depth)}"
    return f"{head} else {_block(else_body, depth)}"


def _block(body: list[Stmt], depth: int) -> str:
    """`{`, the statements one level deeper, then `}` at `depth` (with no newline after it)."""
    return "{\n" + "".join(_statement(s, depth + 1) for s in body) + _indent(depth) + "}"


def _param_list(params: list[Param]) -> str:
    return ", ".join(p.name for p in params)


def _expr_level(e: Expr) -> int:
    """How tightly an expression binds, on the levels of `prec`."""
    if isinstance(e, Binary):
        return level(e.op)
    if isinstance(e, Unary):
        return LEVEL_NEG if e.op == UnOp.NEG else LEVEL_NOT
    return LEVEL_POSTFIX


def _expr(e: Expr, depth: int) -> str:
    """An expression in a statement at `depth`; the body of a function literal goes one level
    deeper."""
    match e:
        case IntLit(value, _):
            return str(value)
        case StrLit(value, _):
            return quote(value)
        case BoolLit(value, _):
            return "true" if value else "false"
        case NilLit():
            return "nil"
        case Name(name, _):
            return name
        case ListLit(items, _):
            return "[" + ", ".join(_expr(i, depth) for i in items) + "]"
        case Func(params, body, _):
            return f"fn({_param_list(params)}) {_block(body, depth)}"
        case Unary(op, operand, _):
            if op == UnOp.NEG:
                return "-" + _operand(operand, LEVEL_NEG, depth)
            return "not " + _operand(operand, LEVEL_NOT, depth)
        case Binary(op, left, right, _):
            # The minimum levels of the operands, from the table of parentheses.
            if op == BinOp.POW:
                left_min, right_min = LEVEL_POSTFIX, LEVEL_NEG
            elif is_comparison(op):
                left_min = right_min = level(op) + 1
            else:
                left_min, right_min = level(op), level(op) + 1
            return (f"{_operand(left, left_min, depth)} {symbol(op)} "
                    f"{_operand(right, right_min, depth)}")
        case Call(callee, args, _):
            f = _operand(callee, LEVEL_POSTFIX, depth)
            return f + "(" + ", ".join(_expr(a, depth) for a in args) + ")"
        case Index(target, index, _):
            return f"{_operand(target, LEVEL_POSTFIX, depth)}[{_expr(index, depth)}]"
    raise AssertionError(f"unknown expression {e!r}")


def _operand(e: Expr, min_level: int, depth: int) -> str:
    """An operand written in parentheses when it binds less tightly than `min_level`."""
    text = _expr(e, depth)
    return f"({text})" if _expr_level(e) < min_level else text
```

```python path=tokens.py
from dataclasses import dataclass

from position import Pos

# The words that can't be names.
KEYWORDS = {"and", "else", "false", "fn", "for", "if", "in", "let", "nil", "not", "or", "return",
            "true", "while"}


@dataclass(frozen=True)
class Token:
    """A token, its text as written in the source, and where its first character is.

    kind is "int" (value: the int), "str" (value: the string with its escapes decoded), "name",
    "keyword", "symbol" (an operator or punctuation: `(`, `**`, `;`, ...) or "end" (the end of
    the source)."""
    kind: str
    text: str
    pos: Pos
    value: object = None


def is_keyword(word: str) -> bool:
    return word in KEYWORDS


def token_is(token: Token, text: str) -> bool:
    """Whether `token` is the symbol or keyword written `text`."""
    return token.kind in ("symbol", "keyword") and token.text == text


def describe_token(token: Token) -> str:
    """How an error message names a token: `end of input`, `a string`, or its text in backticks."""
    if token.kind == "end":
        return "end of input"
    if token.kind == "str":
        return "a string"
    return f"`{token.text}`"


def quote(text: str) -> str:
    """A string literal that reads back as `text`: in double quotes, with `\\`, `"`, newline and tab
    written as `\\\\`, `\\"`, `\\n` and `\\t`."""
    out = '"'
    for c in text:
        if c == "\\":
            out += "\\\\"
        elif c == '"':
            out += '\\"'
        elif c == "\n":
            out += "\\n"
        elif c == "\t":
            out += "\\t"
        else:
            out += c
    return out + '"'
```
