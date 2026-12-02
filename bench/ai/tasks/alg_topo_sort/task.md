# Build order

Write the Glass module `src/solution.gls`. Given build steps and the steps each one depends on, it finds an order in which every step runs after all of its dependencies.

## What to implement

```glass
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
pub fn build_order(steps: List[Step]) -> Result[List[String], OrderError]
```

## Rules

- Step names are unique (the tests guarantee it). `after` may name a step more than once; that is the same as naming it once. A step may appear before or after its dependencies in the input.
- **Order:** repeatedly pick, among the steps not yet placed whose dependencies have all been placed, the one whose name is smallest in plain string order, and place it next. The result lists every step exactly once. An empty input gives `Ok([])`.
- **Unknown dependency:** if any `after` entry names no step, return `Err(OrderError.UnknownDependency(step: ..., dependency: ...))` for the first such entry, scanning steps in input order and each `after` list in order. This check comes before everything else.
- **Cycle:** if at some point steps remain but none of them is ready, return `Err(OrderError.Cycle(steps: ...))` with the names of all steps not yet placed, sorted in ascending order. This includes steps that merely depend on a cycle, and a step that depends on itself.

No capabilities are needed: the function is pure.
