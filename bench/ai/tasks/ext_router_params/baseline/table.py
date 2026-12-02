from handlers import HANDLERS
from route import METHODS, Param, Route, Segment, Static, pattern, same_shape


class TableError(Exception):
    """Why a route table couldn't be loaded. line counts from 1.

    kind and details:
      "syntax": detail
      "unknown_method": method
      "bad_pattern": pattern, reason
      "unknown_handler": name
      "unknown_option": option
      "duplicate": method, pattern, first_line
      "conflict": pattern, other, other_line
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
    only `auth` is known. Then the route is compared with the routes on earlier lines: a route
    with the same shape (see route.same_shape) but different parameter names is a "conflict"
    with the first such route, whatever the methods, and a route with the same method and pattern
    is a "duplicate". Lines are checked from the top, and the first problem is raised.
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
        other = next((r for r in routes if same_shape(r.segments, segments)), None)
        if other is not None and other.segments != segments:
            raise TableError("conflict", line, pattern=words[1], other=pattern(other), other_line=other.line)
        first = next((r for r in routes if r.method == method and r.segments == segments), None)
        if first is not None:
            raise TableError("duplicate", line, method=method, pattern=words[1], first_line=first.line)
        routes.append(Route(method=method, segments=segments, handler=handler, auth=auth, line=line))
    return routes


def parse_pattern(text: str) -> list[Segment]:
    """Splits a pattern into segments, or raises ValueError(reason). "/" is the root, with no segments.
    Otherwise the pattern is `/` followed by segments separated by `/`, each checked from left to right:
    - a segment starting with `:` is a parameter. The rest of it is the name, which must be a
      lowercase ASCII letter or `_` followed by lowercase ASCII letters, digits and `_`, or it is
      "invalid parameter `:1d`" (the whole segment); a name used earlier in the pattern is
      "parameter `id` appears twice";
    - an empty segment (as in "/a//b" or "/a/") is "empty segment";
    - "." and ".." are "`.` and `..` are not allowed";
    - a segment may only use lowercase ASCII letters, digits, `-`, `_` and `.`; the first other
      character `c` is "invalid character `c`".
    """
    if not text.startswith("/"):
        raise ValueError("must start with `/`")
    if text == "/":
        return []
    segments: list[Segment] = []
    names: list[str] = []
    for segment in text[1:].split("/"):
        if segment.startswith(":"):
            name = segment[1:]
            if not _valid_param(name):
                raise ValueError(f"invalid parameter `{segment}`")
            if name in names:
                raise ValueError(f"parameter `{name}` appears twice")
            names.append(name)
            segments.append(Param(name=name))
            continue
        if not segment:
            raise ValueError("empty segment")
        if segment in (".", ".."):
            raise ValueError("`.` and `..` are not allowed")
        for c in segment:
            if not _static_char(c):
                raise ValueError(f"invalid character `{c}`")
        segments.append(Static(text=segment))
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
        case "duplicate":
            return f"line {error.line}: duplicate route `{d['method']} {d['pattern']}` (first on line {d['first_line']})"
        case "conflict":
            return f"line {error.line}: `{d['pattern']}` conflicts with `{d['other']}` on line {d['other_line']}"
    raise ValueError(f"unknown TableError kind {error.kind!r}")


def _valid_param(name: str) -> bool:
    return (name != "" and ("a" <= name[0] <= "z" or name[0] == "_")
            and all("a" <= c <= "z" or "0" <= c <= "9" or c == "_" for c in name))


def _static_char(c: str) -> bool:
    return "a" <= c <= "z" or "0" <= c <= "9" or c in "-_."
