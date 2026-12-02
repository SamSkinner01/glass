```python path=inventory.py
from dataclasses import dataclass, replace


@dataclass(frozen=True)
class Item:
    """One line of stock."""
    sku: str
    name: str
    quantity: int
    price_cents: int


class StockError(Exception):
    """Why stock couldn't be taken.

    kind is "unknown_sku" (sku is set) or "insufficient" (sku, available and requested are set).
    """

    def __init__(self, kind: str, sku: str, available: int | None = None, requested: int | None = None):
        super().__init__(kind, sku, available, requested)
        self.kind = kind
        self.sku = sku
        self.available = available
        self.requested = requested


def stock_value(items: list[Item]) -> int:
    """The value of all the stock, in cents."""
    total = 0
    for item in items:
        total += item.quantity * item.price_cents
    return total


def take(items: list[Item], sku: str, quantity: int) -> list[Item]:
    """The items after removing `quantity` units of `sku`."""
    item = next((i for i in items if i.sku == sku), None)
    if item is None:
        raise StockError("unknown_sku", sku)
    if item.quantity < quantity:
        raise StockError("insufficient", sku, available=item.quantity, requested=quantity)
    return [replace(i, quantity=i.quantity - quantity) if i.sku == sku else i for i in items]


def low_stock(items: list[Item], threshold: int) -> list[str]:
    """The SKUs of the items with fewer than `threshold` units, in ascending order."""
    return sorted(i.sku for i in items if i.quantity < threshold)


def describe(error: StockError) -> str:
    """A message for the user."""
    if error.kind == "unknown_sku":
        return f"unknown SKU {error.sku}"
    return f"only {error.available} of {error.sku} left, {error.requested} requested"


def format_cents(cents: int) -> str:
    """`cents` as an amount with two decimals, such as "12.05" for 1205."""
    return f"{cents // 100}.{cents % 100:02d}"


def report_lines(items: list[Item]) -> list[str]:
    """One line per item, then the total value."""
    lines = [f"{i.sku} {i.name} x{i.quantity} @ {format_cents(i.price_cents)}" for i in items]
    lines.append(f"total {format_cents(stock_value(items))}")
    return lines


def print_report(items: list[Item]) -> None:
    """Prints the report lines."""
    for line in report_lines(items):
        print(line)
```
