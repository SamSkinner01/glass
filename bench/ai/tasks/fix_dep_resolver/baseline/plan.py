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
    ready = sorted(name for name in deps if waiting[name] == 0)
    order = []
    while ready:
        next_name = ready.pop(0)
        order.append(next_name)
        for name in dependents.get(next_name, []):
            waiting[name] -= 1
            if waiting[name] == 0:
                ready = sorted(ready + [name])
    return order
