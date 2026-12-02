from dataclasses import dataclass

from clean import Sale
from regions import display_region, region_key


@dataclass(frozen=True)
class Group:
    """The figures for one region, or for all of them."""
    region: str
    orders: int
    units: int
    total_cents: int
    average_cents: int


def summarize(sales: list[Sale]) -> list[Group]:
    """One group per region key, in order of first appearance, named by `display_region`."""
    by_key: dict[str, list[Sale]] = {}
    for sale in sales:
        by_key.setdefault(region_key(sale.region), []).append(sale)
    return [_figures(display_region(key), group) for key, group in by_key.items()]


def overall(sales: list[Sale]) -> Group:
    """The figures for all the sales together, under the name "All regions"."""
    return _figures("All regions", sales)


def average_cents(total: int, count: int) -> int:
    """`total / count` rounded to the nearest whole number, halves rounded up, for `total` >= 0.
    0 when `count` is 0."""
    if count == 0:
        return 0
    return (2 * total + count) // (2 * count)


def _figures(region: str, sales: list[Sale]) -> Group:
    total = sum(s.cents for s in sales)
    return Group(
        region=region,
        orders=len(sales),
        units=sum(s.units for s in sales),
        total_cents=total,
        average_cents=average_cents(total, len(sales)),
    )
