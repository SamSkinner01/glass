```python path=solution.py
from dataclasses import dataclass
from functools import cmp_to_key

_DIGITS = "0123456789"
_IDENT_CHARS = set("abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789-")


@dataclass(frozen=True)
class Version:
    """A parsed semantic version."""
    major: int
    minor: int
    patch: int
    pre: list[str]
    build: list[str]


class SemverError(Exception):
    """Why a version string couldn't be parsed.

    kind is "bad_core", "leading_zero" or "bad_identifier"; text is the offending
    text (the whole input for "bad_core", otherwise the identifier).
    """

    def __init__(self, kind: str, text: str):
        super().__init__(kind, text)
        self.kind = kind
        self.text = text


def _is_numeric(s: str) -> bool:
    return s != "" and all(c in _DIGITS for c in s)


def _check_identifiers(idents: list[str], numeric_zero_check: bool) -> None:
    for ident in idents:
        if ident == "" or not all(c in _IDENT_CHARS for c in ident):
            raise SemverError("bad_identifier", ident)
        if numeric_zero_check and _is_numeric(ident) and len(ident) > 1 and ident[0] == "0":
            raise SemverError("leading_zero", ident)


def parse_version(text: str) -> Version:
    """Parses a version such as "1.0.0-rc.1+build.5"; raises SemverError."""
    cut = len(text)
    for i, ch in enumerate(text):
        if ch in "-+":
            cut = i
            break
    core = text[:cut]
    rest = text[cut:]

    parts = core.split(".")
    if len(parts) != 3 or not all(_is_numeric(p) for p in parts):
        raise SemverError("bad_core", text)
    for p in parts:
        if len(p) > 1 and p[0] == "0":
            raise SemverError("leading_zero", p)

    pre: list[str] = []
    build: list[str] = []
    pre_text = None
    build_text = None
    if rest.startswith("-"):
        body = rest[1:]
        plus = body.find("+")
        if plus == -1:
            pre_text = body
        else:
            pre_text = body[:plus]
            build_text = body[plus + 1:]
    elif rest.startswith("+"):
        build_text = rest[1:]

    if pre_text is not None:
        pre = pre_text.split(".")
        _check_identifiers(pre, True)
    if build_text is not None:
        build = build_text.split(".")
        _check_identifiers(build, False)

    return Version(int(parts[0]), int(parts[1]), int(parts[2]), pre, build)


def _cmp(x, y) -> int:
    return (x > y) - (x < y)


def compare(a: Version, b: Version) -> int:
    """-1, 0 or 1 as `a` has lower, equal or higher precedence than `b`."""
    c = _cmp((a.major, a.minor, a.patch), (b.major, b.minor, b.patch))
    if c:
        return c
    if not a.pre and not b.pre:
        return 0
    if not a.pre:
        return 1
    if not b.pre:
        return -1
    for x, y in zip(a.pre, b.pre):
        xn, yn = _is_numeric(x), _is_numeric(y)
        if xn and yn:
            c = _cmp(int(x), int(y))
        elif xn:
            c = -1
        elif yn:
            c = 1
        else:
            c = _cmp(x, y)
        if c:
            return c
    return _cmp(len(a.pre), len(b.pre))


def sort_versions(texts: list[str]) -> list[str]:
    """The texts sorted by precedence, lowest first; raises SemverError."""
    parsed = [(parse_version(t), t) for t in texts]
    parsed.sort(key=cmp_to_key(lambda x, y: compare(x[0], y[0])))
    return [t for _, t in parsed]
```
