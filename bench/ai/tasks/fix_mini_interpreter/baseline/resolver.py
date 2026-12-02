from errors import Diagnostic
from natives import BUILTINS
from position import Pos
from syntax import (Assign, Binary, Block, BoolLit, Call, Eval, Expr, FnDecl, For, Func, If, Index,
                    IntLit, Let, ListLit, Name, NilLit, Param, Return, Stmt, StrLit, Unary, While)


def resolve(program: list[Stmt]) -> dict[Pos, int]:
    """Checks a program's names before it runs, and works out which declaration each name refers
    to; raises Diagnostic.

    The scopes, from the outside in: the builtins, the program's top level, then one scope for each
    block, function, and `for` loop variable. A name refers to the innermost declaration of that
    name that comes before it in an enclosing scope. Returns, for each name that is used or
    assigned (by its position), how many scopes out its declaration is: 0 for the scope the name is
    in, 1 for the one around it, and so on."""
    r = Resolver()
    r.statements(program)
    return r.depths


class Resolver:
    def __init__(self):
        # The names declared so far in each open scope, innermost last.
        self.scopes: list[list[str]] = [list(BUILTINS), []]
        self.depths: dict[Pos, int] = {}
        # How many functions the code being resolved is inside.
        self.functions = 0

    def begin(self):
        self.scopes.append([])

    def end(self):
        self.scopes.pop()

    def declare(self, name: str, pos: Pos):
        """Declares `name` in the innermost scope; a scope can't declare a name twice."""
        if name in self.scopes[-1]:
            raise Diagnostic(pos, f"`{name}` is already declared in this scope")
        self.scopes[-1].append(name)

    def refer(self, name: str, pos: Pos):
        """Records how many scopes out the declaration of the name at `pos` is."""
        for i in range(len(self.scopes) - 1, -1, -1):
            if name in self.scopes[i]:
                self.depths[pos] = len(self.scopes) - 1 - i
                return
        raise Diagnostic(pos, f"undefined variable `{name}`")

    def statements(self, body: list[Stmt]):
        for s in body:
            self.statement(s)

    def block(self, body: list[Stmt]):
        """A block's statements, in a scope of their own."""
        self.begin()
        self.statements(body)
        self.end()

    def function(self, params: list[Param], body: list[Stmt]):
        """A function's parameters and body, which share one scope."""
        self.begin()
        self.functions += 1
        for p in params:
            self.declare(p.name, p.pos)
        self.statements(body)
        self.functions -= 1
        self.end()

    def statement(self, s: Stmt):
        match s:
            case Let(name, value, pos):
                self.expression(value)
                self.declare(name, pos)
            case Assign(name, value, pos):
                self.refer(name, pos)
                self.expression(value)
            case FnDecl(name, params, body, pos):
                self.declare(name, pos)
                self.function(params, body)
            case If(cond, then_body, else_body, _):
                self.expression(cond)
                self.block(then_body)
                if else_body is not None:
                    self.block(else_body)
            case While(cond, body, _):
                self.expression(cond)
                self.block(body)
            case For(name, items, body, pos):
                self.expression(items)
                self.begin()
                self.declare(name, pos)
                self.block(body)
                self.end()
            case Return(value, pos):
                if self.functions == 0:
                    raise Diagnostic(pos, "`return` outside a function")
                if value is not None:
                    self.expression(value)
            case Block(body):
                self.block(body)
            case Eval(expr):
                self.expression(expr)

    def expression(self, e: Expr):
        match e:
            case IntLit() | StrLit() | BoolLit() | NilLit():
                pass
            case Name(name, pos):
                self.refer(name, pos)
            case ListLit(items, _):
                for item in items:
                    self.expression(item)
            case Func(params, body, _):
                self.function(params, body)
            case Unary(_, operand, _):
                self.expression(operand)
            case Binary(_, left, right, _):
                self.expression(left)
                self.expression(right)
            case Call(callee, args, _):
                self.expression(callee)
                for arg in args:
                    self.expression(arg)
            case Index(target, index, _):
                self.expression(target)
                self.expression(index)
