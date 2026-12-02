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
