```python path=orders.py
from dataclasses import dataclass
from enum import Enum

from dates import Date
from validate import parse_quantity, valid_sku


@dataclass(frozen=True)
class OrderLine:
    """One line of an order, or one item of a shipment: a SKU and a quantity."""

    sku: str
    qty: int


class OrderStatus(Enum):
    """Where an order stands."""

    SHIPPED = "shipped"
    PARTIALLY_SHIPPED = "partial"
    BACKORDERED = "backordered"
    REJECTED = "rejected"
    CANCELLED = "cancelled"


def status_label(status: OrderStatus) -> str:
    """The status as reports write it."""
    match status:
        case OrderStatus.SHIPPED:
            return "shipped"
        case OrderStatus.PARTIALLY_SHIPPED:
            return "partially shipped"
        case OrderStatus.BACKORDERED:
            return "backordered"
        case OrderStatus.REJECTED:
            return "rejected"
        case OrderStatus.CANCELLED:
            return "cancelled"
    raise TypeError(f"not an order status: {status!r}")


@dataclass(frozen=True)
class Order:
    """A customer order. No two lines name the same SKU."""

    id: str
    date: Date
    customer: str
    lines: list[OrderLine]
    status: OrderStatus

    def units(self) -> int:
        """The units ordered, over every line."""
        return sum(line.qty for line in self.lines)

    def ordered(self, sku: str) -> int:
        """The quantity ordered of `sku`; 0 when no line names it."""
        for line in self.lines:
            if line.sku == sku:
                return line.qty
        return 0


@dataclass(frozen=True)
class Backorder:
    """`qty` units of `sku` that the order `order` is still waiting for. `date` is the order's date."""

    order: str
    date: Date
    sku: str
    qty: int


@dataclass(frozen=True)
class Shipment:
    """Goods that left one warehouse for one order on one day. `items` are in the order's line
    order."""

    id: str
    order: str
    warehouse: str
    date: Date
    items: list[OrderLine]

    def units(self) -> int:
        """The units in the shipment."""
        return sum(item.qty for item in self.items)


def shipment_id(n: int) -> str:
    """The id of the `n`th shipment: "S-0001" for 1, "S-0042" for 42, "S-12345" for 12345."""
    return f"S-{n:04d}"


def parse_item(text: str) -> OrderLine | None:
    """Parses an item written "SKU:QTY", such as "A-100:3": a valid SKU, one `:` and a quantity."""
    parts = text.split(":")
    if len(parts) != 2 or not valid_sku(parts[0]):
        return None
    qty = parse_quantity(parts[1])
    if qty is None:
        return None
    return OrderLine(sku=parts[0], qty=qty)


def format_items(items: list[OrderLine]) -> str:
    """Writes items as saved files do: "A-100:3,B-200:2"."""
    return ",".join(f"{item.sku}:{item.qty}" for item in items)
```

```python path=store.py
import copy
from dataclasses import dataclass, field

from catalog import Product
from inventory import Inventory
from invoices import Invoice
from orders import Backorder, Order, Shipment


def backorder_key(b: Backorder) -> tuple[int, str, str]:
    return (b.date.key(), b.order, b.sku)


@dataclass
class State:
    """Everything the business knows: the catalog by SKU (in the order products were added), the
    warehouses and their stock, the orders by id (in the order they were placed), and every
    shipment and invoice in the order they were made, and the outstanding backorders."""

    products: dict[str, Product] = field(default_factory=dict)
    inventory: Inventory = field(default_factory=Inventory.empty)
    orders: dict[str, Order] = field(default_factory=dict)
    shipments: list[Shipment] = field(default_factory=list)
    invoices: list[Invoice] = field(default_factory=list)
    backorders: list[Backorder] = field(default_factory=list)

    @staticmethod
    def new() -> "State":
        """No products, warehouses, stock, orders, shipments, invoices or backorders."""
        return State()

    def copy(self) -> "State":
        """An independent copy: changing it doesn't change this state."""
        return copy.deepcopy(self)

    def shipments_of(self, order: str) -> list[Shipment]:
        """The shipments made for `order`, oldest first."""
        return [s for s in self.shipments if s.order == order]

    def invoices_of(self, order: str) -> list[Invoice]:
        """The invoices made for `order`, oldest first."""
        return [i for i in self.invoices if i.order == order]

    def shipped_units(self, order: str) -> int:
        """The units shipped for `order` so far."""
        return sum(s.units() for s in self.shipments_of(order))

    def backlog(self, sku: str) -> list[Backorder]:
        """The backorders of `sku`, in fill order."""
        return sorted((b for b in self.backorders if b.sku == sku), key=backorder_key)

    def backordered_units(self, order: str) -> int:
        """The units the order still has backordered."""
        return sum(b.qty for b in self.backorders if b.order == order)
```

