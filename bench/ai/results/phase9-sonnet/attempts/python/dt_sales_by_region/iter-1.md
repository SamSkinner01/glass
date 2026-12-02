```python path=solution.py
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
    totals: dict[str, int] = {}
    counts: dict[str, int] = {}
    for s in sales:
        totals[s.region] = totals.get(s.region, 0) + s.cents
        counts[s.region] = counts.get(s.region, 0) + 1
    result = [RegionTotal(region=r, total_cents=t, sales=counts[r]) for r, t in totals.items()]
    result.sort(key=lambda x: (-x.total_cents, x.region))
    return result
```
