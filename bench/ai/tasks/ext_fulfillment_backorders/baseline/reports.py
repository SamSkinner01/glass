from events import BackorderFilled, Backordered, Event, Invoiced, OrderCancelled, OrderPlaced, OrderRejected, \
    ProductAdded, ProductDiscontinued, Restocked, Shipped, WarehouseAdded, event_order, format_event
from invoices import price_line
from money import format_cents
from orders import Order, status_label
from store import State


def stock_report(state: State) -> list[str]:
    """The stock report. For each warehouse in priority order, a line "EAST (priority 1)", then a
    line "  A-100: 50" (two spaces) for each SKU it holds, sorted, or the line "  empty" when it
    holds nothing."""
    lines: list[str] = []
    for w in state.inventory.warehouses:
        lines.append(f"{w.code} (priority {w.priority})")
        skus = state.inventory.skus_at(w.code)
        if not skus:
            lines.append("  empty")
        for sku in skus:
            lines.append(f"  {sku}: {state.inventory.on_hand(w.code, sku)}")
    return lines


def order_report(state: State) -> list[str]:
    """The order report: one line per order, in the order they were placed:
      "O-1 2026-03-02 acme: shipped, 5 of 5 units, value 123.45, invoiced 128.45"
      "O-2 2026-03-02 acme: partially shipped, 4 of 10 units, 6 backordered, value 125.00, invoiced 55.00"
    that is the id, date, customer, status label, the units shipped so far and the units ordered,
    the units still backordered (only when there are any), the order's value and the total of its
    invoices. The value is what its lines cost, each
    priced with `price_line` for the quantity ordered: amount - discount + tax, without shipping.
    """
    lines: list[str] = []
    for o in state.orders.values():
        shipped = state.shipped_units(o.id)
        invoiced = sum(i.total() for i in state.invoices_of(o.id))
        head = f"{o.id} {o.date.iso()} {o.customer}: {status_label(o.status)}"
        units = f"{shipped} of {o.units()} units"
        waiting = state.backordered_units(o.id)
        if waiting > 0:
            units += f", {waiting} backordered"
        lines.append(f"{head}, {units}, value {format_cents(_value(state, o))}, invoiced {format_cents(invoiced)}")
    return lines


def _value(state: State, order: Order) -> int:
    total = 0
    for line in order.lines:
        priced = price_line(state.products[line.sku], line.qty, line.qty, 0)
        total += priced.amount - priced.discount + priced.tax
    return total


def activity_report(events: list[Event]) -> list[str]:
    """What a run of events did, in eight lines:
      "orders placed: 3"                       OrderPlaced events
      "orders rejected: 1"                     OrderRejected events
      "shipments: 4, units shipped: 45"        Shipped events and the sum of their units
      "invoices: 3, invoiced: 1,234.56"        Invoiced events and the sum of their totals
      "units restocked: 120"                   the sum of the Restocked quantities
      "units backordered: 9"                   the sum of the Backordered quantities
      "units filled from backorder: 3"         the sum of the BackorderFilled quantities
      "orders cancelled: 1, units released: 6" OrderCancelled events and their released units
    """
    placed = rejected = shipments = shipped = invoices = invoiced = restocked = 0
    backordered = filled = cancelled = released = 0
    for event in events:
        match event:
            case OrderPlaced():
                placed += 1
            case OrderRejected():
                rejected += 1
            case Shipped(units=units):
                shipments += 1
                shipped += units
            case Invoiced(total=total):
                invoices += 1
                invoiced += total
            case Restocked(qty=qty):
                restocked += qty
            case Backordered(qty=qty):
                backordered += qty
            case BackorderFilled(qty=qty):
                filled += qty
            case OrderCancelled(released=units):
                cancelled += 1
                released += units
            case ProductAdded() | WarehouseAdded() | ProductDiscontinued():
                pass
            case _:
                raise TypeError(f"not an event: {event!r}")
    return [
        f"orders placed: {placed}",
        f"orders rejected: {rejected}",
        f"shipments: {shipments}, units shipped: {shipped}",
        f"invoices: {invoices}, invoiced: {format_cents(invoiced)}",
        f"units restocked: {restocked}",
        f"units backordered: {backordered}",
        f"units filled from backorder: {filled}",
        f"orders cancelled: {cancelled}, units released: {released}",
    ]


def history(events: list[Event], order: str) -> list[str]:
    """The event log lines about one order, in order."""
    return [format_event(e) for e in events if event_order(e) == order]


def backorder_report(state: State) -> list[str]:
    """The backorder report. For each SKU with backorders, sorted, a line "A-100 Blue widget: 9
    units backordered" (SKU, product name, the units), then a line "  O-1 2026-03-02 acme: 6"
    (two spaces; order id, date, customer, units) for each of its backorders in `backlog` order.
    With no backorders at all, the one line "no backorders"."""
    skus = sorted({b.sku for b in state.backorders})
    if not skus:
        return ["no backorders"]
    lines: list[str] = []
    for sku in skus:
        waiting = state.backlog(sku)
        lines.append(f"{sku} {state.products[sku].name}: {sum(b.qty for b in waiting)} units backordered")
        for b in waiting:
            lines.append(f"  {b.order} {b.date.iso()} {state.orders[b.order].customer}: {b.qty}")
    return lines