```python path=allocation.py
from dataclasses import dataclass

from inventory import Inventory
from orders import OrderLine


@dataclass(frozen=True)
class Pick:
    """Part of an order line, taken from one warehouse."""

    warehouse: str
    sku: str
    qty: int


@dataclass(frozen=True)
class Shortage:
    """An order line the warehouses can't fill, and how many units they are short."""

    sku: str
    short: int


@dataclass(frozen=True)
class Plan:
    """The picks of an order and the lines that come up short, both in line order."""

    picks: list[Pick]
    short: list[Shortage]


@dataclass(frozen=True)
class Parcel:
    """What one warehouse ships for an order: the picks taken there, in order-line order."""

    warehouse: str
    items: list[OrderLine]


def pick_line(inventory: Inventory, sku: str, qty: int) -> list[Pick]:
    """Picks `qty` units of `sku`. When some warehouse holds all of them, they all come from the
    first such warehouse in priority order. Otherwise the line is split: each warehouse, in
    priority order, gives as much as it holds until `qty` is covered. The warehouses together
    must hold at least `qty`."""
    assert qty > 0 and inventory.total(sku) >= qty
    codes = inventory.codes()
    for code in codes:
        if inventory.on_hand(code, sku) >= qty:
            return [Pick(warehouse=code, sku=sku, qty=qty)]
    picks: list[Pick] = []
    left = qty
    for code in codes:
        take = min(inventory.on_hand(code, sku), left)
        if take > 0:
            picks.append(Pick(warehouse=code, sku=sku, qty=take))
            left -= take
    return picks


def plan(inventory: Inventory, lines: list[OrderLine]) -> Plan:
    """Plans an order, line by line: a line the warehouses can fill is picked with `pick_line`;
    any other line takes everything the warehouses hold and is recorded as a Shortage."""
    picks: list[Pick] = []
    short: list[Shortage] = []
    for line in lines:
        total = inventory.total(line.sku)
        if total >= line.qty:
            picks += pick_line(inventory, line.sku, line.qty)
        else:
            for code in inventory.codes():
                have = inventory.on_hand(code, line.sku)
                if have > 0:
                    picks.append(Pick(warehouse=code, sku=line.sku, qty=have))
            short.append(Shortage(sku=line.sku, short=line.qty - total))
    return Plan(picks=picks, short=short)


def parcels(inventory: Inventory, picks: list[Pick]) -> list[Parcel]:
    """Groups picks into parcels: one per warehouse picked from, in the inventory's priority order,
    each holding that warehouse's picks in the order they come."""
    out: list[Parcel] = []
    for code in inventory.codes():
        items = [OrderLine(sku=p.sku, qty=p.qty) for p in picks if p.warehouse == code]
        if items:
            out.append(Parcel(warehouse=code, items=items))
    return out
```

```python path=invoices.py
from dataclasses import dataclass

from catalog import Product, tax_percent
from dates import Date
from money import percent_of
from orders import OrderLine

# The shipping charge per shipment an invoice covers, in cents.
SHIPPING_FEE = 500

# Shipping is free on an invoice whose goods come to at least this much, in cents.
FREE_SHIPPING_FROM = 10000


@dataclass(frozen=True)
class InvoiceLine:
    """One billed line: `qty` units at `price` cents each. `amount` is qty × price; `discount` and
    `tax` are in cents."""

    sku: str
    qty: int
    price: int
    amount: int
    discount: int
    tax: int


@dataclass(frozen=True)
class Invoice:
    """A bill for goods shipped to one order. `lines` are in the order's line order."""

    number: str
    order: str
    date: Date
    lines: list[InvoiceLine]
    shipping: int

    def subtotal(self) -> int:
        """The sum of the lines' amounts."""
        return sum(line.amount for line in self.lines)

    def discount(self) -> int:
        """The sum of the lines' discounts."""
        return sum(line.discount for line in self.lines)

    def tax(self) -> int:
        """The sum of the lines' taxes."""
        return sum(line.tax for line in self.lines)

    def total(self) -> int:
        """What the customer pays: subtotal - discount + tax + shipping."""
        return self.subtotal() - self.discount() + self.tax() + self.shipping


def discount_percent(qty: int) -> int:
    """The volume discount for a line of `qty` units, in percent: 10 from 100 units, 5 from 20
    units, otherwise 0."""
    if qty >= 100:
        return 10
    if qty >= 20:
        return 5
    return 0


def price_line(product: Product, qty: int, ordered: int, billed: int) -> InvoiceLine:
    """Prices `qty` units of an order line of `ordered` units, of which `billed` were already
    billed, so that the invoices of a line add up to the whole line billed at once."""
    d = discount_percent(ordered)
    t = tax_percent(product.tax)
    price = product.price

    def disc(n: int) -> int:
        return percent_of(n * price, d)

    def tax(n: int) -> int:
        return percent_of(n * price - disc(n), t)

    return InvoiceLine(sku=product.sku, qty=qty, price=price, amount=qty * price,
                       discount=disc(billed + qty) - disc(billed),
                       tax=tax(billed + qty) - tax(billed))


def shipping_for(net: int, shipments: int) -> int:
    """The shipping charge for an invoice whose goods (subtotal - discount) come to `net` cents and
    that covers `shipments` shipments: SHIPPING_FEE per shipment, or 0 when `net` is at least
    FREE_SHIPPING_FROM."""
    if net >= FREE_SHIPPING_FROM:
        return 0
    return SHIPPING_FEE * shipments


def invoice_number(n: int) -> str:
    """The number of the `n`th invoice: "INV-0001" for 1, "INV-12345" for 12345."""
    return f"INV-{n:04d}"


def bill_lines(order_lines: list[OrderLine], items: list[OrderLine], products: dict[str, Product],
               earlier: list[Invoice]) -> list[InvoiceLine]:
    """Prices `items` for an order whose lines are `order_lines` and whose earlier invoices are
    `earlier`."""
    ordered = {line.sku: line.qty for line in order_lines}
    out: list[InvoiceLine] = []
    for item in items:
        billed = sum(l.qty for inv in earlier for l in inv.lines if l.sku == item.sku)
        out.append(price_line(products[item.sku], item.qty, ordered.get(item.sku, 0), billed))
    return out
```

