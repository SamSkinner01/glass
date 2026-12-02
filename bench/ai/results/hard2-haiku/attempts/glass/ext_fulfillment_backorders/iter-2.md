```glass path=src/invoices.gls
use catalog.{Product, tax_percent}
use dates.{Date}
use money.{percent_of}
use orders.{Order, OrderLine}

/// The shipping charge per shipment an invoice covers, in cents.
pub const SHIPPING_FEE: Int = 500

/// Shipping is free on an invoice whose goods come to at least this much, in cents.
pub const FREE_SHIPPING_FROM: Int = 10000

/// One billed line: `qty` units at `price` cents each. `amount` is qty × price; `discount`
/// and `tax` are in cents.
pub struct InvoiceLine {
    sku: String,
    qty: Int,
    price: Int,
    amount: Int,
    discount: Int,
    tax: Int,
}

/// A bill for goods shipped to one order. `lines` are in the order's line order.
pub struct Invoice {
    number: String,
    order: String,
    date: Date,
    lines: List[InvoiceLine],
    shipping: Int,
}

impl Invoice {
    /// The sum of the lines' amounts.
    pub fn subtotal(self) -> Int {
        self.lines.map(fn(l) => l.amount).sum()
    }

    /// The sum of the lines' discounts.
    pub fn discount(self) -> Int {
        self.lines.map(fn(l) => l.discount).sum()
    }

    /// The sum of the lines' taxes.
    pub fn tax(self) -> Int {
        self.lines.map(fn(l) => l.tax).sum()
    }

    /// What the customer pays: subtotal - discount + tax + shipping.
    pub fn total(self) -> Int {
        self.subtotal() - self.discount() + self.tax() + self.shipping
    }
}

/// The volume discount for a line of `qty` units, in percent: 10 from 100 units, 5 from 20
/// units, otherwise 0.
pub fn discount_percent(qty: Int) -> Int {
    if qty >= 100 { 10 } else if qty >= 20 { 5 } else { 0 }
}

/// The discount on the first `units` units at `rate` percent, for a unit price of `price`.
fn discount_through(price: Int, rate: Int, units: Int) -> Int {
    percent_of(cents: units * price, percent: rate)
}

/// The tax on the first `units` units: `tax` percent of what they cost after the discount.
fn tax_through(price: Int, rate: Int, tax: Int, units: Int) -> Int {
    let net = units * price - discount_through(price: price, rate: rate, units: units)
    percent_of(cents: net, percent: tax)
}

/// Prices `qty` units of an order line of `ordered` units, of which `billed` units were billed
/// on earlier invoices. The discount rate is the one for `ordered`. The discount and tax are the
/// increase of the running totals through `billed + qty` units, so the invoices of a line add up
/// to the whole line billed at once.
pub fn price_line(product: Product, qty: Int, ordered: Int, billed: Int) -> InvoiceLine {
    let rate = discount_percent(ordered)
    let tax = tax_percent(product.tax)
    let amount = qty * product.price
    let discount = discount_through(price: product.price, rate: rate, units: billed + qty) -
        discount_through(price: product.price, rate: rate, units: billed)
    let taxes = tax_through(price: product.price, rate: rate, tax: tax, units: billed + qty) -
        tax_through(price: product.price, rate: rate, tax: tax, units: billed)
    InvoiceLine { sku: product.sku, qty, price: product.price, amount, discount, tax: taxes }
}

/// Prices `items` for `order`: each line with the order's ordered quantity of its SKU, and the
/// units of that SKU already billed on `earlier`, the earlier invoices of the same order.
pub fn price_items(
    products: Map[String, Product],
    order: Order,
    earlier: List[Invoice],
    items: List[OrderLine],
) -> List[InvoiceLine] {
    items.map(fn(item) => {
        let billed = earlier
            .map(fn(inv) => inv.lines.filter(fn(l) => l.sku == item.sku).map(fn(l) => l.qty).sum())
            .sum()
        price_line(
            product: products[item.sku],
            qty: item.qty,
            ordered: order.ordered(item.sku),
            billed: billed,
        )
    })
}

/// The shipping charge for an invoice whose goods (subtotal - discount) come to `net` cents and
/// that covers `shipments` shipments: SHIPPING_FEE per shipment, or 0 when `net` is at least
/// FREE_SHIPPING_FROM.
pub fn shipping_for(net: Int, shipments: Int) -> Int {
    if net >= FREE_SHIPPING_FROM { 0 } else { SHIPPING_FEE * shipments }
}

/// The number of the `n`th invoice: "INV-0001" for 1, "INV-12345" for 12345.
pub fn invoice_number(n: Int) -> String {
    "INV-" + "${n}".pad_left(4, fill: '0')
}

/// The invoice numbered `number` for the `items` shipped to `order` on `date` in `shipments`
/// shipments. `earlier` are the order's earlier invoices. The first invoice of an order pays
/// `shipping_for`. A later one pays nothing, unless the order's goods now reach
/// FREE_SHIPPING_FROM: then it credits the shipping charged before.
pub fn make_invoice(
    number: String,
    order: Order,
    date: Date,
    items: List[OrderLine],
    products: Map[String, Product],
    shipments: Int,
    earlier: List[Invoice],
) -> Invoice {
    let lines = price_items(products: products, order: order, earlier: earlier, items: items)
    let net = lines.map(fn(l) => l.amount - l.discount).sum()
    let shipping = if earlier.is_empty() {
        shipping_for(net: net, shipments: shipments)
    } else {
        let all_net = earlier.map(fn(i) => i.subtotal() - i.discount()).sum() + net
        let earlier_shipping = earlier.map(fn(i) => i.shipping).sum()
        if all_net >= FREE_SHIPPING_FROM {
            0 - earlier_shipping
        } else {
            0
        }
    }
    Invoice { number, order: order.id, date, lines, shipping }
}
```
