```python path=solution.py
import heapq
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
    if start == goal:
        return Route(cost=0, nodes=[start])
    graph: dict[str, list[tuple[str, int]]] = {}
    for e in edges:
        graph.setdefault(e.source, []).append((e.target, e.cost))
    dist: dict[str, int] = {start: 0}
    prev: dict[str, str] = {}
    done: set[str] = set()
    heap: list[tuple[int, str]] = [(0, start)]
    while heap:
        d, node = heapq.heappop(heap)
        if node in done:
            continue
        done.add(node)
        if node == goal:
            break
        for nxt, cost in graph.get(node, []):
            nd = d + cost
            if nxt not in dist or nd < dist[nxt]:
                dist[nxt] = nd
                prev[nxt] = node
                heapq.heappush(heap, (nd, nxt))
    if goal not in done:
        return None
    nodes = [goal]
    while nodes[-1] != start:
        nodes.append(prev[nodes[-1]])
    nodes.reverse()
    return Route(cost=dist[goal], nodes=nodes)
```