```python path=errors.py
from orders import OrderStatus, status_label


class FulfillmentError(Exception):
    """Why a command can't be applied. `kind` says which error it is; the other attributes are
    set as listed and stay None otherwise:

      FulfillmentError("duplicate_product", sku=...)
      FulfillmentError("unknown_product", sku=...)
      FulfillmentError("duplicate_warehouse", code=...)
      FulfillmentError("duplicate_priority", priority=..., code=...)
      FulfillmentError("unknown_warehouse", code=...)
      FulfillmentError("duplicate_order", order=...)
      FulfillmentError("discontinued", sku=...)
      FulfillmentError("unknown_order", order=...)
      FulfillmentError("not_cancellable", order=..., status=...)
      FulfillmentError("has_backorders", sku=..., units=...)
    """

    def __init__(self, kind: str, sku: str | None = None, code: str | None = None,
                 priority: int | None = None, order: str | None = None,
                 status: OrderStatus | None = None, units: int | None = None):
        super().__init__(kind, sku, code, priority, order, status, units)
        self.kind = kind
        self.sku = sku
        self.code = code
        self.priority = priority
        self.order = order
        self.status = status
        self.units = units


def explain(error: FulfillmentError) -> str:
    """A message for people."""
    match error.kind:
        case "duplicate_product":
            return f"product `{error.sku}` already exists"
        case "unknown_product":
            return f"unknown product `{error.sku}`"
        case "duplicate_warehouse":
            return f"warehouse `{error.code}` already exists"
        case "duplicate_priority":
            return f"priority {error.priority} is already used by `{error.code}`"
        case "unknown_warehouse":
            return f"unknown warehouse `{error.code}`"
        case "duplicate_order":
            return f"order `{error.order}` already exists"
        case "discontinued":
            return f"product `{error.sku}` is discontinued"
        case "unknown_order":
            return f"unknown order `{error.order}`"
        case "not_cancellable":
            return f"order `{error.order}` is {status_label(error.status)} and can't be cancelled"
        case "has_backorders":
            return f"product `{error.sku}` has {error.units} backordered units"
    raise ValueError(f"unknown FulfillmentError kind {error.kind!r}")
```

```python path=events.py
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
    """One event log line."""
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
        case (OrderPlaced(order=order) | OrderRejected(order=order) | Shipped(order=order)
              | Invoiced(order=order) | Backordered(order=order) | BackorderFilled(order=order)
              | OrderCancelled(order=order)):
            return order
        case ProductAdded() | WarehouseAdded() | Restocked() | ProductDiscontinued():
            return None
    raise TypeError(f"not an event: {event!r}")
```

