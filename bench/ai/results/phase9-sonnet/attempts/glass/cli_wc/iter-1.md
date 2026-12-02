```glass path=src/main.gls
use std.io

/// Counts the lines, words and characters of `input`, as selected by the flags in `args`.
pub fn run(args: List[String], input: String) -> Result[String, String] uses io {
    var want_lines = false
    var want_words = false
    var want_chars = false
    for a in args {
        if a == "--lines" {
            want_lines = true
        } else if a == "--words" {
            want_words = true
        } else if a == "--chars" {
            want_chars = true
        } else {
            return Err("unknown argument `${a}`")
        }
    }
    let all = !want_lines && !want_words && !want_chars
    var parts: List[String] = []
    let chars = input.chars()
    if all || want_lines {
        let n = chars.filter(fn(c) => c == '\n').len()
        parts.push("${n}")
    }
    if all || want_words {
        parts.push("${input.split_whitespace().len()}")
    }
    if all || want_chars {
        parts.push("${chars.len()}")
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
