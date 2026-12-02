```glass path=src/main.gls
use std.io

/// Counts the lines, words and characters of `input`, as selected by the flags in `args`.
pub fn run(args: List[String], input: String) -> Result[String, String] uses io {
    var lines_on = false
    var words_on = false
    var chars_on = false
    for arg in args {
        match arg {
            "--lines" => lines_on = true,
            "--words" => words_on = true,
            "--chars" => chars_on = true,
            _ => return Err("unknown argument `${arg}`"),
        }
    }
    let all = !lines_on && !words_on && !chars_on
    var parts: List[String] = []
    if all || lines_on {
        let n = input.chars().filter(fn(c) => c == '\n').len()
        parts.push("${n}")
    }
    if all || words_on {
        let n = input.split_whitespace().len()
        parts.push("${n}")
    }
    if all || chars_on {
        let n = input.len()
        parts.push("${n}")
    }
    Ok(parts.join(" "))
}

fn main(args: List[String]) -> Result[(), String] uses io {
    let input = io.read_all()
    let out = run(args, input)?
    print(out)
    Ok(())
}
```