```python path=commands.py
from dataclasses import dataclass

from catalog import TaxClass, parse_tax_class
from dates import Date, parse_date
from money import parse_price
from orders import OrderLine, parse_item
from validate import parse_priority, parse_quantity, valid_code, valid_customer, valid_order_id, valid_sku


@dataclass(frozen=True)
class AddProduct:
    sku: str
    name: str
    price: int
    tax: TaxClass


@dataclass(frozen=True)
class AddWarehouse:
    code: str
    priority: int


@dataclass(frozen=True)
class Restock:
    date: Date
    warehouse: str
    sku: str
    qty: int


@dataclass(frozen=True)
class PlaceOrder:
    date: Date
    order: str
    customer: str
    lines: list[OrderLine]


@dataclass(frozen=True)
class Discontinue:
    date: Date
    sku: str


@dataclass(frozen=True)
class Cancel:
    date: Date
    order: str


Command = AddProduct | AddWarehouse | Restock | PlaceOrder | Discontinue | Cancel
"""One line of a script: something to do."""


def command_date(command: Command) -> Date | None:
    """The date a command carries; `product` and `warehouse` lines have none."""
    match command:
        case AddProduct() | AddWarehouse():
            return None
        case Restock(date=date) | PlaceOrder(date=date) | Discontinue(date=date) | Cancel(date=date):
            return date
    raise TypeError(f"not a command: {command!r}")


def parse_command(line: str) -> Command:
    """Parses one script line: a command word and its arguments, separated by any whitespace.
    Raises ValueError(message).

      product SKU PRICE TAX NAME...       NAME is the remaining words, joined by single spaces
      warehouse CODE PRIORITY
      restock DATE WAREHOUSE SKU QTY
      order DATE ORDER CUSTOMER ITEM...   each ITEM is SKU:QTY
      discontinue DATE SKU
      cancel DATE ORDER
    """
    words = line.split()
    if not words:
        raise ValueError("empty line")
    verb, args = words[0], words[1:]
    match verb:
        case "product":
            _at_least(verb, args, 4)
            sku = _sku(args[0])
            price = parse_price(args[1])
            if price is None:
                raise ValueError(f"invalid price `{args[1]}`")
            tax = parse_tax_class(args[2])
            if tax is None:
                raise ValueError(f"invalid tax class `{args[2]}`")
            return AddProduct(sku=sku, name=" ".join(args[3:]), price=price, tax=tax)
        case "warehouse":
            _exactly(verb, args, 2)
            code = _code(args[0])
            priority = parse_priority(args[1])
            if priority is None:
                raise ValueError(f"invalid priority `{args[1]}`")
            return AddWarehouse(code=code, priority=priority)
        case "restock":
            _exactly(verb, args, 4)
            date = _date(args[0])
            warehouse = _code(args[1])
            sku = _sku(args[2])
            qty = parse_quantity(args[3])
            if qty is None:
                raise ValueError(f"invalid quantity `{args[3]}`")
            return Restock(date=date, warehouse=warehouse, sku=sku, qty=qty)
        case "order":
            _at_least(verb, args, 4)
            date = _date(args[0])
            order = _order_id(args[1])
            if not valid_customer(args[2]):
                raise ValueError(f"invalid customer `{args[2]}`")
            return PlaceOrder(date=date, order=order, customer=args[2], lines=_items(args[3:]))
        case "discontinue":
            _exactly(verb, args, 2)
            date = _date(args[0])
            return Discontinue(date=date, sku=_sku(args[1]))
        case "cancel":
            _exactly(verb, args, 2)
            date = _date(args[0])
            return Cancel(date=date, order=_order_id(args[1]))
    raise ValueError(f"unknown command `{verb}`")


def _exactly(verb: str, args: list[str], count: int) -> None:
    if len(args) != count:
        raise ValueError(f"`{verb}` takes {count} arguments, got {len(args)}")


def _at_least(verb: str, args: list[str], count: int) -> None:
    if len(args) < count:
        raise ValueError(f"`{verb}` takes at least {count} arguments, got {len(args)}")


def _sku(text: str) -> str:
    if not valid_sku(text):
        raise ValueError(f"invalid SKU `{text}`")
    return text


def _code(text: str) -> str:
    if not valid_code(text):
        raise ValueError(f"invalid warehouse code `{text}`")
    return text


def _order_id(text: str) -> str:
    if not valid_order_id(text):
        raise ValueError(f"invalid order id `{text}`")
    return text


def _date(text: str) -> Date:
    date = parse_date(text)
    if date is None:
        raise ValueError(f"invalid date `{text}`")
    return date


def _items(words: list[str]) -> list[OrderLine]:
    lines: list[OrderLine] = []
    for word in words:
        line = parse_item(word)
        if line is None:
            raise ValueError(f"invalid item `{word}`")
        if any(l.sku == line.sku for l in lines):
            raise ValueError(f"SKU `{line.sku}` is ordered twice")
        lines.append(line)
    return lines
```

