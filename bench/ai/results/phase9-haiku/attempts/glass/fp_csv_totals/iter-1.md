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

/// The amount as an optional sign and one or more ASCII digits.
fn parse_amount(text: String) -> Option[Int] {
    var digits = text
    if text.starts_with("+") || text.starts_with("-") {
        digits = text.slice(start: 1, end: text.len())
    }
    if digits.is_empty() || !digits.chars().all(fn(c) => c.is_digit()) {
        return None
    }
    text.parse_int()
}

/// Totals per category, in the order the categories first appear in the file.
pub fn category_totals(path: String) -> Result[List[CategoryTotal], ReportError] uses fs {
    let text = fs.read_text(path).map_err(fn(_) => ReportError.Missing(path: path))?
    let lines = text.lines()
    if lines.is_empty() || lines[0] != "date,category,amount_cents" {
        return Err(ReportError.BadHeader)
    }
    var result: List[CategoryTotal] = []
    var index: Map[String, Int] = [:]
    for (i, line) in lines.enumerate() {
        if i == 0 {
            continue
        }
        if line.trim().is_empty() {
            continue
        }
        let fields = line.split(",")
        if fields.len() != 3 {
            return Err(ReportError.BadRow(line: i + 1))
        }
        let amount = match parse_amount(fields[2]) {
            Some(a) => a,
            None => return Err(ReportError.BadRow(line: i + 1)),
        }
        let category = fields[1]
        match index.get(category) {
            Some(pos) => {
                result[pos].total_cents += amount
                result[pos].rows += 1
            },
            None => {
                index[category] = result.len()
                result.push(CategoryTotal { category: category, total_cents: amount, rows: 1 })
            },
        }
    }
    Ok(result)
}
```
