```glass path=src/solution.gls
/// One expense: `date` is "YYYY-MM-DD".
pub struct Row {
    date: String,
    category: String,
    cents: Int,
}

/// One line of the pivot table.
pub struct PivotRow {
    label: String,
    amounts: List[Int],
    total: Int,
}

fn zeros(n: Int) -> List[Int] {
    var out: List[Int] = []
    for _ in 0..n {
        out.push(0)
    }
    out
}

/// The column of `category`; the last column (categories.len()) is "other".
fn column_of(categories: List[String], category: String) -> Int {
    match categories.index_of(category) {
        Some(i) => i,
        None => categories.len(),
    }
}

fn pivot_line(label: String, amounts: List[Int]) -> PivotRow {
    PivotRow { label: label, amounts: amounts, total: amounts.sum() }
}

/// One line per date, oldest first, then a "TOTAL" line.
pub fn pivot(rows: List[Row], categories: List[String]) -> List[PivotRow] {
    let ncols = categories.len() + 1
    let dates = rows.map(fn(r) => r.date).unique().sorted()
    var out: List[PivotRow] = []
    for d in dates {
        var amounts = zeros(n: ncols)
        for r in rows {
            if r.date == d {
                let c = column_of(categories: categories, category: r.category)
                amounts[c] += r.cents
            }
        }
        out.push(pivot_line(label: d, amounts: amounts))
    }
    var sums = zeros(n: ncols)
    for r in rows {
        let c = column_of(categories: categories, category: r.category)
        sums[c] += r.cents
    }
    out.push(pivot_line(label: "TOTAL", amounts: sums))
    out
}

/// Formats cents as dollars: 1234 is "12.34", -5 is "-0.05".
pub fn dollars(cents: Int) -> String {
    let sign = if cents < 0 { "-" } else { "" }
    let size = cents.abs()
    let whole = size / 100
    let rest = "${size % 100}".pad_left(2, fill: '0')
    "${sign}${whole}.${rest}"
}

/// The table as CSV text, amounts in dollars.
pub fn to_csv(table: List[PivotRow], categories: List[String]) -> String {
    var lines: List[String] = []
    let header = ["date"] + categories + ["other", "total"]
    lines.push(header.join(","))
    for row in table {
        var cells: List[String] = [row.label]
        for a in row.amounts {
            cells.push(dollars(cents: a))
        }
        cells.push(dollars(cents: row.total))
        lines.push(cells.join(","))
    }
    lines.join("\n")
}
```
