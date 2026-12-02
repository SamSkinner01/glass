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
