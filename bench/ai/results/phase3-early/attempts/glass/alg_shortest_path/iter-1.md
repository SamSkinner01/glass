Dijkstra's algorithm with a linear scan for the next node.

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
    let adj: Map[String, List[Edge]] = edges.group_by(fn(e) => e.source)
    var dist: Map[String, Int] = [start: 0]
    var prev: Map[String, String] = [:]
    var done: Set[String] = Set.new()
    while true {
        var best: Option[String] = None
        var best_d = 0
        for e in dist.entries() {
            if !done.contains(e.key) {
                let better = match best {
                    None => true,
                    Some(_) => e.value < best_d,
                }
                if better {
                    best = Some(e.key)
                    best_d = e.value
                }
            }
        }
        let u = match best {
            Some(n) => n,
            None => break,
        }
        if u == goal {
            break
        }
        done.insert(u)
        for e in adj.get(u).unwrap_or([]) {
            let nd = best_d + e.cost
            let improve = match dist.get(e.target) {
                Some(old) => nd < old,
                None => true,
            }
            if improve {
                dist[e.target] = nd
                prev[e.target] = u
            }
        }
    }
    if !dist.contains_key(goal) {
        return None
    }
    var nodes: List[String] = [goal]
    var cur = goal
    while cur != start {
        cur = prev[cur]
        nodes.push(cur)
    }
    Some(Route { cost: dist[goal], nodes: nodes.reversed() })
}
```
