from allocate import allocate, allocate_at
from audit_log import Adjusted, AuditEntry, Discarded, Moved, Received, Shipped
from commands import Adjust, Discard, JournalLine, Receive, Ship, Transfer, sku_of
from products import Catalog
from stock import Lot, Stock, StockError


def apply(stock: Stock, catalog: Catalog, line: JournalLine) -> tuple[Stock, list[AuditEntry]]:
    """Applies one journal line to the stock and returns the new stock with the audit entries
    for the change, in order. `stock` itself is not changed. Raises StockError.

    The command's SKU must be in the catalog ("unknown_product"), checked first. Then:
    - Receive adds the quantity to the lot at the location ("lot_mismatch" when the SKU already
      holds a lot with that id, anywhere, with another expiry date): one Received entry.
    - Ship takes the quantity from the lots `allocate` picks on the line's date: one Shipped
      entry per pick, in pick order.
    - Adjust adds a positive delta to the lot at the location, or takes a negative one away
      ("unknown_lot" when the lot isn't there, "not_enough" when it holds less): one Adjusted
      entry.
    - Transfer takes the quantity from the source's lots by expiry date, then lot id, expired
      ones included ("not_enough" when the source holds less), and adds each part at the target
      under the same lot: one Moved entry per lot, in that order.
    - Discard removes every lot of the SKU at the location that has expired on the line's
      date: one Discarded entry per lot, by expiry date, then lot id.
    """
    date = line.date
    sku = sku_of(line.command)
    if not catalog.has(sku):
        raise StockError("unknown_product", sku)
    out = stock.copy()
    entries: list[AuditEntry] = []
    match line.command:
        case Receive(sku=sku, location=location, qty=qty, lot=lot, expiry=expiry):
            existing = stock.expiry_of(sku, lot)
            if existing is not None and existing != expiry:
                raise StockError("lot_mismatch", sku, lot=lot, expiry=existing)
            out.put(sku, location, Lot(id=lot, expiry=expiry, qty=qty))
            entries.append(Received(date=date, sku=sku, location=location, lot=lot, expiry=expiry, qty=qty))
        case Ship(sku=sku, qty=qty):
            for pick in allocate(stock, sku, qty, date):
                out.take(sku, pick.location, pick.lot, pick.qty)
                entries.append(Shipped(date=date, sku=sku, location=pick.location, lot=pick.lot, qty=pick.qty))
        case Adjust(sku=sku, location=location, lot=lot, delta=delta):
            if delta > 0:
                held = [l for l in stock.lots(sku, location) if l.id == lot]
                if not held:
                    raise StockError("unknown_lot", sku, location=location, lot=lot)
                out.put(sku, location, Lot(id=lot, expiry=held[0].expiry, qty=delta))
            else:
                out.take(sku, location, lot, -delta)
            entries.append(Adjusted(date=date, sku=sku, location=location, lot=lot, delta=delta))
        case Transfer(sku=sku, source=source, target=target, qty=qty):
            for pick in allocate_at(stock, sku, source, qty):
                expiry = stock.expiry_of(sku, pick.lot)
                out.take(sku, source, pick.lot, pick.qty)
                out.put(sku, target, Lot(id=pick.lot, expiry=expiry, qty=pick.qty))
                entries.append(Moved(date=date, sku=sku, source=source, target=target, lot=pick.lot, qty=pick.qty))
        case Discard(sku=sku, location=location):
            for lot in stock.lots(sku, location):
                if lot.expiry.is_before(date):
                    out.take(sku, location, lot.id, lot.qty)
                    entries.append(Discarded(date=date, sku=sku, location=location, lot=lot.id, qty=lot.qty))
        case _:
            raise TypeError(f"not a command: {line.command!r}")
    return out, entries
