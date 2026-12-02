import random

from constraint import bounds_text, matches, parse_constraint
from graph import find_cycle
from manifest import parse_manifest
from plan import PlanError, explain, install_order, plan
from registry import best_match
from resolve import ResolveError, resolve
from version import Version, compare, format_version, parse_version


def v(text):
    version = parse_version(text)
    assert version is not None, f"{text!r} is not a valid version"
    return version


def bounds(text):
    c = parse_constraint(text)
    return "invalid" if c is None else bounds_text(c)


def accepts(constraint, version):
    c = parse_constraint(constraint)
    assert c is not None, f"{constraint!r} is not a valid constraint"
    return matches(c, v(version))


def plan_error(text):
    try:
        lines = plan(text)
    except PlanError as e:
        return explain(e)
    return f"planned {lines!r}"


def sign(n):
    return -1 if n < 0 else 1 if n > 0 else 0


TYPICAL = """\
# project
require web ^1.2
require log >=1.0, <2.0
require cli ~0.3

package web 1.2.0
  needs http ~2.0.1
  needs log ^1.0
package web 1.10.0
  needs http ^2.0
  needs log ^1.2
  needs json =1.0.0
package web 2.0.0
  needs http ^3.0
package http 2.0.1
package http 2.0.5
package http 2.1.0
  needs log ^1.0
package log 1.4.2
package log 1.10.1
package log 2.0.0
package json 1.0.0
package json 1.1.0
package cli 0.3.2
  needs log >=1.4
package cli 0.4.0
"""


def oracle(deps):
    order = []
    while len(order) < len(deps):
        ready = [n for n in deps if n not in order and all(d in order for d in deps[n])]
        order.append(sorted(ready)[0])
    return order


def test_parse_versions():
    assert parse_version("1.2.3") == Version(major=1, minor=2, patch=3)
    assert parse_version("0.0.0") == Version(major=0, minor=0, patch=0)
    assert parse_version("10.20.300") == Version(major=10, minor=20, patch=300)
    assert parse_version("999999.0.1") == Version(major=999999, minor=0, patch=1)
    for bad in ["", "1", "1.2", "1.2.3.4", "1.02.3", "01.2.3", "1..3", "1.2.x", "-1.2.3", "+1.2.3", "1.2.3 ",
                "1000000.0.0"]:
        assert parse_version(bad) is None


def test_format_versions():
    assert format_version(v("1.10.0")) == "1.10.0"
    assert format_version(Version(major=0, minor=0, patch=7)) == "0.0.7"


def test_versions_compare_numerically():
    assert compare(v("1.10.0"), v("1.9.0")) > 0
    assert compare(v("1.9.0"), v("1.10.0")) < 0
    assert compare(v("1.2.10"), v("1.2.9")) > 0
    assert compare(v("2.0.0"), v("1.99.99")) > 0
    assert compare(v("1.2.3"), v("1.2.3")) == 0
    assert compare(v("0.10.0"), v("0.2.0")) > 0
    assert compare(v("3.1.0"), v("3.0.12")) > 0
    assert compare(v("3.0.12"), v("3.1.0")) < 0


def test_parse_constraints():
    for good in ["*", "1.2.3", "=1.2", "^1", "^1.2.3", "~1.2", ">= 1.0, < 2.0", ">1.0.0,<=1.5", " ^0.4 ", "*, <3"]:
        assert parse_constraint(good) is not None
    for bad in ["", "^", "~>1.0", "1.2.3.4", ">=1.0,", ",", "=>1.0", "^1.x", "1.02", "latest", ">= 1.0 < 2.0"]:
        assert parse_constraint(bad) is None
    spaced = parse_constraint(">=  1.0,   <2.0")
    assert spaced.text == ">= 1.0, <2.0"


def test_caret_bounds():
    assert bounds("^1.2.3") == ">=1.2.3, <2.0.0"
    assert bounds("^1.2") == ">=1.2.0, <2.0.0"
    assert bounds("^1") == ">=1.0.0, <2.0.0"
    assert bounds("^0.4.1") == ">=0.4.1, <0.5.0"
    assert bounds("^0.0.3") == ">=0.0.3, <0.1.0"
    assert bounds("^0") == ">=0.0.0, <0.1.0"


