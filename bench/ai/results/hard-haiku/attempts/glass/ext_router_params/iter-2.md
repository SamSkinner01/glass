```glass path=src/matcher.gls
use route.{Route, Segment}

/// The result of looking up a request in the route table.
pub enum RouteMatch {
    /// The route that answers the request, with the values of its parameters.
    Found(route: Route, params: Map[String, String]),
    /// The path is known, but not with this method: the methods it does allow, sorted.
    MethodNotAllowed(allowed: List[String]),
    /// No route's pattern matches the path.
    NotFound,
}

/// Finds the route for a request method and its decoded path segments. The candidates are the routes
/// whose pattern matches the path and whose method is the request's method (HEAD requests are answered
/// by GET routes); the most specific candidate wins, and the earliest of equally specific ones.
/// When there is no candidate but some pattern matches, the answer lists the methods of the matching
/// routes.
pub fn find_route(routes: List[Route], method: String, segments: List[String]) -> RouteMatch {
    let wanted = route_method(method)
    var best: Option[Route] = None
    var best_params: Map[String, String] = [:]
    var seen: List[String] = []
    for route in routes {
        match bind(route.segments, segments) {
            None => {},
            Some(params) => {
                if !seen.contains(route.method) {
                    seen.push(route.method)
                }
                if route.method == wanted {
                    let better = match best {
                        None => true,
                        Some(current) => more_specific(a: route.segments, b: current.segments),
                    }
                    if better {
                        best = Some(route)
                        best_params = params
                    }
                }
            },
        }
    }
    match best {
        Some(route) => RouteMatch.Found(route: route, params: best_params),
        None => {
            if seen.contains("GET") && !seen.contains("HEAD") {
                seen.push("HEAD")
            }
            if seen.is_empty() {
                RouteMatch.NotFound
            } else {
                RouteMatch.MethodNotAllowed(allowed: seen.sorted())
            }
        },
    }
}

/// The table method that answers a request method: GET for HEAD, otherwise the method itself.
pub fn route_method(method: String) -> String {
    if method == "HEAD" { "GET" } else { method }
}

/// The parameter values if the pattern matches the path segments, otherwise None.
fn bind(shape: List[Segment], segments: List[String]) -> Option[Map[String, String]] {
    if shape.len() != segments.len() {
        return None
    }
    var params: Map[String, String] = [:]
    for i in 0..shape.len() {
        match shape[i] {
            Segment.Static(text) => {
                if text != segments[i] {
                    return None
                }
            },
            Segment.Param(name) => params[name] = segments[i],
        }
    }
    Some(params)
}

/// Whether pattern `a` is more specific than `b`: at the first position where one has a static segment
/// and the other a parameter, the static one is more specific.
fn more_specific(a: List[Segment], b: List[Segment]) -> Bool {
    for pair in a.zip(b) {
        match pair {
            (Segment.Static(..), Segment.Param(..)) => return true,
            (Segment.Param(..), Segment.Static(..)) => return false,
            _ => {},
        }
    }
    false
}
```


```glass path=src/table.gls
use handlers.{HANDLERS}
use route.{METHODS, Route, Segment, pattern}

/// Why a route table couldn't be loaded. `line` counts from 1.
pub enum TableError {
    Syntax(line: Int, detail: String),
    UnknownMethod(line: Int, method: String),
    BadPattern(line: Int, pattern: String, reason: String),
    UnknownHandler(line: Int, name: String),
    UnknownOption(line: Int, option: String),
    /// The same method and pattern as an earlier line.
    Duplicate(line: Int, method: String, pattern: String, first_line: Int),
    /// The same shape as an earlier line's pattern, with different parameter names.
    Conflict(line: Int, pattern: String, other: String, other_line: Int),
}

/// Reads a route table: one route per line, `METHOD PATTERN HANDLER [auth]`, with words separated
/// by any whitespace. Blank lines and lines whose first non-blank character is `#` are skipped.
///
/// Each line is checked in this order: at least three words, the method (one of `METHODS`), the
/// pattern (see `parse_pattern`), the handler (one of `HANDLERS`), then any further words, of which
/// only `auth` is known. Then the line is compared with the earlier routes: a route of the same shape
/// with other parameter names is a `Conflict`, and a route with the same method and pattern is a
/// `Duplicate`. Lines are checked from the top, and the first problem is returned.
pub fn parse_table(text: String) -> Result[List[Route], TableError] {
    var routes: List[Route] = []
    for (i, raw) in text.lines().enumerate() {
        let line = i + 1
        let trimmed = raw.trim()
        if trimmed.is_empty() || trimmed.starts_with("#") {
            continue
        }
        let words = trimmed.split_whitespace()
        if words.len() < 3 {
            return Err(
                TableError.Syntax(
                    line: line,
                    detail: "expected `METHOD PATTERN HANDLER`, got ${words.len()} word(s)",
                ),
            )
        }
        let method = words[0]
        if !METHODS.contains(method) {
            return Err(TableError.UnknownMethod(line: line, method: method))
        }
        let segments = parse_pattern(words[1])
            .map_err(fn(reason) => {
                TableError.BadPattern(line: line, pattern: words[1], reason: reason)
            })?
        let handler = words[2]
        if !HANDLERS.contains(handler) {
            return Err(TableError.UnknownHandler(line: line, name: handler))
        }
        var auth = false
        for option in words.skip(3) {
            if option != "auth" {
                return Err(TableError.UnknownOption(line: line, option: option))
            }
            auth = true
        }
        let route = Route { method, segments, handler, auth, line }
        match routes.find(fn(r) => same_shape(a: r.segments, b: segments)) {
            Some(other) => {
                if other.segments != segments {
                    return Err(
                        TableError.Conflict(
                            line: line,
                            pattern: pattern(route),
                            other: pattern(other),
                            other_line: other.line,
                        ),
                    )
                }
            },
            None => {},
        }
        match routes.find(fn(r) => r.method == method && r.segments == segments) {
            Some(first) => {
                return Err(
                    TableError.Duplicate(
                        line: line,
                        method: method,
                        pattern: pattern(route),
                        first_line: first.line,
                    ),
                )
            },
            None => {},
        }
        routes.push(route)
    }
    Ok(routes)
}