```python path=engine.py
from dataclasses import replace

from allocation import parcels, plan
from catalog import Product
from commands import AddProduct, AddWarehouse, Cancel, Command, Discontinue, PlaceOrder, Restock
from dates import Date
from errors import FulfillmentError
from events import (BackorderFilled, Backordered, Event, Invoiced, OrderCancelled, OrderPlaced, OrderRejected,
                    ProductAdded, ProductDiscontinued, Restocked, Shipped, WarehouseAdded)
from inventory import Warehouse
from invoices import FREE_SHIPPING_FROM, bill_lines, invoice_number, shipping_for, Invoice
from orders import Backorder, Order, OrderLine, OrderStatus, Shipment, shipment_id
from store import State, backorder_key


def apply(state: State, command: Command) -> tuple[State, list[Event]]:
    """Applies one command and returns the new state with the events it caused, in order. `state`
    itself is not changed, and nothing changes when the command fails. Raises FulfillmentError."""
    nxt = state.copy()
    events: list[Event] = []
    match command:
        case AddProduct(sku=sku, name=name, price=price, tax=tax):
            if sku in state.products:
                raise FulfillmentError("duplicate_product", sku=sku)
            nxt.products[sku] = Product(sku=sku, name=name, price=price, tax=tax, discontinued=False)
            events.append(ProductAdded(sku=sku, name=name))
        case AddWarehouse(code=code, priority=priority):
            if state.inventory.has_warehouse(code):
                raise FulfillmentError("duplicate_warehouse", code=code)
            owner = state.inventory.priority_owner(priority)
            if owner is not None:
                raise FulfillmentError("duplicate_priority", priority=priority, code=owner)
            nxt.inventory.add_warehouse(Warehouse(code=code, priority=priority))
            events.append(WarehouseAdded(code=code, priority=priority))
        case Restock(date=date, warehouse=warehouse, sku=sku, qty=qty):
            if not state.inventory.has_warehouse(warehouse):
                raise FulfillmentError("unknown_warehouse", code=warehouse)
            product = state.products.get(sku)
            if product is None:
                raise FulfillmentError("unknown_product", sku=sku)
            if product.discontinued:
                raise FulfillmentError("discontinued", sku=sku)
            nxt.inventory.put(warehouse, sku, qty)
            events.append(Restocked(date=date, warehouse=warehouse, sku=sku, qty=qty))
            _fill_backorders(nxt, date, warehouse, sku, events)
        case PlaceOrder(date=date, order=order, customer=customer, lines=lines):
            return _place(state, date, order, customer, lines)
        case Discontinue(date=date, sku=sku):
            product = state.products.get(sku)
            if product is None:
                raise FulfillmentError("unknown_product", sku=sku)
            if product.discontinued:
                raise FulfillmentError("discontinued", sku=sku)
            units = sum(b.qty for b in state.backorders if b.sku == sku)
            if units > 0:
                raise FulfillmentError("has_backorders", sku=sku, units=units)
            nxt.products[sku] = replace(product, discontinued=True)
            events.append(ProductDiscontinued(date=date, sku=sku))
        case Cancel(date=date, order=order_id):
            order = state.orders.get(order_id)
            if order is None:
                raise FulfillmentError("unknown_order", order=order_id)
            if order.status not in (OrderStatus.BACKORDERED, OrderStatus.PARTIALLY_SHIPPED):
                raise FulfillmentError("not_cancellable", order=order_id, status=order.status)
            released = state.backordered_units(order_id)
            nxt.backorders = [b for b in nxt.backorders if b.order != order_id]
            nxt.orders[order_id] = replace(order, status=OrderStatus.CANCELLED)
            events.append(OrderCancelled(date=date, order=order_id, released=released))
        case _:
            raise TypeError(f"not a command: {command!r}")
    return nxt, events


def _invoice(nxt: State, order: Order, date: Date, items: list[OrderLine], shipments: int) -> Invoice:
    """Makes (without storing) the next invoice of `order` for `items`."""
    earlier = nxt.invoices_of(order.id)
    lines = bill_lines(order.lines, items, nxt.products, earlier)
    net = sum(l.amount - l.discount for l in lines)
    if not earlier:
        shipping = shipping_for(net, shipments)
    else:
        total_net = net + sum(i.subtotal() - i.discount() for i in earlier)
        if total_net >= FREE_SHIPPING_FROM:
            shipping = -sum(i.shipping for i in earlier)
        else:
            shipping = 0
    return Invoice(number=invoice_number(len(nxt.invoices) + 1), order=order.id, date=date,
                   lines=lines, shipping=shipping)


def _fill_backorders(nxt: State, date: Date, warehouse: str, sku: str, events: list[Event]) -> None:
    held = nxt.inventory.on_hand(warehouse, sku)
    waiting = nxt.backlog(sku)
    fills: list[tuple[Backorder, int]] = []
    done: set[str] = set()
    for b in waiting:
        if held >= b.qty:
            fills.append((b, b.qty))
            held -= b.qty
            done.add(b.order)
    if held > 0:
        for b in waiting:
            if b.order not in done:
                fills.append((b, min(held, b.qty)))
                break
    for b, take in fills:
        nxt.inventory.take(warehouse, sku, take)
        left = b.qty - take
        rest = [x for x in nxt.backorders if not (x.order == b.order and x.sku == b.sku)]
        if left > 0:
            rest.append(Backorder(order=b.order, date=b.date, sku=sku, qty=left))
        rest.sort(key=backorder_key)
        nxt.backorders = rest
        events.append(BackorderFilled(date=date, order=b.order, sku=sku, qty=take, left=left))
        order = nxt.orders[b.order]
        item = OrderLine(sku=sku, qty=take)
        shipment = Shipment(id=shipment_id(len(nxt.shipments) + 1), order=b.order, warehouse=warehouse,
                            date=date, items=[item])
        nxt.shipments.append(shipment)
        events.append(Shipped(date=date, shipment=shipment.id, order=b.order, warehouse=warehouse,
                              units=take))
        invoice = _invoice(nxt, order, date, [item], 1)
        nxt.invoices.append(invoice)
        events.append(Invoiced(date=date, invoice=invoice.number, order=b.order, total=invoice.total()))
        status = OrderStatus.PARTIALLY_SHIPPED if nxt.backordered_units(b.order) > 0 else OrderStatus.SHIPPED
        nxt.orders[b.order] = replace(order, status=status)


def _place(state: State, date: Date, id: str, customer: str, lines: list[OrderLine]) -> tuple[State, list[Event]]:
    """Places an order; see the task description."""
    if id in state.orders:
        raise FulfillmentError("duplicate_order", order=id)
    for line in lines:
        if line.sku not in state.products:
            raise FulfillmentError("unknown_product", sku=line.sku)
    nxt = state.copy()
    result = plan(state.inventory, lines)
    for s in result.short:
        if state.products[s.sku].discontinued:
            nxt.orders[id] = Order(id=id, date=date, customer=customer, lines=lines,
                                   status=OrderStatus.REJECTED)
            return nxt, [OrderRejected(date=date, order=id, sku=s.sku, short=s.short)]
    if not result.short:
        status = OrderStatus.SHIPPED
    elif not result.picks:
        status = OrderStatus.BACKORDERED
    else:
        status = OrderStatus.PARTIALLY_SHIPPED
    order = Order(id=id, date=date, customer=customer, lines=lines, status=status)
    nxt.orders[id] = order
    events: list[Event] = [OrderPlaced(date=date, order=id, customer=customer, units=order.units())]
    for pick in result.picks:
        nxt.inventory.take(pick.warehouse, pick.sku, pick.qty)
    for s in result.short:
        nxt.backorders.append(Backorder(order=id, date=date, sku=s.sku, qty=s.short))
        events.append(Backordered(date=date, order=id, sku=s.sku, qty=s.short))
    nxt.backorders.sort(key=backorder_key)
    boxes = parcels(state.inventory, result.picks)
    for parcel in boxes:
        shipment = Shipment(id=shipment_id(len(nxt.shipments) + 1), order=id, warehouse=parcel.warehouse,
                            date=date, items=parcel.items)
        nxt.shipments.append(shipment)
        events.append(Shipped(date=date, shipment=shipment.id, order=id, warehouse=parcel.warehouse,
                              units=shipment.units()))
    if boxes:
        items: list[OrderLine] = []
        for line in lines:
            shipped = sum(p.qty for p in result.picks if p.sku == line.sku)
            if shipped > 0:
                items.append(OrderLine(sku=line.sku, qty=shipped))
        invoice = _invoice(nxt, order, date, items, len(boxes))
        nxt.invoices.append(invoice)
        events.append(Invoiced(date=date, invoice=invoice.number, order=id, total=invoice.total()))
    return nxt, events
```

