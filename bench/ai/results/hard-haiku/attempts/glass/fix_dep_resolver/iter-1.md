```glass path=src/version.gls
/// A release version, MAJOR.MINOR.PATCH.
pub struct Version {
    major: Int,
    minor: Int,
    patch: Int,
}

/// Parses a release version, "MAJOR.MINOR.PATCH" (see `parse_partial` for the parts).
pub fn parse_version(text: String) -> Option[Version] {
    let (version, parts) = parse_partial(text)?
    if parts != 3 {
        return None
    }
    Some(version)
}

/// Parses a version with one to three parts, as constraints write them: "1", "1.2" or "1.2.3".
/// Each part is 1 to 6 ASCII digits, without a leading zero unless the part is "0". Missing parts
/// are 0. Also returns how many parts were given.
pub fn parse_partial(text: String) -> Option[(Version, Int)] {
    let pieces = text.split(".")
    if pieces.len() > 3 {
        return None
    }
    var numbers: List[Int] = []
    for piece in pieces {
        numbers.push(part(piece)?)
    }
    let given = numbers.len()
    while numbers.len() < 3 {
        numbers.push(0)
    }
    Some((Version { major: numbers[0], minor: numbers[1], patch: numbers[2] }, given))
}

/// "1.10.0".
pub fn format_version(version: Version) -> String {
    "${version.major}.${version.minor}.${version.patch}"
}

/// Orders two versions numerically: negative when `a` is older than `b`, 0 when they're the same,
/// positive when `a` is newer.
pub fn compare(a: Version, b: Version) -> Int {
    if a.major != b.major {
        return a.major - b.major
    }
    if a.minor != b.minor {
        return a.minor - b.minor
    }
    a.patch - b.patch
}

fn part(text: String) -> Option[Int] {
    let chars = text.chars()
    if chars.is_empty() || chars.len() > 6 || !chars.all(fn(c) => c.is_digit()) {
        return None
    }
    if chars.len() > 1 && chars[0] == '0' {
        return None
    }
    text.parse_int()
}
```

```glass path=src/constraint.gls
use version.{Version, compare, format_version, parse_partial}

/// How a comparator relates a version to its own.
pub enum Op {
    Eq,
    Gt,
    Ge,
    Lt,
    Le,
}

/// One condition on a version, such as `>=1.2.0`.
pub struct Comparator {
    op: Op,
    version: Version,
}

/// A version constraint. A version matches when every comparator holds; with no comparators,
/// every version matches.
pub struct Constraint {
    /// The constraint as written, with each run of whitespace made one space.
    text: String,
    comparators: List[Comparator],
}

/// Parses a constraint: one or more parts separated by commas, each `*`, an operator (`=`, `>`,
/// `>=`, `<`, `<=`, `^` or `~`) followed by a version of one to three parts, or a bare version.
/// Whitespace around a part or after its operator is ignored.
pub fn parse_constraint(text: String) -> Option[Constraint] {
    var comparators: List[Comparator] = []
    for piece in text.split(",") {
        comparators = comparators + parse_piece(piece.trim())?
    }
    Some(Constraint { text: text.split_whitespace().join(" "), comparators: comparators })
}

/// Whether `version` satisfies every comparator of `constraint`.
pub fn matches(constraint: Constraint, version: Version) -> Bool {
    constraint.comparators.all(fn(c) => holds(c, version: version))
}

/// The comparators written out, such as ">=1.2.0, <2.0.0", or "*" when there are none.
pub fn bounds_text(constraint: Constraint) -> String {
    if constraint.comparators.is_empty() {
        return "*"
    }
    constraint.comparators.map(fn(c) => "${op_text(c.op)}${format_version(c.version)}").join(", ")
}

fn parse_piece(piece: String) -> Option[List[Comparator]] {
    if piece == "*" {
        return Some([])
    }
    let (op, rest) = split_operator(piece)
    let (version, parts) = parse_partial(rest.trim())?
    match op {
        "" | "=" => Some([Comparator { op: Op.Eq, version: version }]),
        ">" => Some([Comparator { op: Op.Gt, version: version }]),
        ">=" => Some([Comparator { op: Op.Ge, version: version }]),
        "<" => Some([Comparator { op: Op.Lt, version: version }]),
        "<=" => Some([Comparator { op: Op.Le, version: version }]),
        "^" => Some(between(low: version, below: caret_upper(version))),
        "~" => Some(between(low: version, below: tilde_upper(version, parts: parts))),
        _ => None,
    }
}

fn split_operator(piece: String) -> (String, String) {
    for op in [">=", "<=", ">", "<", "=", "^", "~"] {
        if piece.starts_with(op) {
            return (op, piece.slice(start: op.len(), end: piece.len()))
        }
    }
    ("", piece)
}

/// At least `low` and below `below`.
fn between(low: Version, below: Version) -> List[Comparator] {
    [Comparator { op: Op.Ge, version: low }, Comparator { op: Op.Lt, version: below }]
}

/// The first version a caret constraint excludes.
fn caret_upper(version: Version) -> Version {
    if version.major > 0 {
        Version { major: version.major + 1, minor: 0, patch: 0 }
    } else {
        Version { major: 0, minor: version.minor + 1, patch: 0 }
    }
}

/// The first version a tilde constraint excludes: the next minor version, or the next major
/// version when only a major part was written.
fn tilde_upper(version: Version, parts: Int) -> Version {
    if parts == 1 {
        Version { major: version.major + 1, minor: 0, patch: 0 }
    } else {
        Version { major: version.major, minor: version.minor + 1, patch: 0 }
    }
}

fn holds(comparator: Comparator, version: Version) -> Bool {
    let order = compare(a: version, b: comparator.version)
    match comparator.op {
        Op.Eq => order == 0,
        Op.Gt => order > 0,
        Op.Ge => order >= 0,
        Op.Lt => order < 0,
        Op.Le => order <= 0,
    }
}

fn op_text(op: Op) -> String {
    match op {
        Op.Eq => "=",
        Op.Gt => ">",
        Op.Ge => ">=",
        Op.Lt => "<",
        Op.Le => "<=",
    }
}
```