/// Splits a pattern into segments, or gives the reason it's invalid. "/" is the root, with no segments.
/// Otherwise the pattern is `/` followed by segments separated by `/`, each checked from left to right.
/// A segment starting with `:` is a parameter: its name must be a lowercase ASCII letter or `_`, then
/// lowercase letters, digits or `_`, and no earlier segment may use the same name. Any other segment is
/// static:
/// - an empty segment (as in "/a//b" or "/a/") is "empty segment";
/// - "." and ".." are "`.` and `..` are not allowed";
/// - a segment may only use lowercase ASCII letters, digits, `-`, `_` and `.`; the first other
///   character `c` is "invalid character `c`".
pub fn parse_pattern(text: String) -> Result[List[Segment], String] {
    if !text.starts_with("/") {
        return Err("must start with `/`")
    }
    if text == "/" {
        return Ok([])
    }
    var segments: List[Segment] = []
    var names: List[String] = []
    for segment in text.slice(start: 1, end: text.len()).split("/") {
        if segment.starts_with(":") {
            let name = segment.slice(start: 1, end: segment.len())
            if !valid_param_name(name) {
                return Err("invalid parameter `${segment}`")
            }
            if names.contains(name) {
                return Err("parameter `${name}` appears twice")
            }
            names.push(name)
            segments.push(Segment.Param(name: name))
        } else {
            if segment.is_empty() {
                return Err("empty segment")
            }
            if segment == "." || segment == ".." {
                return Err("`.` and `..` are not allowed")
            }
            match segment.chars().find(fn(c) => !static_char(c)) {
                Some(c) => return Err("invalid character `${c}`"),
                None => {},
            }
            segments.push(Segment.Static(text: segment))
        }
    }
    Ok(segments)
}

/// A message for people, starting with the line: "line 3: unknown method `FETCH`".
pub fn explain(error: TableError) -> String {
    match error {
        TableError.Syntax(line, detail) => "line ${line}: ${detail}",
        TableError.UnknownMethod(line, method) => "line ${line}: unknown method `${method}`",
        TableError.BadPattern(line, pattern, reason) => "line ${line}: bad pattern `${pattern}`: ${reason}",
        TableError.UnknownHandler(line, name) => "line ${line}: unknown handler `${name}`",
        TableError.UnknownOption(line, option) => "line ${line}: unknown option `${option}`",
        TableError.Duplicate(line, method, pattern, first_line) => {
            "line ${line}: duplicate route `${method} ${pattern}` (first on line ${first_line})"
        },
        TableError.Conflict(line, pattern, other, other_line) => {
            "line ${line}: `${pattern}` conflicts with `${other}` on line ${other_line}"
        },
    }
}

/// Whether two patterns have the same shape: as many segments, and at each position both are
/// parameters, or both are static with the same text.
fn same_shape(a: List[Segment], b: List[Segment]) -> Bool {
    if a.len() != b.len() {
        return false
    }
    for pair in a.zip(b) {
        let same = match pair {
            (Segment.Param(..), Segment.Param(..)) => true,
            (Segment.Static(text: x), Segment.Static(text: y)) => x == y,
            _ => false,
        }
        if !same {
            return false
        }
    }
    true
}

fn valid_param_name(name: String) -> Bool {
    let cs = name.chars()
    if cs.is_empty() {
        return false
    }
    let first = cs[0]
    let first_ok = (first >= 'a' && first <= 'z') || first == '_'
    first_ok && cs.all(fn(c) => (c >= 'a' && c <= 'z') || c.is_digit() || c == '_')
}

fn static_char(c: Char) -> Bool {
    (c >= 'a' && c <= 'z') || c.is_digit() || c == '-' || c == '_' || c == '.'
}
```
