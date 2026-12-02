```python path=version.py
from dataclasses import dataclass


@dataclass(frozen=True)
class Version:
    """A release version, MAJOR.MINOR.PATCH."""

    major: int
    minor: int
    patch: int


def parse_version(text: str) -> Version | None:
    """Parses a release version, "MAJOR.MINOR.PATCH" (see `parse_partial` for the parts)."""
    parsed = parse_partial(text)
    if parsed is None or parsed[1] != 3:
        return None
    return parsed[0]


def parse_partial(text: str) -> tuple[Version, int] | None:
    """Parses a version with one to three parts, as constraints write them: "1", "1.2" or "1.2.3".

    Each part is 1 to 6 ASCII digits, without a leading zero unless the part is "0". Missing parts
    are 0. Also returns how many parts were given.
    """
    pieces = text.split(".")
    if len(pieces) > 3:
        return None
    numbers = []
    for piece in pieces:
        n = _part(piece)
        if n is None:
            return None
        numbers.append(n)
    given = len(numbers)
    while len(numbers) < 3:
        numbers.append(0)
    return Version(major=numbers[0], minor=numbers[1], patch=numbers[2]), given


def format_version(version: Version) -> str:
    """"1.10.0"."""
    return f"{version.major}.{version.minor}.{version.patch}"


def compare(a: Version, b: Version) -> int:
    """Orders two versions numerically: negative when `a` is older than `b`, 0 when they're the
    same, positive when `a` is newer."""
    left = (a.major, a.minor, a.patch)
    right = (b.major, b.minor, b.patch)
    return (left > right) - (left < right)


def _part(text: str) -> int | None:
    if not text or len(text) > 6 or not all("0" <= c <= "9" for c in text):
        return None
    if len(text) > 1 and text[0] == "0":
        return None
    return int(text)
```

```python path=constraint.py
from dataclasses import dataclass
from enum import Enum

from version import Version, compare, format_version, parse_partial


class Op(Enum):
    """How a comparator relates a version to its own."""

    EQ = "="
    GT = ">"
    GE = ">="
    LT = "<"
    LE = "<="


@dataclass(frozen=True)
class Comparator:
    """One condition on a version, such as `>=1.2.0`."""

    op: Op
    version: Version


@dataclass(frozen=True)
class Constraint:
    """A version constraint. A version matches when every comparator holds; with no comparators,
    every version matches. `text` is the constraint as written, with each run of whitespace made
    one space."""

    text: str
    comparators: list[Comparator]


def parse_constraint(text: str) -> Constraint | None:
    """Parses a constraint: one or more parts separated by commas, each `*`, an operator (`=`, `>`,
    `>=`, `<`, `<=`, `^` or `~`) followed by a version of one to three parts, or a bare version.
    Whitespace around a part or after its operator is ignored."""
    comparators: list[Comparator] = []
    for piece in text.split(","):
        parsed = _parse_piece(piece.strip())
        if parsed is None:
            return None
        comparators += parsed
    return Constraint(text=" ".join(text.split()), comparators=comparators)


def matches(constraint: Constraint, version: Version) -> bool:
    """Whether `version` satisfies every comparator of `constraint`."""
    return all(_holds(c, version) for c in constraint.comparators)


def bounds_text(constraint: Constraint) -> str:
    """The comparators written out, such as ">=1.2.0, <2.0.0", or "*" when there are none."""
    if not constraint.comparators:
        return "*"
    return ", ".join(f"{c.op.value}{format_version(c.version)}" for c in constraint.comparators)


def _parse_piece(piece: str) -> list[Comparator] | None:
    if piece == "*":
        return []
    op, rest = _split_operator(piece)
    parsed = parse_partial(rest.strip())
    if parsed is None:
        return None
    version, parts = parsed
    match op:
        case "" | "=":
            return [Comparator(op=Op.EQ, version=version)]
        case ">":
            return [Comparator(op=Op.GT, version=version)]
        case ">=":
            return [Comparator(op=Op.GE, version=version)]
        case "<":
            return [Comparator(op=Op.LT, version=version)]
        case "<=":
            return [Comparator(op=Op.LE, version=version)]
        case "^":
            return _between(version, _caret_upper(version))
        case "~":
            return _between(version, _tilde_upper(version, parts))
    return None


def _split_operator(piece: str) -> tuple[str, str]:
    for op in [">=", "<=", ">", "<", "=", "^", "~"]:
        if piece.startswith(op):
            return op, piece[len(op):]
    return "", piece


def _between(low: Version, below: Version) -> list[Comparator]:
    """At least `low` and below `below`."""
    return [Comparator(op=Op.GE, version=low), Comparator(op=Op.LT, version=below)]


def _caret_upper(version: Version) -> Version:
    """The first version a caret constraint excludes."""
    if version.major > 0:
        return Version(major=version.major + 1, minor=0, patch=0)
    return Version(major=0, minor=version.minor + 1, patch=0)


def _tilde_upper(version: Version, parts: int) -> Version:
    """The first version a tilde constraint excludes: the next major version when only a major
    part was given, otherwise the next minor version."""
    if parts == 1:
        return Version(major=version.major + 1, minor=0, patch=0)
    return Version(major=version.major, minor=version.minor + 1, patch=0)


def _holds(comparator: Comparator, version: Version) -> bool:
    order = compare(version, comparator.version)
    match comparator.op:
        case Op.EQ:
            return order == 0
        case Op.GT:
            return order > 0
        case Op.GE:
            return order >= 0
        case Op.LT:
            return order < 0
        case Op.LE:
            return order <= 0
    raise TypeError(f"not an Op: {comparator.op!r}")
```

