```glass path=src/table.gls
use handlers.{HANDLERS}
use route.{METHODS, Route, Segment, segment_text}

/// Why a route table couldn't be loaded. `line` counts from 1.
pub enum TableError {
    Syntax(line: Int, detail: String),
    UnknownMethod(line: Int, method: String),
    BadPattern(line: Int, pattern: String, reason: String),
    UnknownHandler(line: Int, name: String),
    UnknownOption(line: Int, option: String),
    Duplicate(line: Int, method: String, pattern: String, first_line: Int),
    Conflict(line: Int, pattern: String, other: String, other_line: Int),
}

/// Reads a route table: one route per line, `METHOD PATTERN HANDLER [auth]`, with words separated
/// by any whitespace. Blank lines and lines whose first non-blank character is `#` are skipped.
///
/// Each line is checked in this order: at least three words, the method (one of `METHODS`), the
/// pattern (see `parse_pattern`), the handler (one of `HANDLERS`), then any further words, of which
/// only `auth` is known, then the route against the earlier routes: a route whose pattern has the
/// same shape but other parameter names is a `Conflict`, and the same method and pattern again is
/// a `Duplicate`. Lines are checked from the top, and the first problem is returned.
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
        let this_pattern = pattern_text(segments)
        match routes.find(fn(r) => same_shape(a: r.segments, b: segments)) {
            Some(other) => {
                let other_pattern = pattern_text(other.segments)
                if other_pattern != this_pattern {
                    return Err(
                        TableError.Conflict(
                            line: line,
                            pattern: this_pattern,
                            other: other_pattern,
                            other_line: other.line,
                        ),
                    )
                }
            },
            None => {},
        }
        match routes.find(fn(r) => r.method == method && pattern_text(r.segments) == this_pattern) {
            Some(first) => {
                return Err(
                    TableError.Duplicate(
                        line: line,
                        method: method,
                        pattern: this_pattern,
                        first_line: first.line,
                    ),
                )
            },
            None => {},
        }
        routes.push(Route { method, segments, handler, auth, line })
    }
    Ok(routes)
}

/// Splits a pattern into segments, or gives the reason it's invalid. "/" is the root, with no segments.
/// Otherwise the pattern is `/` followed by segments separated by `/`, each checked from left to right:
/// - an empty segment (as in "/a//b" or "/a/") is "empty segment";
/// - a segment starting with `:` is a parameter whose name is the rest: a lowercase ASCII letter
///   or `_`, then lowercase ASCII letters, digits and `_` ("invalid parameter `SEGMENT`" otherwise),
///   and a name used by an earlier segment is "parameter `NAME` appears twice";
/// - "." and ".." are "`.` and `..` are not allowed";
/// - any other segment may only use lowercase ASCII letters, digits, `-`, `_` and `.`; the first
///   other character `c` is "invalid character `c`".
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
        if segment.is_empty() {
            return Err("empty segment")
        }
        if segment.starts_with(":") {
            let name = segment.slice(start: 1, end: segment.len())
            if !valid_param(name) {
                return Err("invalid parameter `${segment}`")
            }
            if names.contains(name) {
                return Err("parameter `${name}` appears twice")
            }
            names.push(name)
            segments.push(Segment.Param(name: name))
            continue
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

fn static_char(c: Char) -> Bool {
    (c >= 'a' && c <= 'z') || c.is_digit() || c == '-' || c == '_' || c == '.'
}

fn valid_param(name: String) -> Bool {
    let cs = name.chars()
    if cs.is_empty() {
        return false
    }
    let head = cs[0]
    if !((head >= 'a' && head <= 'z') || head == '_') {
        return false
    }
    cs.all(fn(c) => (c >= 'a' && c <= 'z') || c.is_digit() || c == '_')
}

fn pattern_text(segments: List[Segment]) -> String {
    "/" + segments.map(segment_text).join("/")
}

/// Whether two patterns have the same number of segments and, at every position, both are
/// parameters or both are static with the same text.
fn same_shape(a: List[Segment], b: List[Segment]) -> Bool {
    if a.len() != b.len() {
        return false
    }
    for (i, x) in a.enumerate() {
        let y = b[i]
        let same = match x {
            Segment.Static(text) => match y {
                Segment.Static(text: other) => text == other,
                Segment.Param(..) => false,
            },
            Segment.Param(..) => match y {
                Segment.Static(..) => false,
                Segment.Param(..) => true,
            },
        }
        if !same {
            return false
        }
    }
    true
}
```
