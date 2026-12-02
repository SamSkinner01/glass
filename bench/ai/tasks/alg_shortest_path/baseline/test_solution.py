import random

from solution import Edge, Route, shortest_path

NAMES = ["n0", "n1", "n2", "n3", "n4", "n5"]


def city():
    return [
        Edge("home", "a", 4), Edge("home", "b", 1), Edge("b", "a", 2), Edge("a", "c", 1), Edge("b", "c", 5),
        Edge("c", "work", 3), Edge("b", "d", 8), Edge("d", "work", 1), Edge("work", "home", 1), Edge("a", "home", 7),
    ]


def edges_from_seed(seed, count):
    rng = random.Random(seed)
    return [Edge(rng.choice(NAMES), rng.choice(NAMES), rng.randrange(10)) for _ in range(count)]


def oracle(edges, start):
    dist = {start: 0}
    changed = True
    while changed:
        changed = False
        for e in edges:
            if e.source in dist and (e.target not in dist or dist[e.source] + e.cost < dist[e.target]):
                dist[e.target] = dist[e.source] + e.cost
                changed = True
    return dist


def path_cost(edges, nodes):
    total = 0
    for a, b in zip(nodes, nodes[1:]):
        hops = [e.cost for e in edges if e.source == a and e.target == b]
        if not hops:
            return None
        total += min(hops)
    return total


def test_cheapest_routes_through_the_city():
    edges = city()
    assert shortest_path(edges, start="home", goal="work") == Route(cost=7, nodes=["home", "b", "a", "c", "work"])
    assert shortest_path(edges, start="home", goal="c") == Route(cost=4, nodes=["home", "b", "a", "c"])
    assert shortest_path(edges, start="work", goal="a") == Route(cost=4, nodes=["work", "home", "b", "a"])
    assert shortest_path(edges, start="b", goal="home") == Route(cost=7, nodes=["b", "a", "c", "work", "home"])
    assert shortest_path(edges, start="d", goal="home") == Route(cost=2, nodes=["d", "work", "home"])


def test_start_equals_goal():
    assert shortest_path(city(), start="home", goal="home") == Route(cost=0, nodes=["home"])
    assert shortest_path([], start="ghost", goal="ghost") == Route(cost=0, nodes=["ghost"])


def test_unreachable_and_unknown_nodes():
    assert shortest_path(city(), start="home", goal="nowhere") is None
    assert shortest_path(city(), start="nowhere", goal="home") is None
    assert shortest_path([Edge("x", "y", 1)], start="y", goal="x") is None


def test_zero_costs_and_parallel_edges():
    zero = [Edge("x", "y", 0), Edge("y", "z", 0), Edge("x", "z", 1), Edge("z", "x", 0)]
    assert shortest_path(zero, start="x", goal="z") == Route(cost=0, nodes=["x", "y", "z"])
    parallel = [Edge("p", "q", 9), Edge("p", "q", 3), Edge("q", "r", 2), Edge("p", "r", 6)]
    assert shortest_path(parallel, start="p", goal="r") == Route(cost=5, nodes=["p", "q", "r"])


def test_a_long_chain():
    edges = []
    for i in range(300):
        edges.append(Edge(f"c{i}", f"c{i + 1}", 1))
        edges.append(Edge(f"c{i}", f"c{i + 2}", 3))
    route = shortest_path(edges, start="c0", goal="c300")
    assert route is not None
    assert route.cost == 300
    assert len(route.nodes) == 301


def test_agrees_with_a_brute_force_oracle():
    rng = random.Random(70)
    for seed, count in [(0, 0), (1, 1), (999_999, 15)] + [(rng.randrange(1_000_000), rng.randrange(16)) for _ in range(97)]:
        edges = edges_from_seed(seed, count)
        for start in NAMES:
            best = oracle(edges, start)
            for goal in NAMES:
                route = shortest_path(edges, start=start, goal=goal)
                if route is None:
                    assert goal not in best
                else:
                    assert best.get(goal) == route.cost
                    assert route.nodes[0] == start and route.nodes[-1] == goal
                    assert path_cost(edges, route.nodes) == route.cost
