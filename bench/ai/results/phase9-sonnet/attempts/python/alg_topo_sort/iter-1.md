```python path=solution.py
import heapq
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

    deps: dict[str, set[str]] = {s.name: set(s.after) for s in steps}
    dependents: dict[str, list[str]] = {s.name: [] for s in steps}
    remaining: dict[str, int] = {}
    for name, d in deps.items():
        remaining[name] = len(d)
        for dep in d:
            dependents[dep].append(name)

    heap = [name for name, count in remaining.items() if count == 0]
    heapq.heapify(heap)
    order: list[str] = []
    placed: set[str] = set()
    while heap:
        name = heapq.heappop(heap)
        order.append(name)
        placed.add(name)
        for nxt in dependents[name]:
            remaining[nxt] -= 1
            if remaining[nxt] == 0:
                heapq.heappush(heap, nxt)

    if len(order) < len(steps):
        left = sorted(n for n in names if n not in placed)
        raise OrderError("cycle", steps=left)
    return order
```
