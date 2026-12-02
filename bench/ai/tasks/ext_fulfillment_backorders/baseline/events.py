from dataclasses import dataclass

from dates import Date
from money import format_cents


@dataclass(frozen=True)
class ProductAdded:
    sku: str
    name: str


@dataclass(frozen=True)
class WarehouseAdded:
    code: str
    priority: int


@dataclass(frozen=True)
class Restocked:
    date: Date
    warehouse: str
    sku: str
    qty: int


@dataclass(frozen=True)
class OrderPlaced:
    date: Date
    order: str
    customer: str
    units: int


@dataclass(frozen=True)
class OrderRejected:
    date: Date
    order: str
    sku: str
    short: int


@dataclass(frozen=True)
class Shipped:
    date: Date
    shipment: str
    order: str
    warehouse: str
    units: int


@dataclass(frozen=True)
class Invoiced:
    date: Date
    invoice: str
    order: str
    total: int


@dataclass(frozen=True)
class ProductDiscontinued:
    date: Date
    sku: str


@dataclass(frozen=True)
class Backordered:
    date: Date
    order: str
    sku: str
    qty: int


@dataclass(frozen=True)
class BackorderFilled:
    date: Date
    order: str
    sku: str
    qty: int
    left: int


@dataclass(frozen=True)
class OrderCancelled:
    date: Date
    order: str
    released: int


Event = (ProductAdded | WarehouseAdded | Restocked | OrderPlaced | OrderRejected | Shipped | Invoiced
         | ProductDiscontinued | Backordered | BackorderFilled | OrderCancelled)
"""Something that happened, as recorded in the event log."""


def format_event(event: Event) -> str:
    """One event log line:
      "product A-100 added: Blue widget"
      "warehouse EAST added with priority 1"
      "2026-03-01 restocked 50 x A-100 at EAST"
      "2026-03-02 order O-1 placed by acme: 5 units"
      "2026-03-02 order O-1 rejected: 3 x A-100 short"
      "2026-03-02 shipment S-0001 for O-1 from EAST: 5 units"
      "2026-03-02 invoice INV-0001 for O-1: 1,234.56" (the total, as format_cents writes it)
      "2026-03-03 product A-100 discontinued"
      "2026-03-02 order O-1 backordered 6 x A-100"
      "2026-03-05 order O-1 filled 3 x A-100 from backorder, 3 left"
      "2026-03-06 order O-1 cancelled, 3 backordered units released"
    """
    match event:
        case ProductAdded(sku=sku, name=name):
            return f"product {sku} added: {name}"
        case WarehouseAdded(code=code, priority=priority):
            return f"warehouse {code} added with priority {priority}"
        case Restocked(date=date, warehouse=warehouse, sku=sku, qty=qty):
            return f"{date.iso()} restocked {qty} x {sku} at {warehouse}"
        case OrderPlaced(date=date, order=order, customer=customer, units=units):
            return f"{date.iso()} order {order} placed by {customer}: {units} units"
        case OrderRejected(date=date, order=order, sku=sku, short=short):
            return f"{date.iso()} order {order} rejected: {short} x {sku} short"
        case Shipped(date=date, shipment=shipment, order=order, warehouse=warehouse, units=units):
            return f"{date.iso()} shipment {shipment} for {order} from {warehouse}: {units} units"
        case Invoiced(date=date, invoice=invoice, order=order, total=total):
            return f"{date.iso()} invoice {invoice} for {order}: {format_cents(total)}"
        case ProductDiscontinued(date=date, sku=sku):
            return f"{date.iso()} product {sku} discontinued"
        case Backordered(date=date, order=order, sku=sku, qty=qty):
            return f"{date.iso()} order {order} backordered {qty} x {sku}"
        case BackorderFilled(date=date, order=order, sku=sku, qty=qty, left=left):
            return f"{date.iso()} order {order} filled {qty} x {sku} from backorder, {left} left"
        case OrderCancelled(date=date, order=order, released=released):
            return f"{date.iso()} order {order} cancelled, {released} backordered units released"
    raise TypeError(f"not an event: {event!r}")


def event_order(event: Event) -> str | None:
    """The order an event is about, if it is about one."""
    match event:
        case (OrderPlaced(order=order) | OrderRejected(order=order) | Shipped(order=order) | Invoiced(order=order)
              | Backordered(order=order) | BackorderFilled(order=order) | OrderCancelled(order=order)):
            return order
        case ProductAdded() | WarehouseAdded() | Restocked() | ProductDiscontinued():
            return None
    raise TypeError(f"not an event: {event!r}")
