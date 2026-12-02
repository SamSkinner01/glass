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
    (0..n).to_list().map(fn(_) => 0)
}

/// One line per date, oldest first, then a "TOTAL" line.
pub fn pivot(rows: List[Row], categories: List[String]) -> List[PivotRow] {
    let width = categories.len() + 1
    let dates = rows.map(fn(r) => r.date).unique().sorted()
    var by_date: Map[String, List[Int]] = [:]
    for d in dates {
        by_date[d] = zeros(width)
    }
    var totals = zeros(width)
    for r in rows {
        let col = categories.index_of(r.category).unwrap_or(categories.len())
        by_date[r.date][col] += r.cents
        totals[col] += r.cents
    }
    var out: List[PivotRow] = []
    for d in dates {
        let amounts = by_date[d]
        out.push(PivotRow { label: d, amounts, total: amounts.sum() })
    }
    out.push(PivotRow { label: "TOTAL", amounts: totals, total: totals.sum() })
    out
}

/// Formats cents as dollars: 1234 is "12.34", -5 is "-0.05".
pub fn dollars(cents: Int) -> String {
    let sign = if cents < 0 { "-" } else { "" }
    let a = cents.abs()
    let rest = "${a % 100}".pad_left(2, fill: '0')
    "${sign}${a / 100}.${rest}"
}

/// The table as CSV text, amounts in dollars.
pub fn to_csv(table: List[PivotRow], categories: List[String]) -> String {
    let header = (["date"] + categories + ["other", "total"]).join(",")
    let body = table.map(fn(r) => {
        let cells = [r.label] + r.amounts.map(fn(a) => dollars(a)) + [dollars(r.total)]
        cells.join(",")
    })
    ([header] + body).join("\n")
}
```
