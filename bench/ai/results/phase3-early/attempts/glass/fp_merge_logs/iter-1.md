```glass path=src/solution.gls
use std.fs

/// Why the logs couldn't be merged.
pub enum LogError {
    Unreadable(path: String),
    BadLine(path: String, line: Int),
    Unwritable(path: String),
}

fn is_ts_char(c: Char, i: Int) -> Bool {
    if i == 4 || i == 7 {
        c == '-'
    } else if i == 10 {
        c == 'T'
    } else if i == 13 || i == 16 {
        c == ':'
    } else if i == 19 {
        c == 'Z'
    } else {
        c.is_digit()
    }
}

fn valid_line(line: String) -> Bool {
    let cs = line.chars()
    if cs.len() < 25 {
        return false
    }
    for i in 0..20 {
        if !is_ts_char(cs[i], i) {
            return false
        }
    }
    if cs[20] != ' ' {
        return false
    }
    let rest = line.slice(start: 21, end: cs.len())
    ["DEBUG", "INFO", "WARN", "ERROR"].any(fn(level) => rest == level || rest.starts_with(level + " "))
}

/// Merges the log files `inputs` into the file `output`, oldest line first,
/// and returns the number of lines written.
pub fn merge_logs(inputs: List[String], output: String) -> Result[Int, LogError] uses fs {
    var entries: List[(String, String)] = []
    for path in inputs {
        let text = fs.read_text(path).map_err(fn(_) => LogError.Unreadable(path: path))?
        for (idx, line) in text.lines().enumerate() {
            if line.trim().is_empty() {
                continue
            }
            if !valid_line(line) {
                return Err(LogError.BadLine(path: path, line: idx + 1))
            }
            entries.push((line.slice(start: 0, end: 20), line))
        }
    }
    let ordered = entries.sorted_by(fn(e) => e.0)
    let out = ordered.map(fn(e) => e.1 + "\n").join("")
    fs.write_text(path: output, text: out).map_err(fn(_) => LogError.Unwritable(path: output))?
    Ok(ordered.len())
}
```
