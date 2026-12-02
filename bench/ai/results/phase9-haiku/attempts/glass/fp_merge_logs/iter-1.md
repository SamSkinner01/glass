```glass path=src/solution.gls
use std.fs

/// Why the logs couldn't be merged.
pub enum LogError {
    Unreadable(path: String),
    BadLine(path: String, line: Int),
    Unwritable(path: String),
}

/// A valid log line with its timestamp.
struct LogLine {
    stamp: String,
    text: String,
}

/// The 20-character timestamp shape YYYY-MM-DDTHH:MM:SSZ; `d` marks a digit.
fn is_valid_stamp(cs: List[Char]) -> Bool {
    let shape = "dddd-dd-ddTdd:dd:ddZ".chars()
    for i in 0..20 {
        let want = shape[i]
        if want == 'd' {
            if !cs[i].is_digit() {
                return false
            }
        } else if cs[i] != want {
            return false
        }
    }
    true
}

fn is_valid(line: String) -> Bool {
    let cs = line.chars()
    if cs.len() < 21 || cs[20] != ' ' {
        return false
    }
    if !is_valid_stamp(cs.slice(start: 0, end: 20)) {
        return false
    }
    let rest = line.slice(start: 21, end: cs.len())
    ["DEBUG", "INFO", "WARN", "ERROR"].any(fn(lv) => rest == lv || rest.starts_with("${lv} "))
}

/// Merges the log files `inputs` into the file `output`, oldest line first,
/// and returns the number of lines written.
pub fn merge_logs(inputs: List[String], output: String) -> Result[Int, LogError] uses fs {
    var found: List[LogLine] = []
    for path in inputs {
        let text = fs.read_text(path).map_err(fn(_) => LogError.Unreadable(path: path))?
        for (i, line) in text.lines().enumerate() {
            if line.trim().is_empty() {
                continue
            }
            if !is_valid(line) {
                return Err(LogError.BadLine(path: path, line: i + 1))
            }
            found.push(LogLine { stamp: line.slice(start: 0, end: 20), text: line })
        }
    }
    let sorted = found.sorted_by(fn(l) => l.stamp)
    let content = sorted.map(fn(l) => l.text + "\n").join("")
    fs.write_text(path: output, text: content).map_err(fn(_) => LogError.Unwritable(path: output))?
    Ok(sorted.len())
}
```