def test_tilde_bounds():
    assert bounds("~2.0.1") == ">=2.0.1, <2.1.0"
    assert bounds("~1.2.3") == ">=1.2.3, <1.3.0"
    assert bounds("~1.2") == ">=1.2.0, <1.3.0"
    assert bounds("~1") == ">=1.0.0, <2.0.0"
    assert bounds("~0.0.3") == ">=0.0.3, <0.1.0"


def test_other_constraint_bounds():
    assert bounds("1.2.3") == "=1.2.3"
    assert bounds("=1.2") == "=1.2.0"
    assert bounds(">1") == ">1.0.0"
    assert bounds(">=1.0, <2.0") == ">=1.0.0, <2.0.0"
    assert bounds("<=0.9.9") == "<=0.9.9"
    assert bounds("*") == "*"
    assert bounds("*, <3") == "<3.0.0"
    assert bounds("^1.2, <1.5") == ">=1.2.0, <2.0.0, <1.5.0"


def test_matching():
    assert accepts("^1.2", "1.10.0")
    assert accepts(">=1.9.0", "1.10.0")
    assert not accepts("<1.9.0", "1.10.0")
    assert accepts("~2.0.1", "2.0.5")
    assert not accepts("~2.0.1", "2.1.0")
    assert not accepts("~2.0.1", "2.0.0")
    assert accepts("*", "0.0.0")
    assert accepts(">=1.0, <2.0", "1.99.0")
    assert not accepts(">=1.0, <2.0", "2.0.0")
    assert accepts("=1.2", "1.2.0")
    assert not accepts("1.2.3", "1.2.4")
    assert not accepts("^0.4.1", "0.5.0")
    assert accepts("^0.4.1", "0.4.9")
    assert accepts("<=1.2.10", "1.2.9")
    assert not accepts(">1.2.9", "1.2.9")


def test_best_match_picks_the_newest_matching_release():
    text = "package web 1.2.0\npackage web 1.10.0\npackage web 1.9.0\npackage web 2.0.0\npackage web 0.9.0"
    registry = parse_manifest(text).registry

    def pick(name, constraint):
        release = best_match(registry, name, parse_constraint(constraint))
        return None if release is None else format_version(release.version)

    assert pick("web", "^1.0") == "1.10.0"
    assert pick("web", "*") == "2.0.0"
    assert pick("web", "<1.10") == "1.9.0"
    assert pick("web", "~1.2.0") == "1.2.0"
    assert pick("web", ">=3") is None
    assert pick("nope", "*") is None


def test_manifest_parsing():
    text = ("# deps\nrequire web ^1.2\nrequire  log  >=1.0,  <2.0\n\npackage web 1.2.0\n  needs log ^1.0\n"
            "  needs http ~2.0.1\npackage log 1.4.2\npackage web 1.3.0\n")
    m = parse_manifest(text)
    assert [r.name for r in m.requirements] == ["web", "log"]
    assert [r.constraint.text for r in m.requirements] == ["^1.2", ">=1.0, <2.0"]
    assert list(m.registry.packages) == ["web", "log"]
    web = m.registry.packages["web"]
    assert [format_version(r.version) for r in web] == ["1.2.0", "1.3.0"]
    assert [f"{n.name} {n.constraint.text}" for n in web[0].needs] == ["log ^1.0", "http ~2.0.1"]
    assert web[1].needs == []
    assert m.registry.packages["log"][0].needs == []
    empty = parse_manifest("\n# nothing\n")
    assert empty.requirements == []
    assert empty.registry.packages == {}


