from allocate import allocate
from audit_log import Adjusted, AuditEntry, Moved, Received, Shipped
from commands import Adjust, JournalLine, Receive, Ship, Transfer, sku_of
from products import Catalog
from stock import Stock, StockError


def apply(stock: Stock, catalog: Catalog, line: JournalLine) -> tuple[Stock, list[AuditEntry]]:
    """Applies one journal line to the stock and returns the new stock with the audit entries
    for the change, in order. `stock` itself is not changed. Raises StockError.

    The command's SKU must be in the catalog ("unknown_product"), checked first. Then:
    - Receive adds the quantity at the location: one Received entry.
    - Ship takes the quantity from the locations `allocate` picks: one Shipped entry per pick,
      in pick order.
    - Adjust adds a positive delta at the location, or takes a negative one away ("not_enough"
      when the location holds less): one Adjusted entry.
    - Transfer takes the quantity from the source ("not_enough" when it holds less) and adds it
      at the target: one Moved entry.
    """
    date = line.date
    sku = sku_of(line.command)
    if not catalog.has(sku):
        raise StockError("unknown_product", sku)
    out = stock.copy()
    entries: list[AuditEntry] = []
    match line.command:
        case Receive(sku=sku, location=location, qty=qty):
            out.put(sku, location, qty)
            entries.append(Received(date=date, sku=sku, location=location, qty=qty))
        case Ship(sku=sku, qty=qty):
            for pick in allocate(stock, sku, qty):
                out.take(sku, pick.location, pick.qty)
                entries.append(Shipped(date=date, sku=sku, location=pick.location, qty=pick.qty))
        case Adjust(sku=sku, location=location, delta=delta):
            if delta > 0:
                out.put(sku, location, delta)
            else:
                out.take(sku, location, -delta)
            entries.append(Adjusted(date=date, sku=sku, location=location, delta=delta))
        case Transfer(sku=sku, source=source, target=target, qty=qty):
            out.take(sku, source, qty)
            out.put(sku, target, qty)
            entries.append(Moved(date=date, sku=sku, source=source, target=target, qty=qty))
        case _:
            raise TypeError(f"not a command: {line.command!r}")
    return out, entries