```python path=resolve.py
from dataclasses import dataclass, field

from constraint import matches
from manifest import Manifest
from registry import Registry, Requirement, best_match, has_package
from version import Version, format_version


@dataclass
class Resolution:
    """The outcome of resolving a manifest.

    versions: the version chosen for every package, in the order the versions were chosen.
    deps: for every chosen package, the packages its release needs, in the order of its `needs`
    lines, without repeats.
    """

    versions: dict[str, Version] = field(default_factory=dict)
    deps: dict[str, list[str]] = field(default_factory=dict)

    def add_dep(self, package: str, dep: str) -> None:
        """Records that `package` needs `dep`, unless that's already recorded."""
        if dep not in self.deps[package]:
            self.deps[package].append(dep)


class ResolveError(Exception):
    """Why a manifest couldn't be resolved.

    kind is "missing" (name, required_by), "no_match" (name, constraint, required_by) or
    "conflict" (name, chosen, constraint, required_by); the names in parentheses are the keys of
    `fields`. required_by names the package whose release has the requirement, or is "root" for
    the project's own requirements; constraint is the constraint's text; chosen is a Version.
    """

    def __init__(self, kind: str, **fields):
        super().__init__(kind, fields)
        self.kind = kind
        self.fields = fields


def explain_resolve(error: ResolveError) -> str:
    """A message for people, such as "no package `http` (required by web)"."""
    f = error.fields
    match error.kind:
        case "missing":
            return f"no package `{f['name']}` (required by {f['required_by']})"
        case "no_match":
            return f"no version of `{f['name']}` matches `{f['constraint']}` (required by {f['required_by']})"
        case "conflict":
            return (f"`{f['name']}` {format_version(f['chosen'])} is already chosen and doesn't match "
                    f"`{f['constraint']}` (required by {f['required_by']})")
    raise ValueError(f"unknown ResolveError kind {error.kind!r}")


def resolve(manifest: Manifest) -> Resolution:
    """Chooses a version for every package the project needs, directly or indirectly; raises
    ResolveError.

    The project's requirements are handled in order, each one depth-first: a package that has no
    version yet gets the newest release that matches, and then that release's requirements are
    handled, in order, before anything else. A package that already has a version must match the
    requirement as it is; nothing is ever chosen twice.
    """
    resolver = _Resolver(manifest.registry)
    for requirement in manifest.requirements:
        resolver.require(requirement, None)
    return resolver.resolution


class _Resolver:
    def __init__(self, registry: Registry) -> None:
        self.registry = registry
        self.resolution = Resolution()

    def require(self, requirement: Requirement, parent: str | None) -> None:
        """Handles one requirement of `parent` (None for the project itself)."""
        name = requirement.name
        constraint = requirement.constraint
        required_by = parent if parent is not None else "root"
        if parent is not None:
            self.resolution.add_dep(parent, name)
        chosen = self.resolution.versions.get(name)
        if chosen is not None:
            if not matches(constraint, chosen):
                raise ResolveError("conflict", name=name, chosen=chosen, constraint=constraint.text,
                                   required_by=required_by)
            return
        if not has_package(self.registry, name):
            raise ResolveError("missing", name=name, required_by=required_by)
        release = best_match(self.registry, name, constraint)
        if release is None:
            raise ResolveError("no_match", name=name, constraint=constraint.text, required_by=required_by)
        self.resolution.versions[name] = release.version
        self.resolution.deps[name] = []
        for need in release.needs:
            self.require(need, name)
```

