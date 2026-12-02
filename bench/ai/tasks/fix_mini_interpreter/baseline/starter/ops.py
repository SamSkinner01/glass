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
    q = abs(a) // abs(b)
    if (a < 0) != (b < 0):
        q = -q
    # q is rounded toward zero now, which is one too high for a negative quotient that isn't
    # exact.
    if q * b != a and a < 0:
        q -= 1
    return q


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