def test_manifest_errors():
    assert plan_error("requires web ^1") == "line 1: unknown keyword `requires`"
    assert plan_error("# a\n\nrequire web") == "line 3: expected `require NAME CONSTRAINT`"
    assert plan_error("package web 1.0.0\nneeds http") == "line 2: expected `needs NAME CONSTRAINT`"
    assert plan_error("package web") == "line 1: expected `package NAME VERSION`"
    assert plan_error("package web 1.0.0 extra") == "line 1: expected `package NAME VERSION`"
    assert plan_error("require Web ^1") == "line 1: invalid package name `Web`"
    assert plan_error("package 9lives 1.0.0") == "line 1: invalid package name `9lives`"
    assert plan_error("package web 1.0") == "line 1: invalid version `1.0`"
    assert plan_error("require web ~>1.0") == "line 1: invalid constraint `~>1.0`"
    assert plan_error("require web >=1.0,   <2.0,") == "line 1: invalid constraint `>=1.0, <2.0,`"
    assert plan_error("needs log ^1") == "line 1: `needs` must follow a `package` line"
    assert plan_error("needs Log ^1") == "line 1: invalid package name `Log`"
    assert plan_error("package web 1.0.0\npackage log 1.0.0\npackage web 1.0.0") == "line 3: `web` 1.0.0 is listed twice"


def test_resolution_chooses_versions_and_records_dependencies():
    r = resolve(parse_manifest(TYPICAL))
    assert list(r.versions) == ["web", "http", "log", "json", "cli"]
    assert r.versions == {
        "web": v("1.10.0"),
        "http": v("2.1.0"),
        "log": v("1.10.1"),
        "json": v("1.0.0"),
        "cli": v("0.3.2"),
    }
    assert r.deps == {
        "web": ["http", "log", "json"],
        "http": ["log"],
        "log": [],
        "json": [],
        "cli": ["log"],
    }


def test_dependencies_on_packages_chosen_earlier_are_recorded():
    text = ("require a ^1\nrequire b ^1\npackage a 1.0.0\n  needs c ^1\npackage b 1.0.0\n  needs c ^1\n"
            "  needs a ^1\n  needs c >=1.0\npackage c 1.0.0\n")
    r = resolve(parse_manifest(text))
    assert r.deps == {"a": ["c"], "b": ["c", "a"], "c": []}
    assert plan(text) == ["install c 1.0.0", "install a 1.0.0 (needs c)", "install b 1.0.0 (needs a, c)"]


def test_resolve_errors():
    try:
        resolve(parse_manifest("require web ^1"))
    except ResolveError as e:
        assert (e.kind, e.fields) == ("missing", {"name": "web", "required_by": "root"})
    else:
        raise AssertionError("resolve accepted a missing package")
    assert plan_error("require web ^1") == "no package `web` (required by root)"
    assert plan_error("require web ^1\npackage web 1.0.0\n  needs http ^2") == "no package `http` (required by web)"
    assert plan_error("require web ^2\npackage web 1.0.0\npackage web 1.5.0") == (
        "no version of `web` matches `^2` (required by root)")
    assert plan_error("require web ^1\npackage web 1.0.0\n  needs http ~2.0.1\npackage http 2.1.0") == (
        "no version of `http` matches `~2.0.1` (required by web)")
    conflict = ("require log ^1\nrequire api ^1\npackage log 1.4.2\npackage log 2.0.0\npackage api 1.0.0\n"
                "  needs log >=2.0\n")
    assert plan_error(conflict) == "`log` 1.4.2 is already chosen and doesn't match `>=2.0` (required by api)"
    assert plan_error("require log ^1\nrequire log >= 1.5\npackage log 1.4.2") == (
        "`log` 1.4.2 is already chosen and doesn't match `>= 1.5` (required by root)")


def test_find_cycle():
    assert find_cycle({}) is None
    assert find_cycle({"a": ["b"], "b": [], "c": ["a", "b"]}) is None
    assert find_cycle({"a": ["a"]}) == ["a", "a"]
    assert find_cycle({"a": ["b"], "b": ["c"], "c": ["a"]}) == ["a", "b", "c", "a"]
    branches = {"app": ["web", "db"], "db": [], "web": ["cache"], "cache": ["web"]}
    assert find_cycle(branches) == ["web", "cache", "web"]
    assert find_cycle({"a": ["b"], "b": [], "c": ["d"], "d": ["c"]}) == ["c", "d", "c"]


