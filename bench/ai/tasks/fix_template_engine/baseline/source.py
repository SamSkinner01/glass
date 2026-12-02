from dataclasses import dataclass


@dataclass(frozen=True)
class Pos:
    """A place in a template's source. Lines and columns count from 1, and columns count characters."""
    line: int
    column: int


def start() -> Pos:
    """The start of a template."""
    return Pos(line=1, column=1)


def advance(pos: Pos, text: str) -> Pos:
    """Where reading `text` from `pos` ends: each newline starts the next line at column 1, and every
    other character moves one column to the right."""
    line, column = pos.line, pos.column
    for c in text:
        if c == "\n":
            line += 1
            column = 1
        else:
            column += 1
    return Pos(line=line, column=column)
