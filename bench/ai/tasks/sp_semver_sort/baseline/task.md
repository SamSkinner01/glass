# Parse and sort semantic versions

Write the Python module `solution.py`. It parses [Semantic Versioning 2.0.0](https://semver.org) strings, compares them by precedence, and sorts them.

## What to implement

```python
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


def parse_version(text: str) -> Version:
    """Parses a version such as "1.0.0-rc.1+build.5"; raises SemverError."""


def compare(a: Version, b: Version) -> int:
    """-1, 0 or 1 as `a` has lower, equal or higher precedence than `b`."""


def sort_versions(texts: list[str]) -> list[str]:
    """The texts sorted by precedence, lowest first; raises SemverError."""
```

Include `Version` and `SemverError` exactly as shown.

## Syntax

A version is `MAJOR.MINOR.PATCH`, optionally followed by `-PRERELEASE`, optionally followed by `+BUILD`. Nothing is trimmed: any other character, including whitespace, makes the version invalid.

- The **core** is everything before the first `-` or `+`. It must be exactly three dot-separated parts, each one or more ASCII digits. Otherwise raise `SemverError("bad_core", text)`, where `text` is the **whole input**.
- No core part may have a leading zero (`0` is fine, `01` is not): `SemverError("leading_zero", part)`. Core parts are checked left to right, after the `bad_core` check.
- If the core is followed by `-`, the **pre-release** runs from after that `-` to the first `+` (or the end). It is split on `.` into identifiers. Each must be non-empty and use only ASCII letters, ASCII digits and `-`; otherwise `SemverError("bad_identifier", identifier)` (`""` for an empty one). A **numeric** identifier (only digits) must not have a leading zero: `SemverError("leading_zero", identifier)`. `0a` is not numeric, so it is fine.
- If a `+` follows, the **build** is everything after the first `+`. It is split on `.` the same way, and each identifier must be non-empty and use only ASCII letters, digits and `-` (`bad_identifier`); leading zeros are allowed here.
- Errors are checked in this order: the core, then the pre-release identifiers left to right, then the build identifiers left to right. The first problem is raised.
- `pre` and `build` hold the identifiers in order, and are empty lists when that section is absent.

Examples: `"1.0.0-x-y-z.--"` has `pre == ["x-y-z", "--"]`; `"1.2.3-"` raises `("bad_identifier", "")`; `"1.2.3+a+b"` raises `("bad_identifier", "a+b")`; `"01.x.3"` raises `("bad_core", "01.x.3")`.

## Precedence

1. Compare `major`, `minor` and `patch` numerically, in that order.
2. If they are equal, a version **without** a pre-release has higher precedence than one with a pre-release.
3. Otherwise compare the pre-release identifiers left to right: two numeric identifiers compare as numbers; two non-numeric identifiers compare as strings in ASCII order (`"B" < "a"`, `"a10" < "a2"`); a numeric identifier is lower than a non-numeric one. If all compared identifiers are equal, the version with more identifiers is higher.
4. Build metadata is ignored: `1.0.0+a` and `1.0.0+b` have equal precedence.

So `1.0.0-alpha < 1.0.0-alpha.1 < 1.0.0-alpha.beta < 1.0.0-beta < 1.0.0-beta.2 < 1.0.0-beta.11 < 1.0.0-rc.1 < 1.0.0`.

## Sorting

`sort_versions` parses every text, raising the error of the first invalid one (in list order) if there is one. Otherwise it returns the original texts sorted by precedence, lowest first. Texts with equal precedence keep their input order.
