# Parse and sort semantic versions

Write the Glass module `src/solution.gls`. It parses [Semantic Versioning 2.0.0](https://semver.org) strings, compares them by precedence, and sorts them.

## What to implement

```glass
/// A parsed semantic version.
pub struct Version {
    major: Int,
    minor: Int,
    patch: Int,
    pre: List[String],
    build: List[String],
}

/// Why a version string couldn't be parsed.
pub enum SemverError {
    BadCore(text: String),
    LeadingZero(text: String),
    BadIdentifier(text: String),
}

/// Parses a version such as "1.0.0-rc.1+build.5".
pub fn parse_version(text: String) -> Result[Version, SemverError]

/// -1, 0 or 1 as `a` has lower, equal or higher precedence than `b`.
pub fn compare(a: Version, b: Version) -> Int

/// The texts sorted by precedence, lowest first.
pub fn sort_versions(texts: List[String]) -> Result[List[String], SemverError]
```

## Syntax

A version is `MAJOR.MINOR.PATCH`, optionally followed by `-PRERELEASE`, optionally followed by `+BUILD`. Nothing is trimmed: any other character, including whitespace, makes the version invalid.

- The **core** is everything before the first `-` or `+`. It must be exactly three dot-separated parts, each one or more ASCII digits. Otherwise the error is `BadCore(text)`, where `text` is the **whole input**.
- No core part may have a leading zero (`0` is fine, `01` is not): `LeadingZero(text)`, where `text` is that part. Core parts are checked left to right, after the `BadCore` check.
- If the core is followed by `-`, the **pre-release** runs from after that `-` to the first `+` (or the end). It is split on `.` into identifiers. Each must be non-empty and use only ASCII letters, ASCII digits and `-`; otherwise `BadIdentifier(text)` with that identifier (`""` for an empty one). A **numeric** identifier (only digits) must not have a leading zero: `LeadingZero(text)`. `0a` is not numeric, so it is fine.
- If a `+` follows, the **build** is everything after the first `+`. It is split on `.` the same way, and each identifier must be non-empty and use only ASCII letters, digits and `-` (`BadIdentifier`); leading zeros are allowed here.
- Errors are checked in this order: the core, then the pre-release identifiers left to right, then the build identifiers left to right. The first problem is reported.
- `pre` and `build` hold the identifiers in order, and are empty when that section is absent. Numbers in the tests fit easily in an `Int`.

Examples: `"1.0.0-x-y-z.--"` has `pre == ["x-y-z", "--"]`; `"1.2.3-"` is `BadIdentifier(text: "")`; `"1.2.3+a+b"` is `BadIdentifier(text: "a+b")`; `"01.x.3"` is `BadCore(text: "01.x.3")`.

## Precedence

1. Compare `major`, `minor` and `patch` numerically, in that order.
2. If they are equal, a version **without** a pre-release has higher precedence than one with a pre-release.
3. Otherwise compare the pre-release identifiers left to right: two numeric identifiers compare as numbers; two non-numeric identifiers compare as strings in ASCII order (`"B" < "a"`, `"a10" < "a2"`); a numeric identifier is lower than a non-numeric one. If all compared identifiers are equal, the version with more identifiers is higher.
4. Build metadata is ignored: `1.0.0+a` and `1.0.0+b` have equal precedence.

So `1.0.0-alpha < 1.0.0-alpha.1 < 1.0.0-alpha.beta < 1.0.0-beta < 1.0.0-beta.2 < 1.0.0-beta.11 < 1.0.0-rc.1 < 1.0.0`.

## Sorting

`sort_versions` parses every text, returning the error of the first invalid one (in list order) if there is one. Otherwise it returns the original texts sorted by precedence, lowest first. Texts with equal precedence keep their input order.

No capabilities are needed: the functions are pure.