```glass path=src/resolve.gls
use constraint.{matches}
use registry.{Registry, Requirement, best_match, has_package}
use manifest.{Manifest}
use version.{Version, format_version}

/// The outcome of resolving a manifest.
pub struct Resolution {
    /// The version chosen for every package, in the order the versions were chosen.
    versions: Map[String, Version],
    /// For every chosen package, the packages its release needs, in the order of its `needs`
    /// lines, without repeats.
    deps: Map[String, List[String]],
}

/// Why a manifest couldn't be resolved. `required_by` names the package whose release has the
/// requirement, or is "root" for the project's own requirements.
pub enum ResolveError {
    Missing(name: String, required_by: String),
    NoMatch(name: String, constraint: String, required_by: String),
    Conflict(name: String, chosen: Version, constraint: String, required_by: String),
}

/// A message for people, such as "no package `http` (required by web)".
pub fn explain_resolve(error: ResolveError) -> String {
    match error {
        ResolveError.Missing(name, required_by) => "no package `${name}` (required by ${required_by})",
        ResolveError.NoMatch(name, constraint, required_by) => {
            "no version of `${name}` matches `${constraint}` (required by ${required_by})"
        },
        ResolveError.Conflict(name, chosen, constraint, required_by) => {
            let v = format_version(chosen)
            "`${name}` ${v} is already chosen and doesn't match `${constraint}` (required by ${required_by})"
        },
    }
}

/// Chooses a version for every package the project needs, directly or indirectly. The project's
/// requirements are handled in order, each one depth-first: a package that has no version yet
/// gets the newest release that matches, and then that release's requirements are handled, in
/// order, before anything else. A package that already has a version must match the requirement
/// as it is; nothing is ever chosen twice.
pub fn resolve(manifest: Manifest) -> Result[Resolution, ResolveError] {
    var resolver = Resolver {
        registry: manifest.registry,
        resolution: Resolution { versions: [:], deps: [:] },
    }
    for requirement in manifest.requirements {
        resolver.require(requirement, parent: None)?
    }
    Ok(resolver.resolution)
}

struct Resolver {
    registry: Registry,
    resolution: Resolution,
}

impl Resolver {
    /// Handles one requirement of `parent` (None for the project itself). The requirement is
    /// recorded as a dependency of the parent even when the package already has a version.
    fn require(
        var self,
        requirement: Requirement,
        parent: Option[String],
    ) -> Result[(), ResolveError] {
        let name = requirement.name
        let constraint = requirement.constraint
        let required_by = parent.unwrap_or("root")
        match parent {
            Some(p) => self.resolution.add_dep(package: p, dep: name),
            None => {},
        }
        match self.resolution.versions.get(name) {
            Some(chosen) => {
                if !matches(constraint, version: chosen) {
                    return Err(
                        ResolveError.Conflict(
                            name: name,
                            chosen: chosen,
                            constraint: constraint.text,
                            required_by: required_by,
                        ),
                    )
                }
                return Ok(())
            },
            None => {},
        }
        if !has_package(self.registry, name: name) {
            return Err(ResolveError.Missing(name: name, required_by: required_by))
        }
        let release = match best_match(self.registry, name: name, constraint: constraint) {
            Some(release) => release,
            None => {
                return Err(
                    ResolveError.NoMatch(
                        name: name,
                        constraint: constraint.text,
                        required_by: required_by,
                    ),
                )
            },
        }
        self.resolution.versions[name] = release.version
        self.resolution.deps[name] = []
        for need in release.needs {
            self.require(need, parent: Some(name))?
        }
        Ok(())
    }
}

impl Resolution {
    /// Records that `package` needs `dep`, unless that's already recorded.
    fn add_dep(var self, package: String, dep: String) {
        if !self.deps[package].contains(dep) {
            self.deps[package].push(dep)
        }
    }
}
```

