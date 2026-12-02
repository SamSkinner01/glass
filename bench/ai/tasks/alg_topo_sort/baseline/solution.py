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
        for d in s.after:
            if d not in names:
                raise OrderError("unknown_dependency", step=s.name, dependency=d)
    done: set[str] = set()
    order: list[str] = []
    remaining = sorted(steps, key=lambda s: s.name)
    while remaining:
        ready = next((s for s in remaining if all(d in done for d in s.after)), None)
        if ready is None:
            raise OrderError("cycle", steps=[s.name for s in remaining])
        done.add(ready.name)
        order.append(ready.name)
        remaining = [s for s in remaining if s.name != ready.name]
    return order
