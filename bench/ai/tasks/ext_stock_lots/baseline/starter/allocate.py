from dataclasses import dataclass

from stock import Stock, StockError


@dataclass(frozen=True)
class Pick:
    """One part of a shipment: how much to take from one location."""
    location: str
    qty: int


def allocate(stock: Stock, sku: str, qty: int) -> list[Pick]:
    """Plans where to take `qty` of `sku` from: the locations in alphabetical order, as much as
    each one holds, until `qty` is covered. Raises StockError("not_enough"), naming the total
    held, when the warehouse holds less than `qty`. Doesn't change `stock`."""
    total = stock.total(sku)
    if total < qty:
        raise StockError("not_enough", sku, have=total, want=qty)
    picks = []
    left = qty
    for location in stock.locations(sku):
        if left == 0:
            break
        take = min(stock.on_hand(sku, location), left)
        picks.append(Pick(location=location, qty=take))
        left -= take
    return picks
