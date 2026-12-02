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
    if start not in graph:
        return None
    dist = {start: 0}
    prev: dict[str, str] = {}
    heap = [(0, 0, start)]
    counter = 1
    done = set()
    while heap:
        d, _, node = heapq.heappop(heap)
        if node in done:
            continue
        done.add(node)
        if node == goal:
            break
        for nxt, c in graph.get(node, []):
            nd = d + c
            if nxt not in dist or nd < dist[nxt]:
                dist[nxt] = nd
                prev[nxt] = node
                heapq.heappush(heap, (nd, counter, nxt))
                counter += 1
    if goal not in done:
        return None
    path = [goal]
    while path[-1] != start:
        path.append(prev[path[-1]])
    path.reverse()
    return Route(cost=dist[goal], nodes=path)
```
