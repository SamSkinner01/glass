from enum import Enum

from syntax import BinOp


class Assoc(Enum):
    """How a chain of operators of the same level groups."""
    LEFT = "left"            # `a - b - c` is `(a - b) - c`
    RIGHT = "right"          # `a ** b ** c` is `a ** (b ** c)`
    NON_ASSOC = "non_assoc"  # `a < b < c` is an error


# The level of `not` and of a `not` expression.
LEVEL_NOT = 3
# The level of prefix `-` and of a negation.
LEVEL_NEG = 7
# The level of calls, indexing, literals, names and anything in parentheses.
LEVEL_POSTFIX = 9

_LEVELS = {
    BinOp.OR: 1,
    BinOp.AND: 2,
    BinOp.EQ: 4, BinOp.NE: 4, BinOp.LT: 4, BinOp.LE: 4, BinOp.GT: 4, BinOp.GE: 4,
    BinOp.ADD: 5, BinOp.SUB: 5,
    BinOp.MUL: 6, BinOp.DIV: 6, BinOp.MOD: 6,
    BinOp.POW: 8,
}

_COMPARISONS = {BinOp.EQ, BinOp.NE, BinOp.LT, BinOp.LE, BinOp.GT, BinOp.GE}


def level(op: BinOp) -> int:
    """How tightly a binary operator binds: a higher level binds more tightly."""
    return _LEVELS[op]


def assoc(op: BinOp) -> Assoc:
    """How a binary operator groups with others of its level."""
    if op == BinOp.POW:
        return Assoc.RIGHT
    if op in _COMPARISONS:
        return Assoc.NON_ASSOC
    return Assoc.LEFT


def is_comparison(op: BinOp) -> bool:
    """Whether `op` compares two values."""
    return assoc(op) == Assoc.NON_ASSOC


def binop_of(text: str) -> BinOp | None:
    """The binary operator written `text`, if there is one."""
    for op in BinOp:
        if op.value == text:
            return op
    return None


def symbol(op: BinOp) -> str:
    """How a binary operator is written."""
    return op.value
