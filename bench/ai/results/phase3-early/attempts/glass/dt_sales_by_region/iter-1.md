```glass path=src/solution.gls
/// One sale. Refunds have negative `cents`.
pub struct Sale {
    region: String,
    product: String,
    cents: Int,
}

/// The sum and number of a region's sales.
pub struct RegionTotal {
    region: String,
    total_cents: Int,
    sales: Int,
}

/// One entry per region, highest total first; equal totals by region name ascending.
pub fn totals_by_region(sales: List[Sale]) -> List[RegionTotal] {
    var totals: Map[String, Int] = [:]
    var counts: Map[String, Int] = [:]
    for s in sales {
        totals.update(key: s.region, default: 0, fn(n) => n + s.cents)
        counts.update(key: s.region, default: 0, fn(n) => n + 1)
    }
    var rows: List[RegionTotal] = []
    for e in totals.entries() {
        rows.push(RegionTotal { region: e.key, total_cents: e.value, sales: counts[e.key] })
    }
    rows.sorted_by(fn(r) => (-r.total_cents, r.region))
}
```
