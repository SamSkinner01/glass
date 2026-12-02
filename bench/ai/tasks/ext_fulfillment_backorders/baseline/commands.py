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

    Errors, checked in this order: "empty line"; "unknown command `X`"; the argument count,
    "`restock` takes 4 arguments, got 3" or "`order` takes at least 4 arguments, got 3"; then
    each argument from left to right: "invalid SKU `X`", "invalid price `X`" (see
    `parse_price`), "invalid tax class `X`", "invalid warehouse code `X`", "invalid priority
    `X`", "invalid date `X`", "invalid quantity `X`", "invalid order id `X`", "invalid customer
    `X`", "invalid item `X`", and "SKU `X` is ordered twice" for an item whose SKU an earlier
    item of the line names.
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
