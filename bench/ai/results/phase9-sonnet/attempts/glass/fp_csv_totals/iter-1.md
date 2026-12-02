```glass path=src/solution.gls
use std.fs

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
pub fn category_totals(path: String) -> Result[List[CategoryTotal], ReportError] uses fs {
    let text = fs.read_text(path).map_err(fn(_) => ReportError.Missing(path: path))?
    let lines = text.lines()
    if lines.is_empty() || lines[0] != "date,category,amount_cents" {
        return Err(ReportError.BadHeader)
    }
    var totals: Map[String, CategoryTotal] = [:]
    for (idx, line) in lines.enumerate() {
        if idx == 0 {
            continue
        }
        if line.trim().is_empty() {
            continue
        }
        let fields = line.split(",")
        if fields.len() != 3 {
            return Err(ReportError.BadRow(line: idx + 1))
        }
        match fields[2].parse_int() {
            None => return Err(ReportError.BadRow(line: idx + 1)),
            Some(amount) => {
                let cat = fields[1]
                if totals.contains_key(cat) {
                    totals[cat].total_cents += amount
                    totals[cat].rows += 1
                } else {
                    totals[cat] = CategoryTotal { category: cat, total_cents: amount, rows: 1 }
                }
            },
        }
    }
    Ok(totals.values())
}
```
