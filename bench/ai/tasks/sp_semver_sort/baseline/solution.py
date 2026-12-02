import functools
from dataclasses import dataclass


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


DIGITS = set("0123456789")
IDENT_CHARS = set("0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz-")


def _is_numeric(s: str) -> bool:
    return s != "" and set(s) <= DIGITS


def parse_version(text: str) -> Version:
    """Parses a SemVer 2.0.0 version; raises SemverError."""
    cut = len(text)
    for i, c in enumerate(text):
        if c in "-+":
            cut = i
            break
    core, rest = text[:cut], text[cut:]
    pre_text = build_text = None
    if rest.startswith("-"):
        plus = rest.find("+")
        if plus < 0:
            pre_text = rest[1:]
        else:
            pre_text, build_text = rest[1:plus], rest[plus + 1:]
    elif rest.startswith("+"):
        build_text = rest[1:]
    parts = core.split(".")
    if len(parts) != 3 or not all(_is_numeric(p) for p in parts):
        raise SemverError("bad_core", text)
    for p in parts:
        if len(p) > 1 and p[0] == "0":
            raise SemverError("leading_zero", p)
    pre = pre_text.split(".") if pre_text is not None else []
    for ident in pre:
        if ident == "" or not set(ident) <= IDENT_CHARS:
            raise SemverError("bad_identifier", ident)
        if _is_numeric(ident) and len(ident) > 1 and ident[0] == "0":
            raise SemverError("leading_zero", ident)
    build = build_text.split(".") if build_text is not None else []
    for ident in build:
        if ident == "" or not set(ident) <= IDENT_CHARS:
            raise SemverError("bad_identifier", ident)
    return Version(int(parts[0]), int(parts[1]), int(parts[2]), pre, build)


def _cmp(x, y):
    return (x > y) - (x < y)


def compare(a: Version, b: Version) -> int:
    """-1, 0 or 1 by SemVer precedence; build metadata is ignored."""
    c = _cmp((a.major, a.minor, a.patch), (b.major, b.minor, b.patch))
    if c:
        return c
    if not a.pre or not b.pre:
        return _cmp(not a.pre, not b.pre)
    for x, y in zip(a.pre, b.pre):
        xn, yn = _is_numeric(x), _is_numeric(y)
        if xn and yn:
            c = _cmp(int(x), int(y))
        elif xn != yn:
            c = -1 if xn else 1
        else:
            c = _cmp(x, y)
        if c:
            return c
    return _cmp(len(a.pre), len(b.pre))


def sort_versions(texts: list[str]) -> list[str]:
    """The texts sorted by precedence, lowest first; raises SemverError for the first invalid one."""
    parsed = [(t, parse_version(t)) for t in texts]
    parsed.sort(key=functools.cmp_to_key(lambda x, y: compare(x[1], y[1])))
    return [t for t, _ in parsed]
