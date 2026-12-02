```glass path=src/solution.gls
/// A step and the steps that must come before it.
pub struct Step {
    name: String,
    after: List[String],
}

/// Why no build order exists.
pub enum OrderError {
    UnknownDependency(step: String, dependency: String),
    Cycle(steps: List[String]),
}

/// An order in which every step comes after all of its dependencies.
pub fn build_order(steps: List[Step]) -> Result[List[String], OrderError] {
    let names: Set[String] = Set.from(steps.map(fn(s) => s.name))
    for step in steps {
        for dep in step.after {
            if !names.contains(dep) {
                return Err(OrderError.UnknownDependency(step: step.name, dependency: dep))
            }
        }
    }
    var placed: Set[String] = Set.new()
    var order: List[String] = []
    var remaining = steps
    while remaining.len() > 0 {
        let done = placed
        let ready = remaining.filter(fn(s) => s.after.all(fn(d) => done.contains(d)))
        if ready.is_empty() {
            let stuck = remaining.map(fn(s) => s.name).sorted()
            return Err(OrderError.Cycle(steps: stuck))
        }
        let next = ready.map(fn(s) => s.name).min().expect("ready is not empty")
        order.push(next)
        placed.insert(next)
        remaining = remaining.filter(fn(s) => s.name != next)
    }
    Ok(order)
}
```
