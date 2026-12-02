# Build order

Write the Python module `solution.py`. Given build steps and the steps each one depends on, it finds an order in which every step runs after all of its dependencies.

## What to implement

```python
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
```

Include `Step` and `OrderError` exactly as shown.

## Rules

- Step names are unique (the tests guarantee it). `after` may name a step more than once; that is the same as naming it once. A step may appear before or after its dependencies in the input.
- **Order:** repeatedly pick, among the steps not yet placed whose dependencies have all been placed, the one whose name is smallest in plain string order, and place it next. The result lists every step exactly once. An empty input gives `[]`.
- **Unknown dependency:** if any `after` entry names no step, raise `OrderError("unknown_dependency", step=..., dependency=...)` for the first such entry, scanning steps in input order and each `after` list in order. This check comes before everything else.
- **Cycle:** if at some point steps remain but none of them is ready, raise `OrderError("cycle", steps=...)` with the names of all steps not yet placed, sorted in ascending order. This includes steps that merely depend on a cycle, and a step that depends on itself.
