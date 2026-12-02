```glass path=src/solution.gls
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
pub fn shortest_path(edges: List[Edge], start: String, goal: String) -> Option[Route] {
    if start == goal {
        return Some(Route { cost: 0, nodes: [start] })
    }
    var dist: Map[String, Int] = [:]
    var prev: Map[String, String] = [:]
    var settled: Set[String] = Set.new()
    dist[start] = 0
    var running = true
    while running {
        var best: Option[String] = None
        var best_cost = 0
        for e in dist.entries() {
            if !settled.contains(e.key) {
                let better = match best {
                    None => true,
                    Some(_) => e.value < best_cost,
                }
                if better {
                    best = Some(e.key)
                    best_cost = e.value
                }
            }
        }
        match best {
            None => running = false,
            Some(node) => {
                settled.insert(node)
                let d = dist[node]
                for edge in edges {
                    if edge.source == node {
                        let nd = d + edge.cost
                        let improve = match dist.get(edge.target) {
                            None => true,
                            Some(old) => nd < old,
                        }
                        if improve {
                            dist[edge.target] = nd
                            prev[edge.target] = node
                        }
                    }
                }
            },
        }
    }
    match dist.get(goal) {
        None => None,
        Some(total) => {
            var nodes: List[String] = [goal]
            var cur = goal
            while cur != start {
                let p = prev.get(cur).expect("every reached node has a predecessor")
                nodes.push(p)
                cur = p
            }
            Some(Route { cost: total, nodes: nodes.reversed() })
        },
    }
}
```
