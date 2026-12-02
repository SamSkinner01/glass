```python path=solution.py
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


def _ascii_alnum_dash(s: str) -> bool:
    return all(("A" <= c <= "Z") or ("a" <= c <= "z") or ("0" <= c <= "9") or c == "-" for c in s)


def _is_digits(s: str) -> bool:
    return bool(s) and all("0" <= c <= "9" for c in s)


def parse_version(text: str) -> Version:
    """Parses a version such as "1.0.0-rc.1+build.5"; raises SemverError."""
    core_end = len(text)
    for i, ch in enumerate(text):
        if ch in "-+":
            core_end = i
            break
    core = text[:core_end]
    parts = core.split(".")
    if len(parts) != 3 or not all(_is_digits(p) for p in parts):
        raise SemverError("bad_core", text)
    for p in parts:
        if len(p) > 1 and p[0] == "0":
            raise SemverError("leading_zero", p)
    major, minor, patch = (int(p) for p in parts)

    rest = text[core_end:]
    pre_text = None
    build_text = None
    if rest.startswith("-"):
        after = rest[1:]
        plus = after.find("+")
        if plus == -1:
            pre_text = after
        else:
            pre_text, build_text = after[:plus], after[plus + 1:]
    elif rest.startswith("+"):
        build_text = rest[1:]

    pre: list[str] = []
    if pre_text is not None:
        pre = pre_text.split(".")
        for ident in pre:
            if not ident or not _ascii_alnum_dash(ident):
                raise SemverError("bad_identifier", ident)
            if _is_digits(ident) and len(ident) > 1 and ident[0] == "0":
                raise SemverError("leading_zero", ident)

    build: list[str] = []
    if build_text is not None:
        build = build_text.split(".")
        for ident in build:
            if not ident or not _ascii_alnum_dash(ident):
                raise SemverError("bad_identifier", ident)

    return Version(major=major, minor=minor, patch=patch, pre=pre, build=build)


def _cmp(x, y) -> int:
    return (x > y) - (x < y)


def _compare_identifiers(x: str, y: str) -> int:
    x_num = _is_digits(x)
    y_num = _is_digits(y)
    if x_num and y_num:
        return _cmp(int(x), int(y))
    if x_num:
        return -1
    if y_num:
        return 1
    return _cmp(x, y)


def compare(a: Version, b: Version) -> int:
    """-1, 0 or 1 as `a` has lower, equal or higher precedence than `b`."""
    for x, y in ((a.major, b.major), (a.minor, b.minor), (a.patch, b.patch)):
        if x != y:
            return _cmp(x, y)
    if not a.pre and not b.pre:
        return 0
    if not a.pre:
        return 1
    if not b.pre:
        return -1
    for x, y in zip(a.pre, b.pre):
        result = _compare_identifiers(x, y)
        if result:
            return result
    return _cmp(len(a.pre), len(b.pre))


def sort_versions(texts: list[str]) -> list[str]:
    """The texts sorted by precedence, lowest first; raises SemverError."""
    parsed = [(text, parse_version(text)) for text in texts]
    parsed.sort(key=functools.cmp_to_key(lambda p, q: compare(p[1], q[1])))
    return [text for text, _ in parsed]
```
