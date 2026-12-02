import random

from solution import OrderError, Step, build_order


def error_of(steps):
    try:
        value = build_order(steps)
    except OrderError as e:
        return (e.kind, e.step, e.dependency, e.steps)
    raise AssertionError(f"build_order returned {value!r} instead of raising")


def dag_from_seed(seed, count):
    rng = random.Random(seed)
    out, names = [], []
    for i in range(count):
        name = f"s{(i * 7 + seed) % 23}"
        out.append(Step(name=name, after=[n for n in names if rng.randrange(4) == 0]))
        names.append(name)
    return list(reversed(out))


def follows_rules(steps, order):
    if len(order) != len(steps):
        return False
    placed = set()
    for name in order:
        ready = [s.name for s in steps if s.name not in placed and all(d in placed for d in s.after)]
        if not ready or min(ready) != name:
            return False
        placed.add(name)
    return True


def test_dependencies_first_alphabetical_among_ready_steps():
    steps = [
        Step(name="deploy", after=["test", "build"]),
        Step(name="build", after=["fetch"]),
        Step(name="test", after=["build"]),
        Step(name="fetch", after=[]),
        Step(name="lint", after=["fetch"]),
        Step(name="docs", after=[]),
    ]
    assert build_order(steps) == ["docs", "fetch", "build", "lint", "test", "deploy"]


def test_independent_steps_come_out_sorted():
    assert build_order([Step(name="c", after=[]), Step(name="b", after=[]), Step(name="a", after=[])]) == ["a", "b", "c"]


def test_a_chain_overrides_alphabetical_order():
    steps = [Step(name="z", after=[]), Step(name="y", after=["z"]), Step(name="a", after=["y"])]
    assert build_order(steps) == ["z", "y", "a"]


def test_empty_input_and_repeated_dependencies():
    assert build_order([]) == []
    assert build_order([Step(name="a", after=["b", "b"]), Step(name="b", after=[])]) == ["b", "a"]


def test_the_first_unknown_dependency_is_reported():
    steps = [Step(name="a", after=["b"]), Step(name="b", after=["ghost"]), Step(name="c", after=["phantom"])]
    assert error_of(steps) == ("unknown_dependency", "b", "ghost", None)


def test_unknown_dependencies_are_checked_before_cycles():
    steps = [Step(name="a", after=["b"]), Step(name="b", after=["a"]), Step(name="c", after=["nope"])]
    assert error_of(steps) == ("unknown_dependency", "c", "nope", None)


def test_a_cycle_reports_every_step_that_cant_be_placed():
    steps = [
        Step(name="a", after=["b"]),
        Step(name="b", after=["c"]),
        Step(name="c", after=["a"]),
        Step(name="d", after=[]),
        Step(name="e", after=["c"]),
    ]
    assert error_of(steps) == ("cycle", None, None, ["a", "b", "c", "e"])
    assert error_of([Step(name="self", after=["self"]), Step(name="ok", after=[])]) == ("cycle", None, None, ["self"])


def test_acyclic_inputs_give_the_smallest_ready_order():
    rng = random.Random(60)
    for seed, count in [(0, 0), (1, 1), (999_999, 19)] + [(rng.randrange(1_000_000), rng.randrange(20)) for _ in range(97)]:
        steps = dag_from_seed(seed, count)
        assert follows_rules(steps, build_order(steps))


def test_a_cycle_and_its_dependents_are_always_found():
    rng = random.Random(61)
    for seed, count in [(0, 0), (1, 1), (999_999, 14)] + [(rng.randrange(1_000_000), rng.randrange(15)) for _ in range(97)]:
        extra = [Step(name="x", after=["y"]), Step(name="w", after=["y"]), Step(name="y", after=["x"])]
        steps = dag_from_seed(seed, count) + extra
        assert error_of(steps) == ("cycle", None, None, ["w", "x", "y"])
