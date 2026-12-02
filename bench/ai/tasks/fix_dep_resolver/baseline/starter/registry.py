from dataclasses import dataclass, field

from constraint import Constraint, matches
from version import Version, compare


@dataclass(frozen=True)
class Requirement:
    """A dependency on a package."""

    name: str
    constraint: Constraint


@dataclass
class Release:
    """One release of a package: its version and what it needs."""

    version: Version
    needs: list[Requirement] = field(default_factory=list)


@dataclass
class Registry:
    """Every release of every package, by package name; each package's releases in file order."""

    packages: dict[str, list[Release]] = field(default_factory=dict)


def has_package(registry: Registry, name: str) -> bool:
    """Whether the registry has any release of `name`."""
    return name in registry.packages


def best_match(registry: Registry, name: str, constraint: Constraint) -> Release | None:
    """The newest release of `name` whose version satisfies `constraint`."""
    best = None
    for release in registry.packages.get(name, []):
        if not matches(constraint, release.version):
            continue
        if best is None or compare(release.version, best.version) > 0:
            best = release
    return best
