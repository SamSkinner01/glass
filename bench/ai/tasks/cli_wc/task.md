# A word-count tool

Write the Glass module `src/main.gls`: a small `wc`-like command-line tool. Its logic lives in `run`, which the hidden tests call directly, and `main` connects it to the command line.

## What to implement

```glass
/// Counts the lines, words and characters of `input`, as selected by the flags in `args`.
pub fn run(args: List[String], input: String) -> Result[String, String] uses io

fn main(args: List[String]) -> Result[(), String] uses io
```

`main` reads all of standard input (`io.read_all()`), calls `run` with its arguments, and prints the output (one `print`). If `run` returns an error, `main` returns it.

## Rules

- `args` may contain the flags `--lines`, `--words` and `--chars`, in any order. The tests never repeat a flag.
- Any other argument (an unknown flag such as `--bytes` or `-l`, or a positional argument such as a file name) is an error: return `Err` with a message of your choice.
- With no flags, all three counts are printed. Otherwise only the selected ones.
- The output is the selected counts, always in the order lines, words, characters, separated by single spaces, with no trailing newline or padding: `"2 4 24"`.
- **Lines** is the number of `\n` characters in the input (so `"a\nb"` has 1 line, and `""` has 0).
- **Words** is the number of maximal runs of non-whitespace characters (the length of `split_whitespace()`).
- **Characters** is the number of Unicode characters (not bytes), newlines included: `"héllo"` has 5.

You may parse the arguments by hand or with `std.cli`. No capabilities are needed beyond `io`.
