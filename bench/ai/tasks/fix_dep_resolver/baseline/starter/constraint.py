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
    """The first version a tilde constraint excludes."""
    match parts:
        case 1:
            return Version(major=version.major + 1, minor=0, patch=0)
        case 2:
            return Version(major=version.major, minor=version.minor + 1, patch=0)
        case _:
            return Version(major=version.major, minor=version.minor, patch=version.patch + 1)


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
