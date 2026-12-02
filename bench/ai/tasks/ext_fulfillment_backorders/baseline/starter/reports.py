from events import Event, Invoiced, OrderPlaced, OrderRejected, ProductAdded, ProductDiscontinued, Restocked, \
    Shipped, WarehouseAdded, event_order, format_event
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
    that is the id, date, customer, status label, the units shipped so far and the units ordered,
    the order's value and the total of its invoices. The value is what its lines cost, each
    priced with `price_line` for the quantity ordered: amount - discount + tax, without shipping.
    """
    lines: list[str] = []
    for o in state.orders.values():
        shipped = state.shipped_units(o.id)
        invoiced = sum(i.total() for i in state.invoices_of(o.id))
        head = f"{o.id} {o.date.iso()} {o.customer}: {status_label(o.status)}"
        units = f"{shipped} of {o.units()} units"
        lines.append(f"{head}, {units}, value {format_cents(_value(state, o))}, invoiced {format_cents(invoiced)}")
    return lines


def _value(state: State, order: Order) -> int:
    total = 0
    for line in order.lines:
        priced = price_line(state.products[line.sku], line.qty)
        total += priced.amount - priced.discount + priced.tax
    return total


def activity_report(events: list[Event]) -> list[str]:
    """What a run of events did, in five lines:
      "orders placed: 3"                       OrderPlaced events
      "orders rejected: 1"                     OrderRejected events
      "shipments: 4, units shipped: 45"        Shipped events and the sum of their units
      "invoices: 3, invoiced: 1,234.56"        Invoiced events and the sum of their totals
      "units restocked: 120"                   the sum of the Restocked quantities
    """
    placed = rejected = shipments = shipped = invoices = invoiced = restocked = 0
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
    ]


def history(events: list[Event], order: str) -> list[str]:
    """The event log lines about one order, in order."""
    return [format_event(e) for e in events if event_order(e) == order]
