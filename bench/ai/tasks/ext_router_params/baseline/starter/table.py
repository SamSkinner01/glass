from handlers import HANDLERS
from route import METHODS, Route


class TableError(Exception):
    """Why a route table couldn't be loaded. line counts from 1.

    kind and details:
      "syntax": detail
      "unknown_method": method
      "bad_pattern": pattern, reason
      "unknown_handler": name
      "unknown_option": option
    """

    def __init__(self, kind: str, line: int, **details):
        super().__init__(kind, line, details)
        self.kind = kind
        self.line = line
        self.details = details


def parse_table(text: str) -> list[Route]:
    """Reads a route table: one route per line, `METHOD PATTERN HANDLER [auth]`, with words separated
    by any whitespace. Blank lines and lines whose first non-blank character is `#` are skipped.
    Raises TableError.

    Each line is checked in this order: at least three words, the method (one of METHODS), the
    pattern (see parse_pattern), the handler (one of HANDLERS), then any further words, of which
    only `auth` is known. Lines are checked from the top, and the first problem is raised.
    """
    routes: list[Route] = []
    for i, raw in enumerate(text.splitlines()):
        line = i + 1
        trimmed = raw.strip()
        if not trimmed or trimmed.startswith("#"):
            continue
        words = trimmed.split()
        if len(words) < 3:
            raise TableError("syntax", line, detail=f"expected `METHOD PATTERN HANDLER`, got {len(words)} word(s)")
        method = words[0]
        if method not in METHODS:
            raise TableError("unknown_method", line, method=method)
        try:
            segments = parse_pattern(words[1])
        except ValueError as e:
            raise TableError("bad_pattern", line, pattern=words[1], reason=str(e)) from None
        handler = words[2]
        if handler not in HANDLERS:
            raise TableError("unknown_handler", line, name=handler)
        auth = False
        for option in words[3:]:
            if option != "auth":
                raise TableError("unknown_option", line, option=option)
            auth = True
        routes.append(Route(method=method, segments=segments, handler=handler, auth=auth, line=line))
    return routes


def parse_pattern(text: str) -> list[str]:
    """Splits a pattern into segments, or raises ValueError(reason). "/" is the root, with no segments.
    Otherwise the pattern is `/` followed by segments separated by `/`, each checked from left to right:
    - an empty segment (as in "/a//b" or "/a/") is "empty segment";
    - "." and ".." are "`.` and `..` are not allowed";
    - a segment may only use lowercase ASCII letters, digits, `-`, `_` and `.`; the first other
      character `c` is "invalid character `c`".
    """
    if not text.startswith("/"):
        raise ValueError("must start with `/`")
    if text == "/":
        return []
    segments: list[str] = []
    for segment in text[1:].split("/"):
        if not segment:
            raise ValueError("empty segment")
        if segment in (".", ".."):
            raise ValueError("`.` and `..` are not allowed")
        for c in segment:
            if not _static_char(c):
                raise ValueError(f"invalid character `{c}`")
        segments.append(segment)
    return segments


def explain(error: TableError) -> str:
    """A message for people, starting with the line: "line 3: unknown method `FETCH`"."""
    d = error.details
    match error.kind:
        case "syntax":
            return f"line {error.line}: {d['detail']}"
        case "unknown_method":
            return f"line {error.line}: unknown method `{d['method']}`"
        case "bad_pattern":
            return f"line {error.line}: bad pattern `{d['pattern']}`: {d['reason']}"
        case "unknown_handler":
            return f"line {error.line}: unknown handler `{d['name']}`"
        case "unknown_option":
            return f"line {error.line}: unknown option `{d['option']}`"
    raise ValueError(f"unknown TableError kind {error.kind!r}")


def _static_char(c: str) -> bool:
    return "a" <= c <= "z" or "0" <= c <= "9" or c in "-_."