```python path=plan.py
import heapq

from graph import find_cycle
from manifest import ManifestError, explain_manifest, parse_manifest
from resolve import Resolution, ResolveError, explain_resolve, resolve
from version import format_version


class PlanError(Exception):
    """Why there's no install plan.

    kind is "manifest" (cause is the ManifestError), "resolve" (cause is the ResolveError) or
    "cycle" (path is the cycle, as `find_cycle` gives it).
    """

    def __init__(self, kind: str, cause: Exception | None = None, path: list[str] | None = None):
        super().__init__(kind, cause, path)
        self.kind = kind
        self.cause = cause
        self.path = path


def explain(error: PlanError) -> str:
    """A message for people: the manifest or resolve error's message, or
    "dependency cycle: a -> b -> a"."""
    match error.kind:
        case "manifest":
            return explain_manifest(error.cause)
        case "resolve":
            return explain_resolve(error.cause)
        case "cycle":
            return f"dependency cycle: {' -> '.join(error.path)}"
    raise ValueError(f"unknown PlanError kind {error.kind!r}")


def plan(text: str) -> list[str]:
    """The install plan for a manifest: one line per package, in install order (see
    `install_order`). Raises PlanError."""
    try:
        manifest = parse_manifest(text)
    except ManifestError as e:
        raise PlanError("manifest", cause=e) from None
    try:
        resolution = resolve(manifest)
    except ResolveError as e:
        raise PlanError("resolve", cause=e) from None
    cycle = find_cycle(resolution.deps)
    if cycle is not None:
        raise PlanError("cycle", path=cycle)
    return render_plan(resolution)


def render_plan(resolution: Resolution) -> list[str]:
    """"install log 1.4.2", or "install web 1.10.0 (needs http, log)" for a package with
    dependencies, named in alphabetical order."""
    lines = []
    for name in install_order(resolution.deps):
        line = f"install {name} {format_version(resolution.versions[name])}"
        needs = sorted(resolution.deps[name])
        lines.append(f"{line} (needs {', '.join(needs)})" if needs else line)
    return lines


def install_order(deps: dict[str, list[str]]) -> list[str]:
    """The order to install packages in, given each package's dependencies (an entry for every
    package, and no cycles): every package comes after its dependencies, and at each step the
    next package is the alphabetically first of those whose dependencies are all installed."""
    waiting: dict[str, int] = {}
    dependents: dict[str, list[str]] = {}
    for name, names in deps.items():
        needs = list(dict.fromkeys(names))
        waiting[name] = len(needs)
        for dep in needs:
            dependents.setdefault(dep, []).append(name)
    ready = [name for name in deps if waiting[name] == 0]
    heapq.heapify(ready)
    order = []
    while ready:
        next_name = heapq.heappop(ready)
        order.append(next_name)
        for name in dependents.get(next_name, []):
            waiting[name] -= 1
            if waiting[name] == 0:
                heapq.heappush(ready, name)
    return order
```
