from catalog import Product, parse_tax_class, tax_word
from dates import Date, parse_date
from inventory import Warehouse
from invoices import Invoice, invoice_number, price_line
from orders import Backorder, Order, OrderLine, OrderStatus, Shipment, format_items, parse_item, shipment_id
from store import State
from validate import parse_digits, parse_priority, parse_quantity, valid_code, valid_customer, valid_order_id, valid_sku

# The format version `save` writes. `load` reads versions 1 and 2.
VERSION = 2


def save(state: State) -> str:
    """Saves a state as text, one record per line, each line ending with "\\n":

      fulfillment 2                            the header: the format and its version
      product SKU PRICE TAX STATE NAME...      PRICE in cents; STATE `active` or `discontinued`
      warehouse CODE PRIORITY
      stock CODE SKU QTY
      order ID DATE CUSTOMER STATUS ITEMS      STATUS `shipped`, `partial`, `backordered`,
                                               `rejected` or `cancelled`
      shipment ID ORDER CODE DATE ITEMS
      invoice NUMBER ORDER DATE SHIPPING ITEMS SHIPPING in cents
      backorder ORDER SKU QTY

    ITEMS is written by `format_items`; an invoice's ITEMS are its lines' SKUs and quantities.
    The records come in this order: the header; the products in catalog order; the warehouses in
    priority order; a stock record for every SKU a warehouse holds, warehouses in priority order
    and SKUs sorted; the orders in the order they were placed; the shipments, then the invoices,
    oldest first; the backorders, in the order of `backorders`. The event log isn't saved.
    """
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
    """Loads a state that `save` wrote; raises ValueError("line N: message") for the first error.
    The text is split into lines at "\\n" (a "\\r" ending a line is dropped); line numbers count
    every line from 1; blank lines are skipped, and fields are separated by any whitespace.

    The first non-blank line must be the header: "missing header" when it isn't two words, the
    first `fulfillment`; "unsupported version `X`" when the version isn't 1 or 2. A text with no
    header gives "line 1: missing header". Every other line is a record:
    - "unknown record `X`" for an unknown first word; "`backorder` records need version 2" for a
      backorder record in a version 1 file;
    - "`stock` takes 3 fields, got 2" (fields after the first word), or "`product` takes at least
      5 fields, got 4";
    - then the form of each field, from left to right: "invalid SKU `X`", "invalid price `X`" (1
      to 9 digits, at least 1), "invalid tax class `X`", "invalid product state `X`", "invalid
      warehouse code `X`", "invalid priority `X`", "invalid quantity `X`", "invalid order id
      `X`", "invalid date `X`", "invalid customer `X`", "invalid status `X`", "invalid items
      `X`" (one or more `parse_item` items joined by `,`, no SKU twice; a version 1 file only has
      the statuses `shipped` and `rejected`), "invalid shipping `X`"
      (1 to 9 digits); a shipment id or invoice number must be the next in sequence, "expected
      shipment `S-0002`, got `X`" or "expected invoice `INV-0002`, got `X`";
    - then, from left to right, what the fields refer to, which must come on earlier lines:
      "duplicate product `X`", "duplicate warehouse `X`", "duplicate priority N", "duplicate
      order `X`", "unknown warehouse `X`", "unknown product `X`" (the first unknown SKU of the
      items), "unknown order `X`"; and last, for a stock record, "duplicate stock of `SKU` at
      `CODE`", and for a backorder "order `O-1` has no line for `A-100`", then "duplicate
      backorder of `A-100` for `O-1`".

    A loaded invoice's lines are priced again with `price_line`, for the quantity its order has
    of each SKU. A loaded backorder's date is its order's date, and `backorders` is kept sorted
    whatever order the records come in.
    """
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
    match words[1]:
        case "1":
            return 1
        case "2":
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
        case "partial" if version >= 2:
            return OrderStatus.PARTIALLY_SHIPPED
        case "backordered" if version >= 2:
            return OrderStatus.BACKORDERED
        case "cancelled" if version >= 2:
            return OrderStatus.CANCELLED
    return None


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
            shipping = _shipping_field(fields[3], version)
            items = _items_field(fields[4])
            _known_order(state, order)
            _known_products(state, [item.sku for item in items])
            owner = state.orders[order]
            earlier = [line for i in state.invoices_of(order) for line in i.lines]
            lines = [price_line(state.products[item.sku], item.qty, owner.ordered(item.sku),
                                sum(line.qty for line in earlier if line.sku == item.sku))
                     for item in items]
            nxt.invoices.append(Invoice(number=expected, order=order, date=date, lines=lines, shipping=shipping))
        case "backorder":
            if version < 2:
                raise ValueError("`backorder` records need version 2")
            _count(kind, fields, 3)
            order = _order_field(fields[0])
            sku = _sku_field(fields[1])
            qty = _quantity_field(fields[2])
            _known_order(state, order)
            owner = state.orders[order]
            if owner.ordered(sku) == 0:
                raise ValueError(f"order `{order}` has no line for `{sku}`")
            if any(b.order == order and b.sku == sku for b in state.backorders):
                raise ValueError(f"duplicate backorder of `{sku}` for `{order}`")
            nxt.add_backorder(Backorder(order=order, date=owner.date, sku=sku, qty=qty))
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


def _shipping_field(text: str, version: int) -> int:
    """SHIPPING: 1 to 9 digits, or in a version 2 file also `-` and 1 to 9 digits (a credit)."""
    if version >= 2 and text.startswith("-"):
        digits = parse_digits(text[1:])
        if digits is None:
            raise ValueError(f"invalid shipping `{text}`")
        return -digits
    shipping = parse_digits(text)
    if shipping is None:
        raise ValueError(f"invalid shipping `{text}`")
    return shipping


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
