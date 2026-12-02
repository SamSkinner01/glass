# Cheapest route

Write the Python module `solution.py`. It finds the cheapest route between two places in a network of one-way connections.

## What to implement

```python
from dataclasses import dataclass


@dataclass(frozen=True)
class Edge:
    """A one-way connection and its cost."""
    source: str
    target: str
    cost: int


@dataclass(frozen=True)
class Route:
    """A path and its total cost."""
    cost: int
    nodes: list[str]


def shortest_path(edges: list[Edge], start: str, goal: str) -> Route | None:
    """The cheapest route from `start` to `goal`, or None if there is none."""
```

Include `Edge` and `Route` exactly as shown.

## Rules

- Nodes are identified by name. An edge goes from `source` to `target` only, and costs `cost`, which is never negative (zero is allowed). There may be several edges between the same two nodes, and edges from a node to itself.
- A route's `nodes` lists every node visited, from `start` to `goal` inclusive, and its `cost` is the sum of the costs of the edges used. Return the route with the smallest cost.
- If `start == goal`, return `Route(cost=0, nodes=[start])`, even if no edge mentions it.
- If `goal` can't be reached from `start` (including when either name appears in no edge), return `None`.
- When several routes share the smallest cost, any of them is accepted: the tests with exact routes only use networks whose cheapest route is unique, and the other tests only check the cost and that the route is valid.
- Networks have up to a few hundred edges; any correct algorithm is fast enough, but a route search that enumerates every path is not.
