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
    """Where an order stands. SHIPPED: every unit has shipped. PARTIALLY_SHIPPED: some units have
    shipped and some are backordered. BACKORDERED: nothing has shipped and every unit is
    backordered. REJECTED: refused when it was placed, because a discontinued product was short;
    nothing of it ships. CANCELLED: cancelled while units were backordered."""

    SHIPPED = "shipped"
    PARTIALLY_SHIPPED = "partially_shipped"
    BACKORDERED = "backordered"
    REJECTED = "rejected"
    CANCELLED = "cancelled"


def status_label(status: OrderStatus) -> str:
    """The status as reports write it: "shipped", "partially shipped", "backordered", "rejected"
    or "cancelled"."""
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
    """Units of one order line still waiting for stock. `date` is the order's date."""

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
