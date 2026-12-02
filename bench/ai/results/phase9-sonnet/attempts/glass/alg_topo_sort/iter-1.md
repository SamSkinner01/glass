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
    let names = Set.from(steps.map(fn(s) => s.name))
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
    while !remaining.is_empty() {
        let ready = remaining.filter(fn(s) => s.after.all(fn(d) => placed.contains(d)))
        if ready.is_empty() {
            let stuck = remaining.map(fn(s) => s.name).sorted()
            return Err(OrderError.Cycle(steps: stuck))
        }
        let chosen = ready.min_by(fn(s) => s.name).expect("ready is not empty")
        let chosen_name = chosen.name
        placed.insert(chosen_name)
        order.push(chosen_name)
        remaining = remaining.filter(fn(s) => s.name != chosen_name)
    }
    Ok(order)
}
```
