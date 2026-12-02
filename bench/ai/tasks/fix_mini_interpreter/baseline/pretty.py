from prec import LEVEL_NEG, LEVEL_NOT, LEVEL_POSTFIX, Assoc, assoc, level, symbol
from syntax import (Assign, Binary, Block, Call, Eval, Expr, FnDecl, For, Func, If, Index, IntLit,
                    Let, ListLit, Name, NilLit, BoolLit, Param, Return, Stmt, StrLit, Unary, UnOp,
                    While)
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
            # The parser reads a left operand of the operator's own level only for a
            # left-associative operator, and a right operand of its own level only for `**`,
            # whose right operand is read like the operand of a prefix `-`.
            p = level(op)
            kind = assoc(op)
            if kind == Assoc.LEFT:
                min_left, min_right = p, p + 1
            elif kind == Assoc.RIGHT:
                min_left, min_right = p + 1, LEVEL_NEG
            else:
                min_left, min_right = p + 1, p + 1
            return f"{_operand(left, min_left, depth)} {symbol(op)} {_operand(right, min_right, depth)}"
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
