from dataclasses import dataclass

from catalog import Product, tax_percent
from dates import Date
from money import percent_of
from orders import Order, OrderLine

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


def price_line(product: Product, qty: int) -> InvoiceLine:
    """Prices `qty` units of `product`: amount = qty × price, discount = discount_percent(qty)
    percent of the amount, tax = the product's tax percent of (amount - discount), both rounded
    with `percent_of`."""
    amount = qty * product.price
    discount = percent_of(amount, discount_percent(qty))
    tax = percent_of(amount - discount, tax_percent(product.tax))
    return InvoiceLine(sku=product.sku, qty=qty, price=product.price, amount=amount, discount=discount, tax=tax)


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


def make_invoice(number: str, order: Order, date: Date, items: list[OrderLine],
                 products: dict[str, Product], shipments: int) -> Invoice:
    """The invoice numbered `number` for the `items` shipped to `order` on `date` in `shipments`
    shipments: one line per item, priced with `price_line`, and shipping from `shipping_for`."""
    lines = [price_line(products[item.sku], item.qty) for item in items]
    net = sum(line.amount - line.discount for line in lines)
    return Invoice(number=number, order=order.id, date=date, lines=lines, shipping=shipping_for(net, shipments))
