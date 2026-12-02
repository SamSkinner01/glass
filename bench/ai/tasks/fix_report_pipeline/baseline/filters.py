from enum import Enum

from clean import Sale
from regions import region_key
from stats import Group


class SortBy(Enum):
    """How to order the groups in the report."""
    TOTAL = "total"
    ORDERS = "orders"
    AVERAGE = "average"
    REGION = "region"


def only_regions(sales: list[Sale], wanted: list[str]) -> list[Sale]:
    """The sales whose region is one of `wanted`, whatever their case and spacing; every sale
    when `wanted` is empty. Order is kept."""
    if not wanted:
        return list(sales)
    keys = {region_key(w) for w in wanted}
    return [s for s in sales if region_key(s.region) in keys]


def sort_groups(groups: list[Group], by: SortBy) -> list[Group]:
    """The groups in report order: largest first for TOTAL, ORDERS and AVERAGE, with ties in
    alphabetical order of region; alphabetical order of region for REGION."""
    match by:
        case SortBy.TOTAL:
            return sorted(groups, key=lambda g: (-g.total_cents, g.region))
        case SortBy.ORDERS:
            return sorted(groups, key=lambda g: (-g.orders, g.region))
        case SortBy.AVERAGE:
            return sorted(groups, key=lambda g: (-g.average_cents, g.region))
        case SortBy.REGION:
            return sorted(groups, key=lambda g: g.region)
    raise ValueError(f"not a sort order: {by!r}")


def sort_by(name: str) -> SortBy | None:
    """The sort order named on the command line: "total", "orders", "average" or "region"."""
    for option in SortBy:
        if option.value == name:
            return option
    return None
