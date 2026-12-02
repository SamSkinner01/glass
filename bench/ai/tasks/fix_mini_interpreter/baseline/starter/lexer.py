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
            pos = Pos(pos.line, pos.column + end - i)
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
