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


def price_line(product: Product, qty: int, ordered: int, billed: int) -> InvoiceLine:
    """Prices `qty` units of `product` from an order line of `ordered` units of which `billed` were
    billed on earlier invoices. With D(n) = discount_percent(ordered) percent of n × price and
    T(n) = the product's tax percent of (n × price - D(n)), both rounded with `percent_of`:
    amount = qty × price, discount = D(billed + qty) - D(billed), tax = T(billed + qty) - T(billed).
    So the invoices of a line add up to the whole line priced at once."""
    percent = discount_percent(ordered)

    def running_discount(units: int) -> int:
        return percent_of(units * product.price, percent)

    def running_tax(units: int) -> int:
        return percent_of(units * product.price - running_discount(units), tax_percent(product.tax))

    total = billed + qty
    return InvoiceLine(sku=product.sku, qty=qty, price=product.price, amount=qty * product.price,
                       discount=running_discount(total) - running_discount(billed),
                       tax=running_tax(total) - running_tax(billed))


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
                 products: dict[str, Product], shipments: int, earlier: list[Invoice]) -> Invoice:
    """The invoice numbered `number` for the `items` shipped to `order` on `date` in `shipments`
    shipments, after the order's `earlier` invoices: one line per item, priced with `price_line`
    for the quantity the order has of its SKU and the units of it the earlier invoices billed. The
    order's first invoice is charged `shipping_for` its net and `shipments`. A later one is charged
    nothing, unless the net of all the order's invoices, this one included, reaches
    FREE_SHIPPING_FROM: then it credits the shipping the earlier invoices charged."""
    lines = [price_line(products[item.sku], item.qty, order.ordered(item.sku),
                        sum(line.qty for i in earlier for line in i.lines if line.sku == item.sku))
             for item in items]
    net = sum(line.amount - line.discount for line in lines)
    if not earlier:
        shipping = shipping_for(net, shipments)
    elif sum(i.subtotal() - i.discount() for i in earlier) + net >= FREE_SHIPPING_FROM:
        shipping = -sum(i.shipping for i in earlier)
    else:
        shipping = 0
    return Invoice(number=number, order=order.id, date=date, lines=lines, shipping=shipping)