def test_a_dependency_cycle_is_an_error():
    text = ("require app *\npackage app 1.0.0\n  needs web ^1\n  needs db ^1\npackage db 1.0.0\n"
            "package web 1.0.0\n  needs cache ^1\npackage cache 1.0.0\n  needs web ^1\n")
    try:
        plan(text)
    except PlanError as e:
        assert (e.kind, e.path) == ("cycle", ["web", "cache", "web"])
    else:
        raise AssertionError("plan accepted a dependency cycle")
    assert plan_error(text) == "dependency cycle: web -> cache -> web"


def test_a_package_that_needs_itself_is_a_cycle():
    assert plan_error("require a ^1\npackage a 1.0.0\n  needs a ^1") == "dependency cycle: a -> a"
    assert plan_error("require a ^1\npackage a 1.0.0\n  needs a ^2") == (
        "`a` 1.0.0 is already chosen and doesn't match `^2` (required by a)")


def test_install_order_puts_dependencies_first():
    assert install_order({"web": ["http", "log"], "http": ["log"], "log": []}) == ["log", "http", "web"]
    assert install_order({}) == []
    assert install_order({"b": [], "a": []}) == ["a", "b"]
    assert install_order({"x": ["y", "y"], "y": []}) == ["y", "x"]


def test_install_order_breaks_ties_by_name():
    assert install_order({"a": ["b"], "b": [], "z": []}) == ["b", "a", "z"]
    deps = {"web": ["http", "log", "json"], "http": ["log"], "log": [], "json": [], "cli": ["log"]}
    assert install_order(deps) == ["json", "log", "cli", "http", "web"]
    text = "require z *\nrequire a *\npackage a 1.0.0\n  needs b ^1\npackage b 1.0.0\npackage z 1.0.0"
    assert plan(text) == ["install b 1.0.0", "install a 1.0.0 (needs b)", "install z 1.0.0"]


def test_plan_for_a_typical_manifest():
    assert plan(TYPICAL) == [
        "install json 1.0.0",
        "install log 1.10.1",
        "install cli 0.3.2 (needs log)",
        "install http 2.1.0 (needs log)",
        "install web 1.10.0 (needs http, json, log)",
    ]
    assert plan("") == []


def test_reported_problems():
    assert plan("require web ^1.2\npackage web 1.2.0\npackage web 1.9.0\npackage web 1.10.0") == ["install web 1.10.0"]
    assert plan("require http ~2.0.1\npackage http 2.0.1\npackage http 2.0.5\npackage http 2.1.0") == (
        ["install http 2.0.5"])
    cycle = "require app ^1.0\npackage app 1.0.0\n  needs lib ^1.0\npackage lib 1.0.0\n  needs app ^1.0"
    assert plan_error(cycle) == "dependency cycle: app -> lib -> app"


def test_compare_agrees_with_numeric_order():
    rng = random.Random(3)
    cases = [(0, 0, 0, 0), (29, 29, 29, 29), (10, 0, 9, 0), (2, 10, 2, 9), (0, 29, 1, 0)]
    cases += [tuple(rng.randrange(30) for _ in range(4)) for _ in range(95)]
    for m1, p1, m2, p2 in cases:
        x = Version(major=1, minor=m1, patch=p1)
        y = Version(major=1, minor=m2, patch=p2)
        expected = -1 if (m1, p1) < (m2, p2) else 1 if (m1, p1) > (m2, p2) else 0
        assert sign(compare(x, y)) == expected
        assert sign(compare(y, x)) == -expected


def test_install_order_follows_the_step_by_step_rule():
    rng = random.Random(8)
    lists = [[], [0], [8, 16, 24]] + [[rng.randrange(0, 10**6) for _ in range(rng.randrange(0, 40))]
                                      for _ in range(97)]
    names = ["h", "c", "f", "a", "g", "b", "e", "d"]
    for edges in lists:
        deps = {name: [] for name in names}
        for x in edges:
            i = x % 8
            j = x // 8 % 8
            if j < i and names[j] not in deps[names[i]]:
                deps[names[i]].append(names[j])
        assert install_order(deps) == oracle(deps)