```python path=persist.py
from catalog import Product, parse_tax_class, tax_word
from dates import Date, parse_date
from inventory import Warehouse
from invoices import Invoice, bill_lines, invoice_number
from orders import Backorder, Order, OrderLine, OrderStatus, Shipment, format_items, parse_item, shipment_id
from store import State, backorder_key
from validate import parse_digits, parse_priority, parse_quantity, valid_code, valid_customer, valid_order_id, valid_sku

# The format version `save` writes.
VERSION = 2


def save(state: State) -> str:
    """Saves a state as text, one record per line, each line ending with "\\n"."""
    out = [f"fulfillment {VERSION}"]
    for p in state.products.values():
        status = "discontinued" if p.discontinued else "active"
        out.append(f"product {p.sku} {p.price} {tax_word(p.tax)} {status} {p.name}")
    for w in state.inventory.warehouses:
        out.append(f"warehouse {w.code} {w.priority}")
    for code in state.inventory.codes():
        for sku in state.inventory.skus_at(code):
            out.append(f"stock {code} {sku} {state.inventory.on_hand(code, sku)}")
    for o in state.orders.values():
        out.append(f"order {o.id} {o.date.iso()} {o.customer} {_status_word(o.status)} {format_items(o.lines)}")
    for s in state.shipments:
        out.append(f"shipment {s.id} {s.order} {s.warehouse} {s.date.iso()} {format_items(s.items)}")
    for i in state.invoices:
        items = [OrderLine(sku=line.sku, qty=line.qty) for line in i.lines]
        out.append(f"invoice {i.number} {i.order} {i.date.iso()} {i.shipping} {format_items(items)}")
    for b in state.backorders:
        out.append(f"backorder {b.order} {b.sku} {b.qty}")
    return "\n".join(out) + "\n"


def load(text: str) -> State:
    """Loads a state that `save` wrote (version 1 or 2); raises ValueError("line N: message")."""
    state = State.new()
    version = 0
    for i, raw in enumerate(_lines(text)):
        words = raw.split()
        if not words:
            continue
        try:
            if version:
                state = _read_record(state, words, version)
            else:
                version = _check_header(words)
        except ValueError as e:
            raise ValueError(f"line {i + 1}: {e}") from None
    if not version:
        raise ValueError("line 1: missing header")
    return state


def _lines(text: str) -> list[str]:
    lines = text.split("\n")
    if lines and lines[-1] == "":
        lines.pop()
    return [line[:-1] if line.endswith("\r") else line for line in lines]


def _check_header(words: list[str]) -> int:
    if len(words) != 2 or words[0] != "fulfillment":
        raise ValueError("missing header")
    if words[1] == "1":
        return 1
    if words[1] == "2":
        return 2
    raise ValueError(f"unsupported version `{words[1]}`")


def _status_word(status: OrderStatus) -> str:
    match status:
        case OrderStatus.SHIPPED:
            return "shipped"
        case OrderStatus.PARTIALLY_SHIPPED:
            return "partial"
        case OrderStatus.BACKORDERED:
            return "backordered"
        case OrderStatus.REJECTED:
            return "rejected"
        case OrderStatus.CANCELLED:
            return "cancelled"
    raise TypeError(f"not an order status: {status!r}")


def _parse_status(word: str, version: int) -> OrderStatus | None:
    match word:
        case "shipped":
            return OrderStatus.SHIPPED
        case "rejected":
            return OrderStatus.REJECTED
    if version >= 2:
        match word:
            case "partial":
                return OrderStatus.PARTIALLY_SHIPPED
            case "backordered":
                return OrderStatus.BACKORDERED
            case "cancelled":
                return OrderStatus.CANCELLED
    return None


def _shipping(text: str, version: int) -> int | None:
    if version >= 2 and text.startswith("-"):
        n = parse_digits(text[1:])
        return None if n is None else -n
    return parse_digits(text)


def _read_record(state: State, words: list[str], version: int) -> State:
    """Returns a new state with the record added; `state` itself is not changed."""
    kind, fields = words[0], words[1:]
    nxt = state.copy()
    match kind:
        case "product":
            if len(fields) < 5:
                raise ValueError(f"`product` takes at least 5 fields, got {len(fields)}")
            sku = _sku_field(fields[0])
            price = parse_digits(fields[1])
            if price is None or price < 1:
                raise ValueError(f"invalid price `{fields[1]}`")
            tax = parse_tax_class(fields[2])
            if tax is None:
                raise ValueError(f"invalid tax class `{fields[2]}`")
            if fields[3] not in ("active", "discontinued"):
                raise ValueError(f"invalid product state `{fields[3]}`")
            if sku in state.products:
                raise ValueError(f"duplicate product `{sku}`")
            nxt.products[sku] = Product(sku=sku, name=" ".join(fields[4:]), price=price, tax=tax,
                                        discontinued=fields[3] == "discontinued")
        case "warehouse":
            _count(kind, fields, 2)
            code = _code_field(fields[0])
            priority = parse_priority(fields[1])
            if priority is None:
                raise ValueError(f"invalid priority `{fields[1]}`")
            if state.inventory.has_warehouse(code):
                raise ValueError(f"duplicate warehouse `{code}`")
            if state.inventory.priority_owner(priority) is not None:
                raise ValueError(f"duplicate priority {priority}")
            nxt.inventory.add_warehouse(Warehouse(code=code, priority=priority))
        case "stock":
            _count(kind, fields, 3)
            code = _code_field(fields[0])
            sku = _sku_field(fields[1])
            qty = _quantity_field(fields[2])
            _known_warehouse(state, code)
            _known_products(state, [sku])
            if state.inventory.on_hand(code, sku) > 0:
                raise ValueError(f"duplicate stock of `{sku}` at `{code}`")
            nxt.inventory.put(code, sku, qty)
        case "order":
            _count(kind, fields, 5)
            id = _order_field(fields[0])
            date = _date_field(fields[1])
            if not valid_customer(fields[2]):
                raise ValueError(f"invalid customer `{fields[2]}`")
            status = _parse_status(fields[3], version)
            if status is None:
                raise ValueError(f"invalid status `{fields[3]}`")
            lines = _items_field(fields[4])
            if id in state.orders:
                raise ValueError(f"duplicate order `{id}`")
            _known_products(state, [line.sku for line in lines])
            nxt.orders[id] = Order(id=id, date=date, customer=fields[2], lines=lines, status=status)
        case "shipment":
            _count(kind, fields, 5)
            expected = shipment_id(len(state.shipments) + 1)
            if fields[0] != expected:
                raise ValueError(f"expected shipment `{expected}`, got `{fields[0]}`")
            order = _order_field(fields[1])
            code = _code_field(fields[2])
            date = _date_field(fields[3])
            items = _items_field(fields[4])
            _known_order(state, order)
            _known_warehouse(state, code)
            _known_products(state, [item.sku for item in items])
            nxt.shipments.append(Shipment(id=expected, order=order, warehouse=code, date=date, items=items))
        case "invoice":
            _count(kind, fields, 5)
            expected = invoice_number(len(state.invoices) + 1)
            if fields[0] != expected:
                raise ValueError(f"expected invoice `{expected}`, got `{fields[0]}`")
            order = _order_field(fields[1])
            date = _date_field(fields[2])
            shipping = _shipping(fields[3], version)
            if shipping is None:
                raise ValueError(f"invalid shipping `{fields[3]}`")
            items = _items_field(fields[4])
            _known_order(state, order)
            _known_products(state, [item.sku for item in items])
            lines = bill_lines(state.orders[order].lines, items, state.products, state.invoices_of(order))
            nxt.invoices.append(Invoice(number=expected, order=order, date=date, lines=lines, shipping=shipping))
        case "backorder":
            if version < 2:
                raise ValueError("`backorder` records need version 2")
            _count(kind, fields, 3)
            order = _order_field(fields[0])
            sku = _sku_field(fields[1])
            qty = _quantity_field(fields[2])
            _known_order(state, order)
            o = state.orders[order]
            if o.ordered(sku) == 0:
                raise ValueError(f"order `{order}` has no line for `{sku}`")
            if any(b.order == order and b.sku == sku for b in state.backorders):
                raise ValueError(f"duplicate backorder of `{sku}` for `{order}`")
            nxt.backorders.append(Backorder(order=order, date=o.date, sku=sku, qty=qty))
            nxt.backorders.sort(key=backorder_key)
        case _:
            raise ValueError(f"unknown record `{kind}`")
    return nxt


def _count(kind: str, fields: list[str], expected: int) -> None:
    if len(fields) != expected:
        raise ValueError(f"`{kind}` takes {expected} fields, got {len(fields)}")


def _sku_field(text: str) -> str:
    if not valid_sku(text):
        raise ValueError(f"invalid SKU `{text}`")
    return text


def _code_field(text: str) -> str:
    if not valid_code(text):
        raise ValueError(f"invalid warehouse code `{text}`")
    return text


def _order_field(text: str) -> str:
    if not valid_order_id(text):
        raise ValueError(f"invalid order id `{text}`")
    return text


def _quantity_field(text: str) -> int:
    qty = parse_quantity(text)
    if qty is None:
        raise ValueError(f"invalid quantity `{text}`")
    return qty


def _date_field(text: str) -> Date:
    date = parse_date(text)
    if date is None:
        raise ValueError(f"invalid date `{text}`")
    return date


def _items_field(text: str) -> list[OrderLine]:
    items: list[OrderLine] = []
    for part in text.split(","):
        item = parse_item(part)
        if item is None or any(i.sku == item.sku for i in items):
            raise ValueError(f"invalid items `{text}`")
        items.append(item)
    return items


def _known_warehouse(state: State, code: str) -> None:
    if not state.inventory.has_warehouse(code):
        raise ValueError(f"unknown warehouse `{code}`")


def _known_order(state: State, id: str) -> None:
    if id not in state.orders:
        raise ValueError(f"unknown order `{id}`")


def _known_products(state: State, skus: list[str]) -> None:
    for sku in skus:
        if sku not in state.products:
            raise ValueError(f"unknown product `{sku}`")
```

```python path=reports.py
from events import (BackorderFilled, Backordered, Event, Invoiced, OrderCancelled, OrderPlaced, OrderRejected,
                    ProductAdded, ProductDiscontinued, Restocked, Shipped, WarehouseAdded, event_order,
                    format_event)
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
    """The order report: one line per order, in the order they were placed."""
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
    """What a run of events did, in eight lines."""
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
            case OrderCancelled(released=r):
                cancelled += 1
                released += r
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


def backorder_report(state: State) -> list[str]:
    """The outstanding backorders by SKU, or "no backorders"."""
    skus = sorted({b.sku for b in state.backorders})
    if not skus:
        return ["no backorders"]
    lines: list[str] = []
    for sku in skus:
        waiting = state.backlog(sku)
        units = sum(b.qty for b in waiting)
        lines.append(f"{sku} {state.products[sku].name}: {units} units backordered")
        for b in waiting:
            o = state.orders[b.order]
            lines.append(f"  {b.order} {o.date.iso()} {o.customer}: {b.qty}")
    return lines


def history(events: list[Event], order: str) -> list[str]:
    """The event log lines about one order, in order."""
    return [format_event(e) for e in events if event_order(e) == order]
```
