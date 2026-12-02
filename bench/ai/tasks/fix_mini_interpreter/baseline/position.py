from dataclasses import dataclass

# Columns from one tab stop to the next.
TAB_WIDTH = 4


@dataclass(frozen=True)
class Pos:
    """A place in a program's source. Lines and columns count from 1."""
    line: int
    column: int


def start() -> Pos:
    """Where a program's first character is."""
    return Pos(1, 1)


def step(pos: Pos, c: str) -> Pos:
    """Where the next character is after reading `c` at `pos`: a newline starts the next line at
    column 1, a tab moves to the next tab stop (columns 1, 5, 9, 13, ...), and every other
    character moves one column to the right."""
    if c == "\n":
        return Pos(pos.line + 1, 1)
    if c == "\t":
        return Pos(pos.line, ((pos.column - 1) // TAB_WIDTH + 1) * TAB_WIDTH + 1)
    return Pos(pos.line, pos.column + 1)


def advance(pos: Pos, chars: str) -> Pos:
    """Where the next character is after reading all of `chars` from `pos`."""
    for c in chars:
        pos = step(pos, c)
    return pos
