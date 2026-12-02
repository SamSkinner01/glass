# Category totals from a CSV file

Write the Glass module `src/solution.gls`. It reads a CSV file of expenses and totals the amounts per category.

## What to implement

```glass
/// The total of one category.
pub struct CategoryTotal {
    category: String,
    total_cents: Int,
    rows: Int,
}

/// Why the totals couldn't be computed.
pub enum ReportError {
    Missing(path: String),
    BadHeader,
    BadRow(line: Int),
}

/// Totals per category, in the order the categories first appear in the file.
pub fn category_totals(path: String) -> Result[List[CategoryTotal], ReportError] uses fs
```

## The file

```
date,category,amount_cents
2026-01-03,food,1250
2026-01-04,rent,90000
2026-01-04,food,-250
```

- Lines are separated by `\n`. A `\r` at the end of a line is ignored, so files with `\r\n` line endings work the same way. A final newline at the end of the file is optional.
- The first line must be exactly `date,category,amount_cents`.
- Every other line is either **blank** (empty or only whitespace), which is skipped, or a **row**: exactly three fields separated by commas. Fields are not quoted and not trimmed.
- The third field is the amount in cents: an optional `+` or `-` followed by one or more ASCII digits, with nothing else (no spaces, no decimal point, no underscores). Negative amounts are refunds and count like any other amount.
- Categories are compared exactly (case-sensitive). The `date` field is not checked.

## Result

- One `CategoryTotal` per category, in the order each category first appears. `total_cents` is the sum of its amounts and `rows` is how many rows it has.
- A file with only the header (and maybe blank lines) gives `Ok([])`.

## Errors

- `Missing(path)`: the file can't be read (for example, it doesn't exist). `path` is the argument as given.
- `BadHeader`: the file is empty or its first line isn't exactly the header.
- `BadRow(line)`: the first row that doesn't have exactly three fields or whose amount isn't an integer as described above. `line` is the 1-based line number in the file, counting the header and blank lines (the header is line 1).

## Capabilities

The function uses `fs`. The tests write their CSV files in a scratch directory and pass relative paths.
