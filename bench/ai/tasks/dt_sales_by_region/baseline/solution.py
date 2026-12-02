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
    cents: dict[str, int] = {}
    counts: dict[str, int] = {}
    for s in sales:
        cents[s.region] = cents.get(s.region, 0) + s.cents
        counts[s.region] = counts.get(s.region, 0) + 1
    totals = [RegionTotal(region=r, total_cents=c, sales=counts[r]) for r, c in cents.items()]
    return sorted(totals, key=lambda t: (-t.total_cents, t.region))
