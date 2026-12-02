```glass path=src/main.gls
use std.io
use std.regex

/// Selects the lines of `input` that match the pattern given in `args`, and formats them.
pub fn run(args: List[String], input: String) -> Result[String, String] uses io {
    var ignore_case = false
    var invert = false
    var count = false
    var numbered = false
    var pattern: Option[String] = None
    for arg in args {
        if arg.starts_with("-") {
            match arg {
                "--ignore-case" => ignore_case = true,
                "--invert-match" => invert = true,
                "--count" => count = true,
                "--line-number" => numbered = true,
                _ => return Err("unknown flag `${arg}`"),
            }
        } else {
            match pattern {
                None => pattern = Some(arg),
                Some(_) => return Err("more than one pattern given"),
            }
        }
    }
    let pat = match pattern {
        Some(p) => p,
        None => return Err("usage: grep [--ignore-case] [--invert-match] [--count] [--line-number] PATTERN"),
    }
    let source = if ignore_case { "(?i)${pat}" } else { pat }
    let re = regex.new(source).map_err(fn(e) => "${e}")?

    var lines: List[String] = []
    if !input.is_empty() {
        lines = input.split("\n")
        if input.ends_with("\n") {
            lines = lines.take(lines.len() - 1)
        }
    }

    var out: List[String] = []
    var selected = 0
    for (i, line) in lines.enumerate() {
        if re.is_match(line) != invert {
            selected += 1
            if numbered {
                out.push("${i + 1}:${line}")
            } else {
                out.push(line)
            }
        }
    }
    if count {
        return Ok("${selected}")
    }
    Ok(out.join("\n"))
}

fn main(args: List[String]) -> Result[(), String] uses io {
    let input = io.read_all()
    let output = run(args, input)?
    print(output)
    Ok(())
}
```
