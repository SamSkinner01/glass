from dataclasses import replace

from allocation import Shortage, parcels, plan
from catalog import Product
from commands import AddProduct, AddWarehouse, Command, Discontinue, PlaceOrder, Restock
from dates import Date
from errors import FulfillmentError
from events import (Event, Invoiced, OrderPlaced, OrderRejected, ProductAdded, ProductDiscontinued, Restocked,
                    Shipped, WarehouseAdded)
from inventory import Warehouse
from invoices import invoice_number, make_invoice
from orders import Order, OrderLine, OrderStatus, Shipment, shipment_id
from store import State


def apply(state: State, command: Command) -> tuple[State, list[Event]]:
    """Applies one command and returns the new state with the events it caused, in order. `state`
    itself is not changed, and nothing changes when the command fails. Raises FulfillmentError.

    - AddProduct: "duplicate_product" when the SKU exists. Adds the product (not discontinued):
      one ProductAdded event.
    - AddWarehouse: "duplicate_warehouse" when the code exists, then "duplicate_priority" (naming
      the warehouse that has it) when the priority is taken. One WarehouseAdded event.
    - Restock: "unknown_warehouse", then "unknown_product", then "discontinued". Adds the quantity
      at the warehouse: one Restocked event.
    - PlaceOrder: see `_place`.
    - Discontinue: "unknown_product", then "discontinued" when it already is. Marks the product
      discontinued: one ProductDiscontinued event.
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
        case PlaceOrder(date=date, order=order, customer=customer, lines=lines):
            return _place(state, date, order, customer, lines)
        case Discontinue(date=date, sku=sku):
            product = state.products.get(sku)
            if product is None:
                raise FulfillmentError("unknown_product", sku=sku)
            if product.discontinued:
                raise FulfillmentError("discontinued", sku=sku)
            nxt.products[sku] = replace(product, discontinued=True)
            events.append(ProductDiscontinued(date=date, sku=sku))
        case _:
            raise TypeError(f"not a command: {command!r}")
    return nxt, events


def _place(state: State, date: Date, id: str, customer: str, lines: list[OrderLine]) -> tuple[State, list[Event]]:
    """Places an order. "duplicate_order" when the id exists, then "unknown_product" for the first
    line, in line order, whose SKU isn't in the catalog.

    When `plan` reports a shortage, the order is recorded as REJECTED and nothing ships: one
    OrderRejected event naming the short line. Otherwise the order is recorded as SHIPPED, the
    picks leave the stock, and each parcel becomes a shipment with the next shipment id, in
    parcel order. One invoice with the next number covers every line, with shipping for all the
    shipments. Events: OrderPlaced, one Shipped per shipment, then Invoiced.
    """
    if id in state.orders:
        raise FulfillmentError("duplicate_order", order=id)
    for line in lines:
        if line.sku not in state.products:
            raise FulfillmentError("unknown_product", sku=line.sku)
    nxt = state.copy()
    picks = plan(state.inventory, lines)
    if isinstance(picks, Shortage):
        nxt.orders[id] = Order(id=id, date=date, customer=customer, lines=lines, status=OrderStatus.REJECTED)
        return nxt, [OrderRejected(date=date, order=id, sku=picks.sku, short=picks.short)]
    order = Order(id=id, date=date, customer=customer, lines=lines, status=OrderStatus.SHIPPED)
    nxt.orders[id] = order
    events: list[Event] = [OrderPlaced(date=date, order=id, customer=customer, units=order.units())]
    for pick in picks:
        nxt.inventory.take(pick.warehouse, pick.sku, pick.qty)
    boxes = parcels(state.inventory, picks)
    for parcel in boxes:
        shipment = Shipment(id=shipment_id(len(nxt.shipments) + 1), order=id, warehouse=parcel.warehouse,
                            date=date, items=parcel.items)
        nxt.shipments.append(shipment)
        events.append(Shipped(date=date, shipment=shipment.id, order=id, warehouse=parcel.warehouse,
                              units=shipment.units()))
    invoice = make_invoice(invoice_number(len(nxt.invoices) + 1), order, date, lines, state.products, len(boxes))
    nxt.invoices.append(invoice)
    events.append(Invoiced(date=date, invoice=invoice.number, order=id, total=invoice.total()))
    return nxt, events
