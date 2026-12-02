from dataclasses import dataclass


class TargetError(Exception):
    """Why a request target couldn't be split into path segments and query arguments.

    kind is "not_absolute" or "above_root" (text is the whole target) or "bad_escape"
    (text is the piece that couldn't be decoded).
    """

    def __init__(self, kind: str, text: str):
        super().__init__(kind, text)
        self.kind = kind
        self.text = text


@dataclass
class Target:
    """A request target, split and percent-decoded."""
    segments: list[str]
    query: dict[str, str]


def parse_target(target: str) -> Target:
    """Splits a request target such as "/users/./ada/../bob?x=1&y" into decoded path segments
    (["users", "bob"]) and query arguments ({"x": "1", "y": ""}). Raises TargetError.

    The path is the part before the first `?` and must start with `/`. Empty segments and `.`
    are dropped, and `..` drops the segment before it (an error at the root). Each remaining
    segment is percent-decoded on its own, so "a%2Fb" is the one segment "a/b".
    """
    path, sep, query_text = target.partition("?")
    if not path.startswith("/"):
        raise TargetError("not_absolute", target)
    segments: list[str] = []
    for raw in path.split("/"):
        if raw == "" or raw == ".":
            continue
        if raw == "..":
            if not segments:
                raise TargetError("above_root", target)
            segments.pop()
            continue
        segments.append(_decode(raw, plus_is_space=False))
    return Target(segments=segments, query=parse_query(query_text))


def parse_query(text: str) -> dict[str, str]:
    """Parses "a=1&b=two+words&c" into {"a": "1", "b": "two words", "c": ""}. Names and values are
    percent-decoded and `+` is a space. Empty pieces are skipped, and a later value for a name
    replaces an earlier one. Also used for form bodies. Raises TargetError.
    """
    out: dict[str, str] = {}
    for piece in text.split("&"):
        if piece == "":
            continue
        name, _, value = piece.partition("=")
        out[_decode(name, plus_is_space=True)] = _decode(value, plus_is_space=True)
    return out


def render_path(segments: list[str]) -> str:
    """The path for a list of segments: "/users/ada", or "/" for none."""
    return "/" + "/".join(segments)


def explain_target(error: TargetError) -> str:
    """A message for people: "target `users` must start with `/`", "target `/..` goes above the root"
    or "bad percent-escape in `a%2`"."""
    match error.kind:
        case "not_absolute":
            return f"target `{error.text}` must start with `/`"
        case "above_root":
            return f"target `{error.text}` goes above the root"
        case "bad_escape":
            return f"bad percent-escape in `{error.text}`"
    raise ValueError(f"unknown TargetError kind {error.kind!r}")


_HEX = "0123456789abcdefABCDEF"


def _decode(text: str, plus_is_space: bool) -> str:
    """Decodes %XX escapes (and `+` when plus_is_space). The decoded bytes must be UTF-8."""
    out = bytearray()
    i = 0
    while i < len(text):
        c = text[i]
        if c == "%":
            if i + 2 >= len(text) or text[i + 1] not in _HEX or text[i + 2] not in _HEX:
                raise TargetError("bad_escape", text)
            out.append(int(text[i + 1:i + 3], 16))
            i += 3
        else:
            out += (" " if c == "+" and plus_is_space else c).encode("utf-8")
            i += 1
    try:
        return out.decode("utf-8")
    except UnicodeDecodeError:
        raise TargetError("bad_escape", text) from None
