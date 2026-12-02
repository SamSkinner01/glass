# Fix the dependency resolver

The package below reads a manifest (a project's requirements plus the releases a package registry offers), chooses a version of every package the project needs, and prints an install plan. Users have reported wrong plans. Find and fix the bugs so that every function behaves as described here. Keep all signatures as they are.

The code is split across eight modules:

- `version.py`: `Version`, `parse_version`, `parse_partial`, `format_version` and `compare`.
- `constraint.py`: `Op`, `Comparator`, `Constraint`, `parse_constraint`, `matches` and `bounds_text`.
- `registry.py`: `Requirement`, `Release`, `Registry`, `has_package` and `best_match`.
- `manifest.py`: `Manifest`, the `ManifestError` exception, `explain_manifest`, `parse_manifest` and `valid_name`.
- `resolve.py`: `Resolution`, the `ResolveError` exception, `explain_resolve` and `resolve`.
- `graph.py`: `find_cycle`.
- `plan.py`: the `PlanError` exception, `explain`, `plan`, `render_plan` and `install_order`.
- `main.py`: the entry point, which prints `plan` of standard input.

## Intended behavior

**Versions.** A release version is `MAJOR.MINOR.PATCH`. `parse_partial` reads one to three dot-separated parts (missing parts are 0) and also returns how many were given; each part is 1 to 6 ASCII digits, with no leading zero unless the part is `0`. `parse_version` accepts exactly three parts. `format_version` gives `"1.10.0"`. `compare(a, b) -> int` orders versions numerically by major, then minor, then patch: negative when `a` is older, 0 when equal, positive when `a` is newer. So 1.10.0 is newer than 1.9.0, and 1.2.10 is newer than 1.2.9.

**Constraints.** `parse_constraint(text) -> Constraint | None` reads one or more comma-separated parts; whitespace around a part and after its operator is ignored, and an empty part makes the whole constraint invalid (`None`). `Constraint.text` is the text as written, with each run of whitespace made one space. Each part is `*` or a version of one to three parts (missing parts are 0), optionally after an operator, and becomes these comparators, in order:

| Part | Comparators | Example |
|---|---|---|
| `V` or `=V` | `=V` | `=1.2` is `=1.2.0` |
| `>V`, `>=V`, `<V`, `<=V` | the same | `<2` is `<2.0.0` |
| `^V` | `>=V`, then `<` the next major version; when V's major is 0, `<` the next minor version | `^1.2` is `>=1.2.0, <2.0.0`; `^0.4.1` is `>=0.4.1, <0.5.0`; `^0` is `>=0.0.0, <0.1.0` |
| `~V` | `>=V`, then `<` the next minor version; when V has only a major part, `<` the next major version | `~1.2.3` is `>=1.2.3, <1.3.0`; `~1.2` is `>=1.2.0, <1.3.0`; `~1` is `>=1.0.0, <2.0.0` |
| `*` | none | |

`matches(constraint, v)` is true when every comparator holds for `v` (using `compare`). `bounds_text` writes the comparators joined by `", "`, such as `">=1.2.0, <2.0.0"`, or `"*"` when there are none.

**Manifests.** `parse_manifest(text) -> Manifest` reads one statement per line; blank lines and lines whose first word starts with `#` are skipped, and words are separated by any whitespace:

- `require NAME CONSTRAINT`: a requirement of the project. The constraint is the rest of the line (its words joined by single spaces).
- `package NAME VERSION`: a release in the registry. `Registry.packages` maps each name to its releases in file order.
- `needs NAME CONSTRAINT`: a requirement of the release on the closest `package` line above.

A name is a lowercase ASCII letter followed by lowercase ASCII letters, digits and `-`. It raises `ManifestError` for the first problem in file order; on one line the checks are, in order: the keyword, the number of words, the name, the version or constraint, then for `needs` that a `package` line came before, and for `package` that the same version isn't listed already. `explain_manifest` gives ``"line 3: unknown keyword `pkg`"``, ``"line 3: expected `package NAME VERSION`"`` (exactly three words; `require` and `needs` need at least three: ``"expected `needs NAME CONSTRAINT`"``), ``"line 3: invalid package name `Web`"``, ``"line 3: invalid version `1.2`"``, ``"line 3: invalid constraint `~>1.0`"``, ``"line 3: `needs` must follow a `package` line"`` and ``"line 7: `http` 2.0.1 is listed twice"``.

**Resolution.** `resolve(manifest) -> Resolution` handles the project's requirements in file order, each one depth-first. For a requirement of package N with constraint C, required by P (a package, or `"root"` for the project):

- If N already has a version, it must match C, or it raises `ResolveError("conflict", name=N, chosen=version, constraint=C's text, required_by=P)`. Nothing is ever chosen twice.
- Otherwise N must be in the registry (`ResolveError("missing", name=..., required_by=...)`), and gets its newest release that matches C (`ResolveError("no_match", name=..., constraint=..., required_by=...)` if none does). Then that release's requirements are handled, in order, with N as P, before anything else.

`Resolution.versions` holds every chosen version, in the order they were chosen. `Resolution.deps` has an entry for every chosen package listing every package its release needs, whether or not that package already had a version: in the order of its `needs` lines, without repeats. `explain_resolve` gives ``"no package `http` (required by web)"``, ``"no version of `http` matches `~2.0.1` (required by web)"`` and ``"`log` 1.4.2 is already chosen and doesn't match `>=2.0` (required by api)"``.

**Cycles.** `find_cycle(deps) -> list[str] | None` (`deps` maps each package to its dependencies) searches depth-first, starting from every package in name order and following dependencies in name order, never exploring a package twice. The first time it reaches a package already on the path it followed, the cycle is that part of the path, then the package again: `["a", "b", "a"]`. A package that needs itself is the cycle `["a", "a"]`.

**Plans.** `plan(text) -> list[str]` parses the manifest, resolves it, raises `PlanError("cycle", path=...)` if `find_cycle` finds a cycle in the resolution's `deps`, and otherwise returns `render_plan` of the resolution; a `ManifestError` or `ResolveError` is raised as `PlanError("manifest", cause=e)` or `PlanError("resolve", cause=e)`. `install_order(deps) -> list[str]` (given an entry for every package and no cycles) installs every package after its dependencies; at each step the next package is the alphabetically first of those whose dependencies are all installed. `render_plan` gives one line per package in install order: `"install log 1.4.2"`, or `"install web 1.10.0 (needs http, log)"` with the dependencies in alphabetical order. `explain` gives the manifest or resolve error's message, or `"dependency cycle: a -> b -> a"`.

## Reported problems

1. For the manifest below, `plan` returns `["install web 1.9.0"]`:
   ```
   require web ^1.2
   package web 1.2.0
   package web 1.9.0
   package web 1.10.0
   ```
2. For the manifest below, `plan` returns `["install http 2.0.1"]`:
   ```
   require http ~2.0.1
   package http 2.0.1
   package http 2.0.5
   package http 2.1.0
   ```
3. `app` and `lib` need each other, but for the manifest below `plan` returns `["install lib 1.0.0", "install app 1.0.0 (needs lib)"]`:
   ```
   require app ^1.0
   package app 1.0.0
     needs lib ^1.0
   package lib 1.0.0
     needs app ^1.0
   ```

There may be more than one bug behind these reports, and the reports may not show every bug. The hidden tests import `bounds_text`, `matches` and `parse_constraint` from `constraint`, `find_cycle` from `graph`, `parse_manifest` from `manifest`, `PlanError`, `explain`, `install_order` and `plan` from `plan`, `best_match` from `registry`, `ResolveError` and `resolve` from `resolve`, and `Version`, `compare`, `format_version` and `parse_version` from `version`. Reply with every file you change, in full.
