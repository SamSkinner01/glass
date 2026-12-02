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
        totals[s.region] = totals.get(s.region).unwrap_or(0) + s.cents
        counts[s.region] = counts.get(s.region).unwrap_or(0) + 1
    }
    var result: List[RegionTotal] = []
    for region in totals.keys() {
        result.push(RegionTotal { region: region, total_cents: totals[region], sales: counts[region] })
    }
    result.sorted_by(fn(r) => (-r.total_cents, r.region))
}
```
