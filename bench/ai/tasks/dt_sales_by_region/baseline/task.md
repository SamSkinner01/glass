# Sales totals by region

Write the Python module `solution.py`. It groups a list of sales by region and reports each region's total and number of sales.

## What to implement

```python
from dataclasses import dataclass


@dataclass(frozen=True)
class Sale:
    """One sale. Refunds have negative `cents`."""
    region: str
    product: str
    cents: int


@dataclass(frozen=True)
class RegionTotal:
    """The sum and number of a region's sales."""
    region: str
    total_cents: int
    sales: int


def totals_by_region(sales: list[Sale]) -> list[RegionTotal]:
    """One entry per region, highest total first; equal totals by region name ascending."""
```

Include `Sale` and `RegionTotal` exactly as shown.

## Rules

- There is one `RegionTotal` for every distinct `region` that appears in `sales` (compared exactly; the empty string is a region like any other).
- `total_cents` is the sum of the `cents` of that region's sales, refunds included, so it can be zero or negative.
- `sales` is the number of that region's entries, refunds included.
- Order: `total_cents` from highest to lowest; regions with equal totals by `region` in ascending order (plain string comparison).
- An empty list gives an empty result. `product` doesn't affect the result.
- Amounts in the tests stay between -10^9 and 10^9.
