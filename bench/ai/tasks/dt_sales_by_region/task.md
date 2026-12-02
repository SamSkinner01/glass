# Sales totals by region

Write the Glass module `src/solution.gls`. It groups a list of sales by region and reports each region's total and number of sales.

## What to implement

```glass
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
pub fn totals_by_region(sales: List[Sale]) -> List[RegionTotal]
```

## Rules

- There is one `RegionTotal` for every distinct `region` that appears in `sales` (compared exactly; the empty string is a region like any other).
- `total_cents` is the sum of the `cents` of that region's sales, refunds included, so it can be zero or negative.
- `sales` is the number of that region's entries, refunds included.
- Order: `total_cents` from highest to lowest; regions with equal totals by `region` in ascending order (plain string comparison).
- An empty list gives an empty result. `product` doesn't affect the result.
- Amounts in the tests stay between -10^9 and 10^9.

No capabilities are needed: the function is pure.
