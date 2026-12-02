from dataclasses import replace

from allocation import parcels, plan
from catalog import Product
from commands import AddProduct, AddWarehouse, Cancel, Command, Discontinue, PlaceOrder, Restock
from dates import Date
from errors import FulfillmentError
from events import (BackorderFilled, Backordered, Event, Invoiced, OrderCancelled, OrderPlaced, OrderRejected,
                    ProductAdded, ProductDiscontinued, Restocked, Shipped, WarehouseAdded)
from inventory import Warehouse
from invoices import invoice_number, make_invoice
from orders import Backorder, Order, OrderLine, OrderStatus, Shipment, shipment_id
from store import State


def apply(state: State, command: Command) -> tuple[State, list[Event]]:
    """Applies one command and returns the new state with the events it caused, in order. `state`
    itself is not changed, and nothing changes when the command fails. Raises FulfillmentError.

    - AddProduct: "duplicate_product" when the SKU exists. Adds the product (not discontinued):
      one ProductAdded event.
    - AddWarehouse: "duplicate_warehouse" when the code exists, then "duplicate_priority" (naming
      the warehouse that has it) when the priority is taken. One WarehouseAdded event.
    - Restock: "unknown_warehouse", then "unknown_product", then "discontinued". Adds the quantity
      at the warehouse (one Restocked event), then fills backorders: see `_fill`.
    - PlaceOrder: see `_place`.
    - Discontinue: "unknown_product", then "discontinued" when it already is, then
      "has_backorders". Marks the product discontinued: one ProductDiscontinued event.
    - Cancel: "unknown_order", then "not_cancellable" unless the order is BACKORDERED or
      PARTIALLY_SHIPPED. Releases its backorders and marks it CANCELLED: one OrderCancelled event.
    """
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
            _fill(nxt, events, date, warehouse, sku)
        case PlaceOrder(date=date, order=order, customer=customer, lines=lines):
            return _place(state, date, order, customer, lines)
        case Discontinue(date=date, sku=sku):
            product = state.products.get(sku)
            if product is None:
                raise FulfillmentError("unknown_product", sku=sku)
            if product.discontinued:
                raise FulfillmentError("discontinued", sku=sku)
            waiting = sum(b.qty for b in state.backlog(sku))
            if waiting > 0:
                raise FulfillmentError("has_backorders", sku=sku, units=waiting)
            nxt.products[sku] = replace(product, discontinued=True)
            events.append(ProductDiscontinued(date=date, sku=sku))
        case Cancel(date=date, order=order):
            found = state.orders.get(order)
            if found is None:
                raise FulfillmentError("unknown_order", order=order)
            if found.status not in (OrderStatus.BACKORDERED, OrderStatus.PARTIALLY_SHIPPED):
                raise FulfillmentError("not_cancellable", order=order, status=found.status)
            released = state.backordered_units(order)
            nxt.backorders = [b for b in state.backorders if b.order != order]
            nxt.orders[order] = replace(found, status=OrderStatus.CANCELLED)
            events.append(OrderCancelled(date=date, order=order, released=released))
        case _:
            raise TypeError(f"not a command: {command!r}")
    return nxt, events


