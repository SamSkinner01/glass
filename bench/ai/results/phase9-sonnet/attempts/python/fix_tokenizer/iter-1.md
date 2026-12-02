Bugs fixed in `lexer.py`: the last word was never flushed at end of input, `<=` was missing from the two-character operators, and the escape handler advanced by 1 instead of 2.

```python path=lexer.py
from dataclasses import dataclass


@dataclass(frozen=True)
class Number:
    text: str


@dataclass(frozen=True)
class Ident:
    name: str


@dataclass(frozen=True)
class Str:
    value: str


@dataclass(frozen=True)
class Op:
    symbol: str


@dataclass(frozen=True)
class LParen:
    pass


@dataclass(frozen=True)
class RParen:
    pass


Token = Number | Ident | Str | Op | LParen | RParen


class LexError(Exception):
    """Why a source text couldn't be tokenized. Positions are 0-based character indices.

    kind is "unexpected_char" (char and position are set), "unterminated_string"
    or "bad_escape" (position is set).
    """

    def __init__(self, kind: str, position: int, char: str | None = None):
        super().__init__(kind, position, char)
        self.kind = kind
        self.position = position
        self.char = char


TWO_CHAR_OPS = ["==", "!=", "<=", ">=", "&&", "||"]
ONE_CHAR_OPS = "+-*/%=!<>"


def tokenize(source: str) -> list[Token]:
    """Splits `source` into tokens; raises LexError."""
    tokens = []
    word = ""
    word_start = 0
    i = 0
    while i < len(source):
        c = source[i]
        if _is_word_char(c):
            if not word:
                word_start = i
            word += c
            i += 1
            continue
        if word:
            tokens.append(_classify(word, word_start))
            word = ""
        if c in " \t\r\n":
            i += 1
        elif c == "#":
            while i < len(source) and source[i] != "\n":
                i += 1
        elif c == "(":
            tokens.append(LParen())
            i += 1
        elif c == ")":
            tokens.append(RParen())
            i += 1
        elif c == '"':
            value, i = _read_string(source, i)
            tokens.append(Str(value))
        else:
            two = source[i:i + 2] if i + 1 < len(source) else ""
            if two in TWO_CHAR_OPS:
                tokens.append(Op(two))
                i += 2
            elif c in ONE_CHAR_OPS:
                tokens.append(Op(c))
                i += 1
            else:
                raise LexError("unexpected_char", position=i, char=c)
    if word:
        tokens.append(_classify(word, word_start))
    return tokens


def _is_word_char(c: str) -> bool:
    return ("a" <= c <= "z") or ("A" <= c <= "Z") or ("0" <= c <= "9") or c == "_" or c == "."


def _is_digit(c: str) -> bool:
    return "0" <= c <= "9"


def _classify(word: str, start: int) -> Token:
    if not _is_digit(word[0]):
        for j, ch in enumerate(word):
            if ch == ".":
                raise LexError("unexpected_char", position=start + j, char=".")
        return Ident(word)
    j = 0
    while j < len(word) and _is_digit(word[j]):
        j += 1
    if j < len(word) and word[j] == "." and j + 1 < len(word) and _is_digit(word[j + 1]):
        j += 1
        while j < len(word) and _is_digit(word[j]):
            j += 1
    if j < len(word):
        raise LexError("unexpected_char", position=start + j, char=word[j])
    return Number(word)


ESCAPES = {'"': '"', "\\": "\\", "n": "\n", "t": "\t"}


def _read_string(source: str, start: int) -> tuple[str, int]:
    value = ""
    i = start + 1
    while i < len(source):
        c = source[i]
        if c == '"':
            return value, i + 1
        if c == "\\":
            if i + 1 >= len(source):
                raise LexError("unterminated_string", position=start)
            decoded = ESCAPES.get(source[i + 1])
            if decoded is None:
                raise LexError("bad_escape", position=i)
            value += decoded
            i += 2
        else:
            value += c
            i += 1
    raise LexError("unterminated_string", position=start)
```
