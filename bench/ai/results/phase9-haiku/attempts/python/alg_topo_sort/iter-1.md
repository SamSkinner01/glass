```python path=solution.py
from dataclasses import dataclass


@dataclass(frozen=True)
class Step:
    """A step and the steps that must come before it."""
    name: str
    after: list[str]


class OrderError(Exception):
    """Why no build order exists.

    kind is "unknown_dependency" (step and dependency are set)
    or "cycle" (steps is set).
    """

    def __init__(self, kind: str, step: str | None = None, dependency: str | None = None,
                 steps: list[str] | None = None):
        super().__init__(kind, step, dependency, steps)
        self.kind = kind
        self.step = step
        self.dependency = dependency
        self.steps = steps


def build_order(steps: list[Step]) -> list[str]:
    """An order in which every step comes after all of its dependencies; raises OrderError."""
    names = {s.name for s in steps}
    for s in steps:
        for dep in s.after:
            if dep not in names:
                raise OrderError("unknown_dependency", step=s.name, dependency=dep)
    deps = {s.name: set(s.after) for s in steps}
    placed: list[str] = []
    placed_set: set[str] = set()
    remaining = set(names)
    while remaining:
        ready = [n for n in remaining if deps[n] <= placed_set]
        if not ready:
            raise OrderError("cycle", steps=sorted(remaining))
        n = min(ready)
        placed.append(n)
        placed_set.add(n)
        remaining.discard(n)
    return placed
```