def _place(state: State, date: Date, id: str, customer: str, lines: list[OrderLine]) -> tuple[State, list[Event]]:
    """Places an order. "duplicate_order" when the id exists, then "unknown_product" for the first
    line, in line order, whose SKU isn't in the catalog.

    When a line of a discontinued product is short, the order is recorded as REJECTED and nothing
    ships: one OrderRejected event naming the first such line. Otherwise the picks of `plan` leave
    the stock, each short line becomes a backorder, and each parcel becomes a shipment with the
    next shipment id. When anything shipped, one invoice with the next number covers the units
    shipped, with shipping for all the shipments. Events: OrderPlaced, one Backordered per short
    line, one Shipped per shipment, then Invoiced.
    """
    if id in state.orders:
        raise FulfillmentError("duplicate_order", order=id)
    for line in lines:
        if line.sku not in state.products:
            raise FulfillmentError("unknown_product", sku=line.sku)
    nxt = state.copy()
    planned = plan(state.inventory, lines)
    for shortage in planned.short:
        if state.products[shortage.sku].discontinued:
            nxt.orders[id] = Order(id=id, date=date, customer=customer, lines=lines, status=OrderStatus.REJECTED)
            return nxt, [OrderRejected(date=date, order=id, sku=shortage.sku, short=shortage.short)]
    if not planned.short:
        status = OrderStatus.SHIPPED
    elif not planned.picks:
        status = OrderStatus.BACKORDERED
    else:
        status = OrderStatus.PARTIALLY_SHIPPED
    order = Order(id=id, date=date, customer=customer, lines=lines, status=status)
    nxt.orders[id] = order
    events: list[Event] = [OrderPlaced(date=date, order=id, customer=customer, units=order.units())]
    for s in planned.short:
        nxt.add_backorder(Backorder(order=id, date=date, sku=s.sku, qty=s.short))
        events.append(Backordered(date=date, order=id, sku=s.sku, qty=s.short))
    for pick in planned.picks:
        nxt.inventory.take(pick.warehouse, pick.sku, pick.qty)
    boxes = parcels(state.inventory, planned.picks)
    if not boxes:
        return nxt, events
    for parcel in boxes:
        shipment = Shipment(id=shipment_id(len(nxt.shipments) + 1), order=id, warehouse=parcel.warehouse,
                            date=date, items=parcel.items)
        nxt.shipments.append(shipment)
        events.append(Shipped(date=date, shipment=shipment.id, order=id, warehouse=parcel.warehouse,
                              units=shipment.units()))
    items: list[OrderLine] = []
    for line in lines:
        shipped = sum(p.qty for p in planned.picks if p.sku == line.sku)
        if shipped > 0:
            items.append(OrderLine(sku=line.sku, qty=shipped))
    invoice = make_invoice(invoice_number(len(nxt.invoices) + 1), order, date, items, state.products, len(boxes), [])
    nxt.invoices.append(invoice)
    events.append(Invoiced(date=date, invoice=invoice.number, order=id, total=invoice.total()))
    return nxt, events


def _fill(state: State, events: list[Event], date: Date, warehouse: str, sku: str) -> None:
    """Fills backorders of `sku` from what `warehouse` holds of it, after a restock, changing
    `state` and appending to `events`, in two passes. First every backorder, in `backlog` order,
    that the warehouse still holds enough for is filled in full (the others are skipped). Then, if
    the warehouse still holds some, the first backorder still waiting gets all of it. Each fill, in
    the order they happen, is made by `_fill_one`."""
    for waiting in state.backlog(sku):
        if state.inventory.on_hand(warehouse, sku) >= waiting.qty:
            _fill_one(state, events, date, warehouse, waiting, waiting.qty)
    held = state.inventory.on_hand(warehouse, sku)
    still = state.backlog(sku)
    if held > 0 and still:
        _fill_one(state, events, date, warehouse, still[0], held)


def _fill_one(state: State, events: list[Event], date: Date, warehouse: str, waiting: Backorder,
              qty: int) -> None:
    """Ships `qty` units of the backorder `waiting` from `warehouse`: a BackorderFilled event, a
    shipment (Shipped event) and an invoice for it (Invoiced event). Shipping is charged only on an
    order's first invoice, and credited as `make_invoice` says. The order becomes SHIPPED when
    nothing of it is backordered any more, and PARTIALLY_SHIPPED otherwise."""
    sku = waiting.sku
    left = waiting.qty - qty
    state.inventory.take(warehouse, sku, qty)
    state.backorders = [replace(b, qty=left) if b.order == waiting.order and b.sku == sku else b
                        for b in state.backorders]
    state.backorders = [b for b in state.backorders if b.qty > 0]
    events.append(BackorderFilled(date=date, order=waiting.order, sku=sku, qty=qty, left=left))
    item = OrderLine(sku=sku, qty=qty)
    shipment = Shipment(id=shipment_id(len(state.shipments) + 1), order=waiting.order, warehouse=warehouse,
                        date=date, items=[item])
    state.shipments.append(shipment)
    events.append(Shipped(date=date, shipment=shipment.id, order=waiting.order, warehouse=warehouse, units=qty))
    order = state.orders[waiting.order]
    earlier = state.invoices_of(waiting.order)
    invoice = make_invoice(invoice_number(len(state.invoices) + 1), order, date, [item], state.products,
                           1, earlier)
    state.invoices.append(invoice)
    events.append(Invoiced(date=date, invoice=invoice.number, order=waiting.order, total=invoice.total()))
    status = OrderStatus.SHIPPED if state.backordered_units(waiting.order) == 0 else OrderStatus.PARTIALLY_SHIPPED
    state.orders[waiting.order] = replace(order, status=status)
