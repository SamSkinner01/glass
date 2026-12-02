```glass path=src/csv_reader.gls
/// One non-blank line of CSV text: its line number, counting every line from 1, and its fields.
pub struct Record {
    line: Int,
    fields: List[String],
}

/// Why CSV text couldn't be read: the line number and "unclosed quote" or
/// "text after closing quote".
pub struct CsvError {
    line: Int,
    reason: String,
}

/// Splits CSV text into records, one for each line that isn't empty or only whitespace.
pub fn parse_csv(text: String) -> Result[List[Record], CsvError] {
    var records: List[Record] = []
    for (i, line) in text.lines().enumerate() {
        if line.trim().is_empty() {
            continue
        }
        let fields = parse_line(line)
            .map_err(fn(reason) => CsvError { line: i + 1, reason: reason })?
        records.push(Record { line: i + 1, fields: fields })
    }
    Ok(records)
}

/// The fields of one line, split at commas. A field whose first character is `"` is quoted: it
/// runs to the next `"` that isn't doubled, and inside it `""` stands for one `"` and commas are
/// ordinary characters. A `"` anywhere else is an ordinary character. Nothing is trimmed.
/// Errors: "unclosed quote", or "text after closing quote" when a quoted field's closing quote
/// isn't followed by a comma or the end of the line.
pub fn parse_line(line: String) -> Result[List[String], String] {
    let chars = line.chars()
    var fields: List[String] = []
    var field = ""
    var quoted = false
    var closed = false
    var at_start = true
    var i = 0
    while i < chars.len() {
        let c = chars[i]
        if quoted {
            if c != '"' {
                field = field + "${c}"
            } else if i + 1 < chars.len() && chars[i + 1] == '"' {
                field = field + "\""
                i += 1
            } else {
                quoted = false
                closed = true
            }
        } else if c == ',' {
            fields.push(field)
            field = ""
            closed = false
            at_start = true
        } else if closed {
            return Err("text after closing quote")
        } else if c == '"' && at_start {
            quoted = true
            at_start = false
        } else {
            field = field + "${c}"
            at_start = false
        }
        i += 1
    }
    if quoted {
        return Err("unclosed quote")
    }
    fields.push(field)
    Ok(fields)
}
```

```glass path=src/filters.gls
use clean.{Sale}
use regions.{region_key}
use stats.{Group}

/// How to order the groups in the report.
pub enum SortBy {
    Total,
    Orders,
    Average,
    Region,
}

/// The sales whose region is one of `wanted`, whatever their case and spacing; every sale
/// when `wanted` is empty. Order is kept.
pub fn only_regions(sales: List[Sale], wanted: List[String]) -> List[Sale] {
    if wanted.is_empty() {
        return sales
    }
    let keys = Set.from(wanted.map(fn(w) => region_key(w)))
    sales.filter(fn(s) => keys.contains(region_key(s.region)))
}

/// The groups in report order: largest first for Total, Orders and Average, with ties in
/// alphabetical order of region; alphabetical order of region for Region.
pub fn sort_groups(groups: List[Group], by: SortBy) -> List[Group] {
    match by {
        SortBy.Total => groups.sorted_by(fn(g) => (-g.total_cents, g.region)),
        SortBy.Orders => groups.sorted_by(fn(g) => (-g.orders, g.region)),
        SortBy.Average => groups.sorted_by(fn(g) => (-g.average_cents, g.region)),
        SortBy.Region => groups.sorted_by(fn(g) => g.region),
    }
}

/// The sort order named on the command line: "total", "orders", "average" or "region".
pub fn sort_by(name: String) -> Option[SortBy] {
    match name {
        "total" => Some(SortBy.Total),
        "orders" => Some(SortBy.Orders),
        "average" => Some(SortBy.Average),
        "region" => Some(SortBy.Region),
        _ => None,
    }
}
```

```glass path=src/pages.gls
/// How many pages `items` items fill at `size` per page. An empty list still has one page.
pub fn page_count(items: Int, size: Int) -> Int
    requires items >= 0, size > 0
{
    if items == 0 {
        return 1
    }
    (items + size - 1) / size
}

/// `items` in pages of `size`, the last one possibly shorter; `[[]]` when `items` is empty.
pub fn paginate[T](items: List[T], size: Int) -> List[List[T]]
    requires size > 0
{
    var pages: List[List[T]] = []
    for p in 0..page_count(items: items.len(), size: size) {
        let start = p * size
        pages.push(items.slice(start: start, end: (start + size).min(items.len())))
    }
    pages
}
```

```glass path=src/stats.gls
use clean.{Sale}
use regions.{display_region, region_key}

/// The figures for one region, or for all of them.
pub struct Group {
    region: String,
    orders: Int,
    units: Int,
    total_cents: Int,
    average_cents: Int,
}

/// One group per region key, in order of first appearance, named by `display_region`.
pub fn summarize(sales: List[Sale]) -> List[Group] {
    sales.group_by(fn(s) => region_key(s.region))
        .entries()
        .map(fn(e) => figures(display_region(e.key), sales: e.value))
}

/// The figures for all the sales together, under the name "All regions".
pub fn overall(sales: List[Sale]) -> Group {
    figures("All regions", sales: sales)
}

/// `total / count` rounded to the nearest whole number, halves rounded up, for `total` >= 0.
/// 0 when `count` is 0.
pub fn average_cents(total: Int, count: Int) -> Int {
    if count == 0 {
        return 0
    }
    (2 * total + count) / (2 * count)
}

fn figures(region: String, sales: List[Sale]) -> Group {
    let total = sales.map(fn(s) => s.cents).sum()
    Group {
        region: region,
        orders: sales.len(),
        units: sales.map(fn(s) => s.units).sum(),
        total_cents: total,
        average_cents: average_cents(total: total, count: sales.len()),
    }
}
```