```glass path=src/plan.gls
use graph.{find_cycle}
use manifest.{ManifestError, explain_manifest, parse_manifest}
use resolve.{ResolveError, Resolution, explain_resolve, resolve}
use version.{format_version}

/// Why there's no install plan.
pub enum PlanError {
    Manifest(error: ManifestError),
    Resolve(error: ResolveError),
    Cycle(path: List[String]),
}

/// A message for people: the manifest or resolve error's message, or
/// "dependency cycle: a -> b -> a".
pub fn explain(error: PlanError) -> String {
    match error {
        PlanError.Manifest(error) => explain_manifest(error),
        PlanError.Resolve(error) => explain_resolve(error),
        PlanError.Cycle(path) => "dependency cycle: ${path.join(" -> ")}",
    }
}

/// The install plan for a manifest: one line per package, in install order (see
/// `install_order`).
pub fn plan(text: String) -> Result[List[String], PlanError] {
    let manifest = parse_manifest(text).map_err(fn(e) => PlanError.Manifest(error: e))?
    let resolution = resolve(manifest).map_err(fn(e) => PlanError.Resolve(error: e))?
    match find_cycle(resolution.deps) {
        Some(path) => return Err(PlanError.Cycle(path: path)),
        None => {},
    }
    Ok(render_plan(resolution))
}

/// "install log 1.4.2", or "install web 1.10.0 (needs http, log)" for a package with
/// dependencies, named in alphabetical order.
pub fn render_plan(resolution: Resolution) -> List[String] {
    install_order(resolution.deps)
        .map(fn(name) => {
            let line = "install ${name} ${format_version(resolution.versions[name])}"
            let needs = resolution.deps[name].sorted()
            if needs.is_empty() { line } else { "${line} (needs ${needs.join(", ")})" }
        })
}

/// The order to install packages in, given each package's dependencies (an entry for every
/// package, and no cycles): every package comes after its dependencies, and at each step the
/// next package is the alphabetically first of those whose dependencies are all installed.
pub fn install_order(deps: Map[String, List[String]]) -> List[String] {
    var waiting: Map[String, Int] = [:]
    var dependents: Map[String, List[String]] = [:]
    for e in deps.entries() {
        let needs = e.value.unique()
        waiting[e.key] = needs.len()
        for dep in needs {
            dependents.update(key: dep, default: [], fn(names) => names + [e.key])
        }
    }
    var ready = deps.keys().filter(fn(name) => waiting[name] == 0)
    var order: List[String] = []
    while !ready.is_empty() {
        let next = ready.min().expect("a ready package exists")
        ready = ready.filter(fn(name) => name != next)
        order.push(next)
        for name in dependents.get(next).unwrap_or([]) {
            waiting[name] -= 1
            if waiting[name] == 0 {
                ready.push(name)
            }
        }
    }
    order
}
```
