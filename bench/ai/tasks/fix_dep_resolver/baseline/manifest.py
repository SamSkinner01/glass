from dataclasses import dataclass, field

from constraint import parse_constraint
from registry import Registry, Release, Requirement
from version import format_version, parse_version


@dataclass
class Manifest:
    """A parsed manifest: what the project requires, in file order, and what the registry offers."""

    requirements: list[Requirement] = field(default_factory=list)
    registry: Registry = field(default_factory=Registry)


class ManifestError(Exception):
    """Why a manifest was rejected.

    kind is one of "unknown_keyword" (word), "malformed" (usage), "bad_name" (name), "bad_version"
    (text), "bad_constraint" (text), "orphan" or "duplicate_release" (name, version); the names in
    parentheses are the keys of `fields`. line counts from 1.
    """

    def __init__(self, kind: str, line: int, **fields):
        super().__init__(kind, line, fields)
        self.kind = kind
        self.line = line
        self.fields = fields


def explain_manifest(error: ManifestError) -> str:
    """A message for people, such as "line 3: unknown keyword `pkg`"."""
    f = error.fields
    line = error.line
    match error.kind:
        case "unknown_keyword":
            return f"line {line}: unknown keyword `{f['word']}`"
        case "malformed":
            return f"line {line}: expected `{f['usage']}`"
        case "bad_name":
            return f"line {line}: invalid package name `{f['name']}`"
        case "bad_version":
            return f"line {line}: invalid version `{f['text']}`"
        case "bad_constraint":
            return f"line {line}: invalid constraint `{f['text']}`"
        case "orphan":
            return f"line {line}: `needs` must follow a `package` line"
        case "duplicate_release":
            return f"line {line}: `{f['name']}` {format_version(f['version'])} is listed twice"
    raise ValueError(f"unknown ManifestError kind {error.kind!r}")


def parse_manifest(text: str) -> Manifest:
    """Parses a manifest; raises ManifestError for the first problem in file order.

    Each line is `require NAME CONSTRAINT` (a requirement of the project), `package NAME VERSION`
    (a release in the registry) or `needs NAME CONSTRAINT` (a requirement of the release on the
    closest `package` line above). Blank lines and lines whose first word starts with `#` are
    skipped.
    """
    requirements: list[Requirement] = []
    packages: dict[str, list[Release]] = {}
    current = None
    for i, raw in enumerate(text.splitlines()):
        line = i + 1
        words = raw.split()
        if not words or words[0].startswith("#"):
            continue
        match words[0]:
            case "require":
                requirements.append(_requirement(line, words))
            case "needs":
                need = _requirement(line, words)
                if current is None:
                    raise ManifestError("orphan", line)
                packages[current][-1].needs.append(need)
            case "package":
                if len(words) != 3:
                    raise ManifestError("malformed", line, usage="package NAME VERSION")
                name = _package_name(line, words[1])
                version = parse_version(words[2])
                if version is None:
                    raise ManifestError("bad_version", line, text=words[2])
                if any(r.version == version for r in packages.get(name, [])):
                    raise ManifestError("duplicate_release", line, name=name, version=version)
                packages.setdefault(name, []).append(Release(version=version, needs=[]))
                current = name
            case other:
                raise ManifestError("unknown_keyword", line, word=other)
    return Manifest(requirements=requirements, registry=Registry(packages=packages))


def valid_name(name: str) -> bool:
    """A package name is a lowercase ASCII letter followed by lowercase ASCII letters, digits and `-`."""
    if not name or not ("a" <= name[0] <= "z"):
        return False
    return all("a" <= c <= "z" or "0" <= c <= "9" or c == "-" for c in name)


def _requirement(line: int, words: list[str]) -> Requirement:
    """`require NAME CONSTRAINT` or `needs NAME CONSTRAINT`; the constraint is the rest of the line."""
    if len(words) < 3:
        raise ManifestError("malformed", line, usage=f"{words[0]} NAME CONSTRAINT")
    name = _package_name(line, words[1])
    text = " ".join(words[2:])
    constraint = parse_constraint(text)
    if constraint is None:
        raise ManifestError("bad_constraint", line, text=text)
    return Requirement(name=name, constraint=constraint)


def _package_name(line: int, text: str) -> str:
    if not valid_name(text):
        raise ManifestError("bad_name", line, name=text)
    return text
