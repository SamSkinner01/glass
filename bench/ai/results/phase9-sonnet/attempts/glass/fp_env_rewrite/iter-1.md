```glass path=src/solution.gls
use std.fs

/// What `apply_updates` changed; keys are listed in the order of the updates.
pub struct Changes {
    added: List[String],
    changed: List[String],
    removed: List[String],
}

/// Why the file couldn't be updated.
pub enum EnvError {
    Unreadable(path: String),
    Malformed(line: Int),
    Unwritable(path: String),
}

/// One line of the file: kept verbatim, or an entry with its key, value and original text.
enum Line {
    Verbatim(text: String),
    Entry(key: String, value: String, raw: String),
}

fn split_lines(text: String) -> List[String] {
    if text.is_empty() {
        return []
    }
    let parts = text.split("\n")
    if text.ends_with("\n") {
        parts.take(parts.len() - 1)
    } else {
        parts
    }
}

fn has_key(line: Line, key: String) -> Bool {
    match line {
        Line.Entry(key: k, ..) => k == key,
        Line.Verbatim(..) => false,
    }
}

fn line_text(line: Line) -> String {
    match line {
        Line.Verbatim(text) => text,
        Line.Entry(raw, ..) => raw,
    }
}

/// Applies `updates` to the KEY=VALUE file at `path` and writes it back.
/// `Some(value)` sets a key; `None` removes it.
pub fn apply_updates(path: String, updates: List[(String, Option[String])]) -> Result[Changes, EnvError] uses fs {
    let text = fs.read_text(path).map_err(fn(_) => EnvError.Unreadable(path: path))?
    var lines: List[Line] = []
    for (i, raw) in split_lines(text).enumerate() {
        let trimmed = raw.trim()
        if trimmed.is_empty() || trimmed.starts_with("#") {
            lines.push(Line.Verbatim(text: raw))
        } else {
            match raw.index_of("=") {
                None => return Err(EnvError.Malformed(line: i + 1)),
                Some(pos) => {
                    let key = raw.slice(start: 0, end: pos).trim()
                    if key.is_empty() {
                        return Err(EnvError.Malformed(line: i + 1))
                    }
                    let value = raw.slice(start: pos + 1, end: raw.len())
                    lines.push(Line.Entry(key: key, value: value, raw: raw))
                },
            }
        }
    }

    var added: List[String] = []
    var changed: List[String] = []
    var removed: List[String] = []
    for (key, change) in updates {
        match change {
            Some(new_value) => {
                var found = -1
                for (i, line) in lines.enumerate() {
                    if found < 0 && has_key(line, key) {
                        found = i
                    }
                }
                if found >= 0 {
                    let old_value = match lines[found] {
                        Line.Entry(value: v, ..) => v,
                        Line.Verbatim(..) => "",
                    }
                    if old_value != new_value {
                        lines[found] = Line.Entry(key: key, value: new_value, raw: "${key}=${new_value}")
                        changed.push(key)
                    }
                } else {
                    lines.push(Line.Entry(key: key, value: new_value, raw: "${key}=${new_value}"))
                    added.push(key)
                }
            },
            None => {
                let before = lines.len()
                lines = lines.filter(fn(l) => !has_key(l, key))
                if lines.len() < before {
                    removed.push(key)
                }
            },
        }
    }

    let out = lines.map(fn(l) => line_text(l) + "\n").join("")
    fs.write_text(path: path, text: out).map_err(fn(_) => EnvError.Unwritable(path: path))?
    Ok(Changes { added, changed, removed })
}
```
