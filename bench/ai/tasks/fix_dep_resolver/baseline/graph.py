def find_cycle(deps: dict[str, list[str]]) -> list[str] | None:
    """The first dependency cycle in `deps` (each package's dependencies), if there is one.

    The search starts from every package in name order, follows dependencies in name order, and
    never explores a package twice. The first time it reaches a package that is already on the
    path it followed, the cycle is that part of the path, then the package again: ["a", "b", "a"].
    """
    search = _Search(deps)
    for name in sorted(deps):
        if name in search.done:
            continue
        cycle = search.visit(name, [])
        if cycle is not None:
            return cycle
    return None


class _Search:
    def __init__(self, deps: dict[str, list[str]]) -> None:
        self.deps = deps
        self.done: set[str] = set()  # packages whose dependencies have all been explored

    def visit(self, name: str, path: list[str]) -> list[str] | None:
        """Explores `name`, reached along `path`, and returns the first cycle found."""
        here = path + [name]
        for dep in sorted(self.deps.get(name, [])):
            if dep in here:
                return here[here.index(dep):] + [dep]
            if dep not in self.done:
                cycle = self.visit(dep, here)
                if cycle is not None:
                    return cycle
        self.done.add(name)
        return None
