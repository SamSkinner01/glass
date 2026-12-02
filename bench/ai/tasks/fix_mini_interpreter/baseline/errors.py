from position import Pos


class Diagnostic(Exception):
    """A problem found in a program, and where it is."""

    def __init__(self, pos: Pos, message: str):
        super().__init__(pos, message)
        self.pos = pos
        self.message = message


def describe(d: Diagnostic) -> str:
    """The diagnostic as people read it: "LINE:COLUMN: message"."""
    return f"{d.pos.line}:{d.pos.column}: {d.message}"


class TallyError(Exception):
    """A program failed. str(e) is the output printed before the failure (if it was running),
    followed by "LINE:COLUMN: message"."""
