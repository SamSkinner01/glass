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
    dist = {start: 0}
    prev: dict[str, str] = {}
    done: set[str] = set()
    while True:
        open_nodes = [(d, n) for n, d in dist.items() if n not in done]
        if not open_nodes:
            return None
        d, current = min(open_nodes)
        if current == goal:
            break
        done.add(current)
        for e in edges:
            if e.source == current and e.target not in done:
                cand = d + e.cost
                if e.target not in dist or cand < dist[e.target]:
                    dist[e.target] = cand
                    prev[e.target] = current
    nodes = [goal]
    while nodes[-1] != start:
        nodes.append(prev[nodes[-1]])
    return Route(cost=dist[goal], nodes=list(reversed(nodes)))
