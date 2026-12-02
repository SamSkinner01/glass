from dataclasses import dataclass

from audit_log import Adjusted, AuditEntry, Discarded, Moved, Received, Shipped, entry_sku
from products import Catalog
from stock import Lot, Stock


def stock_report(stock: Stock, catalog: Catalog) -> list[str]:
    """The stock report. For each SKU held anywhere, sorted, a line "A-100 Paracetamol 500mg: 45"
    (SKU, catalog name, total). Under it, for each lot of the SKU, by expiry date, then lot id,
    a line "  lot L1, expires 2026-05-01: 30" (two spaces; the lot's total over every
    location), then a line "    MAIN: 20" (four spaces) for each location holding that lot,
    sorted."""
    lines = []
    for sku in stock.skus():
        lines.append(f"{sku} {catalog.name_of(sku)}: {stock.total(sku)}")
        by_lot: dict[str, list[tuple[str, Lot]]] = {}
        for location in stock.locations(sku):
            for lot in stock.lots(sku, location):
                by_lot.setdefault(lot.id, []).append((location, lot))
        for group in sorted(by_lot.values(), key=lambda g: (g[0][1].expiry.key(), g[0][1].id)):
            first = group[0][1]
            qty = sum(lot.qty for _, lot in group)
            lines.append(f"  lot {first.id}, expires {first.expiry.iso()}: {qty}")
            for location, lot in group:
                lines.append(f"    {location}: {lot.qty}")
    return lines


def reorder_report(stock: Stock, catalog: Catalog) -> list[str]:
    """The products, in catalog order, whose total stock is below their reorder level:
    "A-100 Paracetamol 500mg: 5 on hand, reorder level 20"."""
    lines = []
    for product in catalog.products.values():
        total = stock.total(product.sku)
        if total < product.reorder_level:
            lines.append(f"{product.sku} {product.name}: {total} on hand, reorder level {product.reorder_level}")
    return lines


def activity_report(entries: list[AuditEntry]) -> list[str]:
    """What happened to each SKU over a run of audit entries, SKUs in the order they first
    appear: "A-100: received 50, shipped 20, adjusted -3, moved 10, discarded 5". Each number is the sum
    over that kind of entry (adjusted is the sum of the deltas, so it may be negative)."""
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
        f"{sku}: received {a.received}, shipped {a.shipped}, adjusted {a.adjusted}, moved {a.moved}, "
        f"discarded {a.discarded}"
        for sku, a in totals.items()
    ]


@dataclass
class _Activity:
    received: int = 0
    shipped: int = 0
    adjusted: int = 0
    moved: int = 0
    discarded: int = 0
