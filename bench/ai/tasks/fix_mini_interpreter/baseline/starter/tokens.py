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
