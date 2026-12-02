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
                for item in values:
                    # Each iteration has its own variable, so functions created in the body keep
                    # the item of their own iteration.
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
