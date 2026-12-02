# Cheapest route

Write the Glass module `src/solution.gls`. It finds the cheapest route between two places in a network of one-way connections.

## What to implement

```glass
/// A one-way connection and its cost.
pub struct Edge {
    source: String,
    target: String,
    cost: Int,
}

/// A path and its total cost.
pub struct Route {
    cost: Int,
    nodes: List[String],
}

/// The cheapest route from `start` to `goal`, or None if there is none.
pub fn shortest_path(edges: List[Edge], start: String, goal: String) -> Option[Route]
```

## Rules

- Nodes are identified by name. An edge goes from `source` to `target` only, and costs `cost`, which is never negative (zero is allowed). There may be several edges between the same two nodes, and edges from a node to itself.
- A route's `nodes` lists every node visited, from `start` to `goal` inclusive, and its `cost` is the sum of the costs of the edges used. Return the route with the smallest cost.
- If `start == goal`, return `Some(Route { cost: 0, nodes: [start] })`, even if no edge mentions it.
- If `goal` can't be reached from `start` (including when either name appears in no edge), return `None`.
- When several routes share the smallest cost, any of them is accepted: the tests with exact routes only use networks whose cheapest route is unique, and the other tests only check the cost and that the route is valid.
- Costs in the tests are small, so sums don't overflow. Networks have up to a few hundred edges; any correct algorithm is fast enough, but a route search that enumerates every path is not.

No capabilities are needed: the function is pure.
