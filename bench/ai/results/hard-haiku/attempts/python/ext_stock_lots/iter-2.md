The `dataclass` decorator used by `_Activity` in `reports.py` was never imported, so the module failed on import. I've added the missing import; nothing else changed.

```python path=reports.py
from dataclasses import dataclass

from audit_log import Adjusted, AuditEntry, Discarded, Moved, Received, Shipped, entry_sku
from dates import Date
from products import Catalog
from stock import Stock


def stock_report(stock: Stock, catalog: Catalog) -> list[str]:
    """The stock report. For each SKU held anywhere, sorted, a line "A-100 Paracetamol 500mg: 45"
    (SKU, catalog name, total). Under it, for each lot of the SKU in expiry order, a line
    "  lot L1, expires 2026-05-01: 30" (the lot's total over every location), then a line
    "    MAIN: 20" (four spaces) for each location holding that lot, sorted by location."""
    lines = []
    for sku in stock.skus():
        lines.append(f"{sku} {catalog.name_of(sku)}: {stock.total(sku)}")
        lots: dict[str, tuple[Date, dict[str, int]]] = {}
        for location in stock.locations(sku):
            for lot in stock.lots(sku, location):
                _, at = lots.setdefault(lot.id, (lot.expiry, {}))
                at[location] = lot.qty
        ordered = sorted(lots.items(), key=lambda item: (item[1][0].key(), item[0]))
        for lot_id, (expiry, at) in ordered:
            lines.append(f"  lot {lot_id}, expires {expiry.iso()}: {sum(at.values())}")
            for location in sorted(at):
                lines.append(f"    {location}: {at[location]}")
    return lines


def reorder_report(stock: Stock, catalog: Catalog) -> list[str]:
    """The products, in catalog order, whose total stock (expired lots included) is below their
    reorder level: "A-100 Paracetamol 500mg: 5 on hand, reorder level 20"."""
    lines = []
    for product in catalog.products.values():
        total = stock.total(product.sku)
        if total < product.reorder_level:
            lines.append(f"{product.sku} {product.name}: {total} on hand, reorder level {product.reorder_level}")
    return lines


def activity_report(entries: list[AuditEntry]) -> list[str]:
    """What happened to each SKU over a run of audit entries, SKUs in the order they first
    appear: "A-100: received 50, shipped 20, adjusted -3, moved 10, discarded 5". Each number is the
    sum over that kind of entry (adjusted is the sum of the deltas, so it may be negative)."""
    totals: dict[str, _Activity] = {}
    for entry in entries:
        a = totals.setdefault(entry_sku(entry), _Activity())
        match entry:
            case Received(qty=qty):
                a.received += qty
            case Shipped(qty=qty):
                a.shipped += qty
            case Adjusted(delta=delta):
                a.adjusted += delta
            case Moved(qty=qty):
                a.moved += qty
            case Discarded(qty=qty):
                a.discarded += qty
            case _:
                raise TypeError(f"not an audit entry: {entry!r}")
    return [
        f"{sku}: received {a.received}, shipped {a.shipped}, adjusted {a.adjusted}, "
        f"moved {a.moved}, discarded {a.discarded}"
        for sku, a in totals.items()
    ]


@dataclass
class _Activity:
    received: int = 0
    shipped: int = 0
    adjusted: int = 0
    moved: int = 0
    discarded: int = 0
```
