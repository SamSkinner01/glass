from dataclasses import dataclass
from enum import Enum

from position import Pos


class BinOp(Enum):
    """A binary operator; the value is how it is written."""
    OR = "or"
    AND = "and"
    EQ = "=="
    NE = "!="
    LT = "<"
    LE = "<="
    GT = ">"
    GE = ">="
    ADD = "+"
    SUB = "-"
    MUL = "*"
    DIV = "/"
    MOD = "%"
    POW = "**"


class UnOp(Enum):
    """A prefix operator."""
    NEG = "-"
    NOT = "not"


@dataclass(frozen=True)
class Param:
    """A parameter of a function, and where its name is."""
    name: str
    pos: Pos


# Expressions. `pos` is where the main token is: the operator of a unary or binary expression,
# the `(` of a call, the `[` of an indexing or a list, the `fn` of a function, and the token itself
# for a literal or a name.

@dataclass(frozen=True)
class IntLit:
    value: int
    pos: Pos


@dataclass(frozen=True)
class StrLit:
    value: str
    pos: Pos


@dataclass(frozen=True)
class BoolLit:
    value: bool
    pos: Pos


@dataclass(frozen=True)
class NilLit:
    pos: Pos


@dataclass(frozen=True)
class Name:
    name: str
    pos: Pos


@dataclass(frozen=True)
class ListLit:
    items: list
    pos: Pos


@dataclass(frozen=True)
class Func:
    """A function literal: `fn(a, b) { ... }`."""
    params: list[Param]
    body: list
    pos: Pos


@dataclass(frozen=True)
class Unary:
    op: UnOp
    operand: object
    pos: Pos


@dataclass(frozen=True)
class Binary:
    op: BinOp
    left: object
    right: object
    pos: Pos


@dataclass(frozen=True)
class Call:
    callee: object
    args: list
    pos: Pos


@dataclass(frozen=True)
class Index:
    target: object
    index: object
    pos: Pos


Expr = IntLit | StrLit | BoolLit | NilLit | Name | ListLit | Func | Unary | Binary | Call | Index


# Statements.

@dataclass(frozen=True)
class Let:
    """`let name = value;`, with `pos` at the name."""
    name: str
    value: Expr
    pos: Pos


@dataclass(frozen=True)
class Assign:
    """`name = value;`, with `pos` at the name."""
    name: str
    value: Expr
    pos: Pos


@dataclass(frozen=True)
class FnDecl:
    """`fn name(params) { body }`, with `pos` at the name."""
    name: str
    params: list[Param]
    body: list
    pos: Pos


@dataclass(frozen=True)
class If:
    """`if cond { ... } else { ... }`, with `pos` at the `if`. else_body is None without an
    `else`; an `else if` is an else body holding just the inner `if`."""
    cond: Expr
    then_body: list
    else_body: list | None
    pos: Pos


@dataclass(frozen=True)
class While:
    """`while cond { ... }`, with `pos` at the `while`."""
    cond: Expr
    body: list
    pos: Pos


@dataclass(frozen=True)
class For:
    """`for name in items { ... }`, with `pos` at the `for`."""
    name: str
    items: Expr
    body: list
    pos: Pos


@dataclass(frozen=True)
class Return:
    """`return;` (value None) or `return value;`, with `pos` at the `return`."""
    value: Expr | None
    pos: Pos


@dataclass(frozen=True)
class Block:
    """`{ ... }`."""
    body: list


@dataclass(frozen=True)
class Eval:
    """An expression followed by `;`."""
    expr: Expr


Stmt = Let | Assign | FnDecl | If | While | For | Return | Block | Eval
