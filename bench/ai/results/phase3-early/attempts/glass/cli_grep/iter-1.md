```glass path=src/main.gls
use std.io
use std.regex

/// Selects the lines of `input` that match the pattern given in `args`, and formats them.
pub fn run(args: List[String], input: String) -> Result[String, String] uses io {
    var ignore_case = false
    var invert = false
    var count = false
    var numbered = false
    var patterns: List[String] = []
    for a in args {
        if a.starts_with("-") {
            match a {
                "--ignore-case" => ignore_case = true,
                "--invert-match" => invert = true,
                "--count" => count = true,
                "--line-number" => numbered = true,
                _ => return Err("unknown flag: ${a}"),
            }
        } else {
            patterns.push(a)
        }
    }
    if patterns.len() != 1 {
        return Err("expected exactly one pattern, got ${patterns.len()}")
    }
    let pat = if ignore_case { "(?i)" + patterns[0] } else { patterns[0] }
    let re = regex.new(pat).map_err(fn(e) => "${e}")?
    var lines = input.split("\n")
    if lines.last() == Some("") {
        let _ = lines.pop()
    }
    var out: List[String] = []
    for (i, line) in lines.enumerate() {
        let m = re.is_match(line)
        if m != invert {
            if numbered {
                out.push("${i + 1}:${line}")
            } else {
                out.push(line)
            }
        }
    }
    if count {
        return Ok("${out.len()}")
    }
    Ok(out.join("\n"))
}

fn main(args: List[String]) -> Result[(), String] uses io {
    let text = io.read_all()
    let out = run(args, text)?
    print(out)
    Ok(())
}
```
