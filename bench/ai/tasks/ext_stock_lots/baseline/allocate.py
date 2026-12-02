from dataclasses import dataclass

from dates import Date
from stock import Lot, Stock, StockError


@dataclass(frozen=True)
class Pick:
    """One part of a shipment or transfer: how much to take from one lot at one location."""
    location: str
    lot: str
    qty: int


def allocate(stock: Stock, sku: str, qty: int, today: Date) -> list[Pick]:
    """Plans where to ship `qty` of `sku` from on `today`, first expired, first out: the lots
    at every location that haven't expired on `today` (expiry not before `today`), by expiry
    date, then lot id, then location, as much as each one holds, until `qty` is covered.
    Raises StockError("not_enough"), naming the total held (expired lots included), when the
    warehouse holds less than `qty`, and StockError("expired"), naming the unexpired total,
    when it holds enough but not enough unexpired. Doesn't change `stock`."""
    total = stock.total(sku)
    if total < qty:
        raise StockError("not_enough", sku, have=total, want=qty)
    usable = []
    for location in stock.locations(sku):
        for lot in stock.lots(sku, location):
            if not lot.expiry.is_before(today):
                usable.append((location, lot))
    usable_total = sum(lot.qty for _, lot in usable)
    if usable_total < qty:
        raise StockError("expired", sku, have=usable_total, want=qty)
    usable.sort(key=lambda p: (p[1].expiry.key(), p[1].id, p[0]))
    return _take_in_order(usable, qty)


def allocate_at(stock: Stock, sku: str, location: str, qty: int) -> list[Pick]:
    """Plans taking `qty` of `sku` out of `location`: its lots by expiry date, then lot id,
    expired ones included. Raises StockError("not_enough"), naming the quantity there, when the
    location holds less than `qty`."""
    have = stock.on_hand(sku, location)
    if have < qty:
        raise StockError("not_enough", sku, have=have, want=qty)
    return _take_in_order([(location, lot) for lot in stock.lots(sku, location)], qty)


def _take_in_order(lots: list[tuple[str, Lot]], qty: int) -> list[Pick]:
    picks = []
    left = qty
    for location, lot in lots:
        if left == 0:
            break
        take = min(lot.qty, left)
        picks.append(Pick(location=location, lot=lot.id, qty=take))
        left -= take
    return picks
