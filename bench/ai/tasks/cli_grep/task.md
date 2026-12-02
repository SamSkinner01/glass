# A grep-like tool

Write the Glass module `src/main.gls`: a small `grep`-like command-line tool that filters standard input with a regular expression. Its logic lives in `run`, which the hidden tests call directly, and `main` connects it to the command line.

## What to implement

```glass
/// Selects the lines of `input` that match the pattern given in `args`, and formats them.
pub fn run(args: List[String], input: String) -> Result[String, String] uses io

fn main(args: List[String]) -> Result[(), String] uses io
```

`main` reads all of standard input (`io.read_all()`), calls `run` with its arguments, and prints the output (one `print`). If `run` returns an error, `main` returns it.

## Arguments

- Every argument that starts with `-` is a flag; it must be one of `--ignore-case`, `--invert-match`, `--count` and `--line-number`. Any other flag (`--colour`, `-i`, ...) is an error.
- Every other argument is the PATTERN. There must be exactly one; none or more than one is an error. The pattern may be the empty string, which matches every line.
- Flags and the pattern may come in any order (`error --line-number` works). The tests never repeat a flag.
- Errors are returned as `Err` with a message of your choice.

## Behavior

- The pattern uses `std.regex` (RE2) syntax. A pattern that doesn't compile is an error. With `--ignore-case`, match case-insensitively by putting `(?i)` in front of the pattern.
- The input's **lines** are the pieces of `input` split on `\n`, except that the empty piece after a final `\n` is not a line. So `"a\nb\n"` and `"a\nb"` both have 2 lines, `"a\n\nb"` has 3, and `""` has none. Nothing else is stripped.
- A line is selected when the pattern matches **anywhere** in it (a search, not a full match). With `--invert-match`, the lines that don't match are selected instead.
- The output is the selected lines joined with `\n`, with no trailing newline; with `--line-number`, each one is written `N:line`, where N is its 1-based line number in the input. If no line is selected, the output is `""`.
- With `--count`, the output is only the number of selected lines, such as `"3"` (and `--line-number` has no effect).

No capabilities are needed beyond `io`.
