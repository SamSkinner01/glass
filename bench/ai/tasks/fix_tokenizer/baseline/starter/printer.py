from lexer import Ident, LParen, Number, Op, RParen, Str, Token


def render(tokens: list[Token]) -> str:
    """Writes tokens back as source text, separated by single spaces."""
    return " ".join(render_token(t) for t in tokens)


def render_token(token: Token) -> str:
    """One token as source text; strings are quoted, with \\, ", newline and tab escaped."""
    match token:
        case Number(text=t):
            return t
        case Ident(name=n):
            return n
        case Str(value=v):
            return '"' + _escape(v) + '"'
        case Op(symbol=s):
            return s
        case LParen():
            return "("
        case RParen():
            return ")"
    raise TypeError(f"not a token: {token!r}")


def _escape(value: str) -> str:
    return value.replace("\\", "\\\\").replace('"', '\\"').replace("\n", "\\n").replace("\t", "\\t")
