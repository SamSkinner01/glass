```glass path=src/orders.gls
use dates.{Date}
use validate.{parse_quantity, valid_sku}

/// One line of an order, or one item of a shipment: a SKU and a quantity.
pub struct OrderLine {
    sku: String,
    qty: Int,
}

/// Where an order stands. Shipped: every unit has shipped. PartiallyShipped: some units have
/// shipped and some are backordered. Backordered: nothing has shipped and every line is
/// backordered in full. Rejected: it couldn't be filled and a short product is discontinued.
/// Cancelled: its backorders were cancelled.
pub enum OrderStatus {
    Shipped,
    PartiallyShipped,
    Backordered,
    Rejected,
    Cancelled,
}

/// The status as reports write it: "shipped", "partially shipped", "backordered", "rejected"
/// or "cancelled".
pub fn status_label(status: OrderStatus) -> String {
    match status {
        OrderStatus.Shipped => "shipped",
        OrderStatus.PartiallyShipped => "partially shipped",
        OrderStatus.Backordered => "backordered",
        OrderStatus.Rejected => "rejected",
        OrderStatus.Cancelled => "cancelled",
    }
}

/// A customer order. No two lines name the same SKU.
pub struct Order {
    id: String,
    date: Date,
    customer: String,
    lines: List[OrderLine],
    status: OrderStatus,
}

/// `qty` units of `sku` that the order `order` is still waiting for. `date` is the order's date.
pub struct Backorder {
    order: String,
    date: Date,
    sku: String,
    qty: Int,
}

impl Order {
    /// The units ordered, over every line.
    pub fn units(self) -> Int {
        self.lines.map(fn(l) => l.qty).sum()
    }

    /// The quantity ordered of `sku`; 0 when no line names it.
    pub fn ordered(self, sku: String) -> Int {
        match self.lines.find(fn(l) => l.sku == sku) {
            Some(line) => line.qty,
            None => 0,
        }
    }
}

/// Goods that left one warehouse for one order on one day. `items` are in the order's line
/// order.
pub struct Shipment {
    id: String,
    order: String,
    warehouse: String,
    date: Date,
    items: List[OrderLine],
}

impl Shipment {
    /// The units in the shipment.
    pub fn units(self) -> Int {
        self.items.map(fn(l) => l.qty).sum()
    }
}

/// The id of the `n`th shipment: "S-0001" for 1, "S-0042" for 42, "S-12345" for 12345.
pub fn shipment_id(n: Int) -> String {
    "S-" + "${n}".pad_left(4, fill: '0')
}

/// Parses an item written "SKU:QTY", such as "A-100:3": a valid SKU, one `:` and a quantity.
pub fn parse_item(text: String) -> Option[OrderLine] {
    let parts = text.split(":")
    if parts.len() != 2 || !valid_sku(parts[0]) {
        return None
    }
    let qty = parse_quantity(parts[1])?
    Some(OrderLine { sku: parts[0], qty })
}

/// Writes items as saved files do: "A-100:3,B-200:2".
pub fn format_items(items: List[OrderLine]) -> String {
    items.map(fn(l) => "${l.sku}:${l.qty}").join(",")
}
```

```glass path=src/store.gls
use catalog.{Product}
use invoices.{Invoice}
use inventory.{Inventory}
use orders.{Backorder, Order, Shipment}

/// Everything the business knows: the catalog by SKU (in the order products were added), the
/// warehouses and their stock, the orders by id (in the order they were placed), every
/// shipment and invoice in the order they were made, and every outstanding backorder, sorted
/// by date, then order id, then SKU.
pub struct State {
    products: Map[String, Product],
    inventory: Inventory,
    orders: Map[String, Order],
    shipments: List[Shipment],
    invoices: List[Invoice],
    backorders: List[Backorder],
}

impl State {
    /// No products, warehouses, stock, orders, shipments, invoices or backorders.
    pub fn new() -> Self {
        State {
            products: [:],
            inventory: Inventory.empty(),
            orders: [:],
            shipments: [],
            invoices: [],
            backorders: [],
        }
    }

    /// The shipments made for `order`, oldest first.
    pub fn shipments_of(self, order: String) -> List[Shipment] {
        self.shipments.filter(fn(s) => s.order == order)
    }

    /// The invoices made for `order`, oldest first.
    pub fn invoices_of(self, order: String) -> List[Invoice] {
        self.invoices.filter(fn(i) => i.order == order)
    }

    /// The units shipped for `order` so far.
    pub fn shipped_units(self, order: String) -> Int {
        self.shipments_of(order).map(fn(s) => s.units()).sum()
    }

    /// The backorders of `sku`, in fill order.
    pub fn backlog(self, sku: String) -> List[Backorder] {
        self.backorders
            .filter(fn(b) => b.sku == sku)
            .sorted_by(fn(b) => (b.date.key(), b.order))
    }

    /// The units the order `order` still has backordered.
    pub fn backordered_units(self, order: String) -> Int {
        self.backorders.filter(fn(b) => b.order == order).map(fn(b) => b.qty).sum()
    }
}
```

```glass path=src/allocation.gls
use inventory.{Inventory}
use orders.{OrderLine}

/// Part of an order line, taken from one warehouse.
pub struct Pick {
    warehouse: String,
    sku: String,
    qty: Int,
}

/// An order line the warehouses can't fill, and how many units they are short.
pub struct Shortage {
    sku: String,
    short: Int,
}

/// The result of planning an order: what to pick, and what is short, both in line order.
pub struct Plan {
    picks: List[Pick],
    short: List[Shortage],
}

/// What one warehouse ships for an order: the picks taken there, in order-line order.
pub struct Parcel {
    warehouse: String,
    items: List[OrderLine],
}

/// Picks `qty` units of `sku`. When some warehouse holds all of them, they all come from the
/// first such warehouse in priority order. Otherwise the line is split: each warehouse, in
/// priority order, gives as much as it holds until `qty` is covered. The warehouses together
/// must hold at least `qty`.
pub fn pick_line(inventory: Inventory, sku: String, qty: Int) -> List[Pick]
    requires qty > 0, inventory.total(sku) >= qty
{
    let codes = inventory.codes()
    match codes.find(fn(code) => inventory.on_hand(code: code, sku: sku) >= qty) {
        Some(code) => [Pick { warehouse: code, sku, qty }],
        None => {
            var picks: List[Pick] = []
            var left = qty
            for code in codes {
                let take = inventory.on_hand(code: code, sku: sku).min(left)
                if take > 0 {
                    picks.push(Pick { warehouse: code, sku, qty: take })
                    left -= take
                }
            }
            picks
        },
    }
}

/// Plans an order, going through the lines in line order. A line the warehouses hold enough of
/// is picked with `pick_line`. Any other line takes every unit the warehouses hold, one pick
/// per warehouse that holds some, in priority order, and adds a Shortage for the missing units.
pub fn plan(inventory: Inventory, lines: List[OrderLine]) -> Plan {
    var picks: List[Pick] = []
    var short: List[Shortage] = []
    for line in lines {
        let total = inventory.total(line.sku)
        if total >= line.qty {
            picks = picks + pick_line(inventory, sku: line.sku, qty: line.qty)
        } else {
            for code in inventory.codes() {
                let have = inventory.on_hand(code: code, sku: line.sku)
                if have > 0 {
                    picks.push(Pick { warehouse: code, sku: line.sku, qty: have })
                }
            }
            short.push(Shortage { sku: line.sku, short: line.qty - total })
        }
    }
    Plan { picks, short }
}

/// Groups picks into parcels: one per warehouse picked from, in the inventory's priority
/// order, each holding that warehouse's picks in the order they come.
pub fn parcels(inventory: Inventory, picks: List[Pick]) -> List[Parcel] {
    var out: List[Parcel] = []
    for code in inventory.codes() {
        let items = picks.filter(fn(p) => p.warehouse == code)
            .map(fn(p) => OrderLine { sku: p.sku, qty: p.qty })
        if !items.is_empty() {
            out.push(Parcel { warehouse: code, items })
        }
    }
    out
}
```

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

fn discount_of(price: Int, n: Int, percent: Int) -> Int {
    percent_of(cents: n * price, percent: percent)
}

fn tax_of(price: Int, n: Int, discount_rate: Int, tax_rate: Int) -> Int {
    let net = n * price - discount_of(price: price, n: n, percent: discount_rate)
    percent_of(cents: net, percent: tax_rate)
}

/// Prices `qty` units of an order line of `ordered` units, of which `billed` units were already
/// billed on earlier invoices, so that the invoices of a line add up to the whole line billed at
/// once. The discount rate is that of `ordered`; with D(n) the discount on n units and T(n) the
/// tax on n units, discount = D(billed + qty) - D(billed) and tax = T(billed + qty) - T(billed).
pub fn price_line(product: Product, qty: Int, ordered: Int, billed: Int) -> InvoiceLine {
    let rate = discount_percent(ordered)
    let tax_rate = tax_percent(product.tax)
    let price = product.price
    let amount = qty * price
    let discount = discount_of(price: price, n: billed + qty, percent: rate) -
        discount_of(price: price, n: billed, percent: rate)
    let tax = tax_of(price: price, n: billed + qty, discount_rate: rate, tax_rate: tax_rate) -
        tax_of(price: price, n: billed, discount_rate: rate, tax_rate: tax_rate)
    InvoiceLine { sku: product.sku, qty, price, amount, discount, tax }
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

/// Prices `items` of `order`, each with `price_line` for the order's ordered quantity of the
/// SKU and the units of it already billed on `earlier`, the order's earlier invoices.
pub fn price_items(
    order: Order,
    items: List[OrderLine],
    products: Map[String, Product],
    earlier: List[Invoice],
) -> List[InvoiceLine] {
    items.map(fn(item) => {
        let before = earlier.map(fn(i) => i.lines.filter(fn(l) => l.sku == item.sku).map(fn(l) => l.qty).sum()).sum()
        price_line(
            products[item.sku],
            qty: item.qty,
            ordered: order.ordered(item.sku),
            billed: before,
        )
    })
}

/// The invoice numbered `number` for the `items` shipped to `order` on `date` in `shipments`
/// shipments, after the order's `earlier` invoices. The order's first invoice is charged
/// `shipping_for`. A later invoice is charged nothing, unless the net of all the order's
/// invoices, this one included, reaches FREE_SHIPPING_FROM: then its shipping is minus the sum
/// of the shipping of the earlier invoices.
pub fn bill(
    number: String,
    order: Order,
    date: Date,
    items: List[OrderLine],
    products: Map[String, Product],
    earlier: List[Invoice],
    shipments: Int,
) -> Invoice {
    let lines = price_items(order: order, items: items, products: products, earlier: earlier)
    let net = lines.map(fn(l) => l.amount - l.discount).sum()
    var shipping = 0
    if earlier.is_empty() {
        shipping = shipping_for(net: net, shipments: shipments)
    } else {
        let before = earlier.map(fn(i) => i.subtotal() - i.discount()).sum()
        if before + net >= FREE_SHIPPING_FROM {
            shipping = 0 - earlier.map(fn(i) => i.shipping).sum()
        }
    }
    Invoice { number, order: order.id, date, lines, shipping }
}

/// The first invoice of `order`, numbered `number`, for the `items` shipped on `date` in
/// `shipments` shipments.
pub fn make_invoice(
    number: String,
    order: Order,
    date: Date,
    items: List[OrderLine],
    products: Map[String, Product],
    shipments: Int,
) -> Invoice {
    bill(
        number: number,
        order: order,
        date: date,
        items: items,
        products: products,
        earlier: [],
        shipments: shipments,
    )
}
```

```glass path=src/errors.gls
use orders.{OrderStatus, status_label}

/// Why a command can't be applied.
pub enum FulfillmentError {
    DuplicateProduct(sku: String),
    UnknownProduct(sku: String),
    DuplicateWarehouse(code: String),
    DuplicatePriority(priority: Int, code: String),
    UnknownWarehouse(code: String),
    DuplicateOrder(order: String),
    Discontinued(sku: String),
    UnknownOrder(order: String),
    NotCancellable(order: String, status: OrderStatus),
    HasBackorders(sku: String, units: Int),
}

/// A message for people:
///   DuplicateProduct    "product `A-100` already exists"
///   UnknownProduct      "unknown product `A-100`"
///   DuplicateWarehouse  "warehouse `EAST` already exists"
///   DuplicatePriority   "priority 1 is already used by `EAST`"
///   UnknownWarehouse    "unknown warehouse `EAST`"
///   DuplicateOrder      "order `O-1` already exists"
///   Discontinued        "product `A-100` is discontinued"
///   UnknownOrder        "unknown order `O-1`"
///   NotCancellable      "order `O-1` is shipped and can't be cancelled"
///   HasBackorders       "product `A-100` has 6 backordered units"
pub fn explain(error: FulfillmentError) -> String {
    match error {
        FulfillmentError.DuplicateProduct(sku) => "product `${sku}` already exists",
        FulfillmentError.UnknownProduct(sku) => "unknown product `${sku}`",
        FulfillmentError.DuplicateWarehouse(code) => "warehouse `${code}` already exists",
        FulfillmentError.DuplicatePriority(priority, code) => {
            "priority ${priority} is already used by `${code}`"
        },
        FulfillmentError.UnknownWarehouse(code) => "unknown warehouse `${code}`",
        FulfillmentError.DuplicateOrder(order) => "order `${order}` already exists",
        FulfillmentError.Discontinued(sku) => "product `${sku}` is discontinued",
        FulfillmentError.UnknownOrder(order) => "unknown order `${order}`",
        FulfillmentError.NotCancellable(order, status) => {
            "order `${order}` is ${status_label(status)} and can't be cancelled"
        },
        FulfillmentError.HasBackorders(sku, units) => {
            "product `${sku}` has ${units} backordered units"
        },
    }
}
```

```glass path=src/events.gls
use dates.{Date}
use money.{format_cents}

/// Something that happened, as recorded in the event log.
pub enum Event {
    ProductAdded(sku: String, name: String),
    WarehouseAdded(code: String, priority: Int),
    Restocked(date: Date, warehouse: String, sku: String, qty: Int),
    OrderPlaced(date: Date, order: String, customer: String, units: Int),
    OrderRejected(date: Date, order: String, sku: String, short: Int),
    Shipped(date: Date, shipment: String, order: String, warehouse: String, units: Int),
    Invoiced(date: Date, invoice: String, order: String, total: Int),
    ProductDiscontinued(date: Date, sku: String),
    Backordered(date: Date, order: String, sku: String, qty: Int),
    BackorderFilled(date: Date, order: String, sku: String, qty: Int, left: Int),
    OrderCancelled(date: Date, order: String, released: Int),
}

/// One event log line:
///   "product A-100 added: Blue widget"
///   "warehouse EAST added with priority 1"
///   "2026-03-01 restocked 50 x A-100 at EAST"
///   "2026-03-02 order O-1 placed by acme: 5 units"
///   "2026-03-02 order O-1 rejected: 3 x A-100 short"
///   "2026-03-02 shipment S-0001 for O-1 from EAST: 5 units"
///   "2026-03-02 invoice INV-0001 for O-1: 1,234.56" (the total, as format_cents writes it)
///   "2026-03-03 product A-100 discontinued"
///   "2026-03-02 order O-1 backordered 6 x A-100"
///   "2026-03-05 order O-1 filled 3 x A-100 from backorder, 3 left"
///   "2026-03-06 order O-1 cancelled, 3 backordered units released"
pub fn format_event(event: Event) -> String {
    match event {
        Event.ProductAdded(sku, name) => "product ${sku} added: ${name}",
        Event.WarehouseAdded(code, priority) => "warehouse ${code} added with priority ${priority}",
        Event.Restocked(date, warehouse, sku, qty) => {
            "${date.iso()} restocked ${qty} x ${sku} at ${warehouse}"
        },
        Event.OrderPlaced(date, order, customer, units) => {
            "${date.iso()} order ${order} placed by ${customer}: ${units} units"
        },
        Event.OrderRejected(date, order, sku, short) => {
            "${date.iso()} order ${order} rejected: ${short} x ${sku} short"
        },
        Event.Shipped(date, shipment, order, warehouse, units) => {
            "${date.iso()} shipment ${shipment} for ${order} from ${warehouse}: ${units} units"
        },
        Event.Invoiced(date, invoice, order, total) => {
            "${date.iso()} invoice ${invoice} for ${order}: ${format_cents(total)}"
        },
        Event.ProductDiscontinued(date, sku) => "${date.iso()} product ${sku} discontinued",
        Event.Backordered(date, order, sku, qty) => {
            "${date.iso()} order ${order} backordered ${qty} x ${sku}"
        },
        Event.BackorderFilled(date, order, sku, qty, left) => {
            "${date.iso()} order ${order} filled ${qty} x ${sku} from backorder, ${left} left"
        },
        Event.OrderCancelled(date, order, released) => {
            "${date.iso()} order ${order} cancelled, ${released} backordered units released"
        },
    }
}

/// The order an event is about, if it is about one.
pub fn event_order(event: Event) -> Option[String] {
    match event {
        Event.OrderPlaced(order, ..) => Some(order),
        Event.OrderRejected(order, ..) => Some(order),
        Event.Shipped(order, ..) => Some(order),
        Event.Invoiced(order, ..) => Some(order),
        Event.Backordered(order, ..) => Some(order),
        Event.BackorderFilled(order, ..) => Some(order),
        Event.OrderCancelled(order, ..) => Some(order),
        Event.ProductAdded(..) => None,
        Event.WarehouseAdded(..) => None,
        Event.Restocked(..) => None,
        Event.ProductDiscontinued(..) => None,
    }
}
```

```glass path=src/commands.gls
use catalog.{TaxClass, parse_tax_class}
use dates.{Date, parse_date}
use money.{parse_price}
use orders.{OrderLine, parse_item}
use validate.{parse_priority, parse_quantity, valid_code, valid_customer, valid_order_id, valid_sku}

/// One line of a script: something to do.
pub enum Command {
    AddProduct(sku: String, name: String, price: Int, tax: TaxClass),
    AddWarehouse(code: String, priority: Int),
    Restock(date: Date, warehouse: String, sku: String, qty: Int),
    PlaceOrder(date: Date, order: String, customer: String, lines: List[OrderLine]),
    Discontinue(date: Date, sku: String),
    Cancel(date: Date, order: String),
}

/// The date a command carries; `product` and `warehouse` lines have none.
pub fn command_date(command: Command) -> Option[Date] {
    match command {
        Command.AddProduct(..) => None,
        Command.AddWarehouse(..) => None,
        Command.Restock(date, ..) => Some(date),
        Command.PlaceOrder(date, ..) => Some(date),
        Command.Discontinue(date, ..) => Some(date),
        Command.Cancel(date, ..) => Some(date),
    }
}

/// Parses one script line: a command word and its arguments, separated by any whitespace.
///
///   product SKU PRICE TAX NAME...       NAME is the remaining words, joined by single spaces
///   warehouse CODE PRIORITY
///   restock DATE WAREHOUSE SKU QTY
///   order DATE ORDER CUSTOMER ITEM...   each ITEM is SKU:QTY
///   discontinue DATE SKU
///   cancel DATE ORDER
///
/// Errors, checked in this order: "empty line"; "unknown command `X`"; the argument count,
/// "`restock` takes 4 arguments, got 3" or "`order` takes at least 4 arguments, got 3"; then
/// each argument from left to right: "invalid SKU `X`", "invalid price `X`" (see
/// `parse_price`), "invalid tax class `X`", "invalid warehouse code `X`", "invalid priority
/// `X`", "invalid date `X`", "invalid quantity `X`", "invalid order id `X`", "invalid customer
/// `X`", "invalid item `X`", and "SKU `X` is ordered twice" for an item whose SKU an earlier
/// item of the line names.
pub fn parse_command(line: String) -> Result[Command, String] {
    let words = line.split_whitespace()
    if words.is_empty() {
        return Err("empty line")
    }
    let verb = words[0]
    let args = words.skip(1)
    match verb {
        "product" => {
            at_least(verb, args: args, count: 4)?
            let sku = sku(args[0])?
            let price = parse_price(args[1]).ok_or("invalid price `${args[1]}`")?
            let tax = parse_tax_class(args[2]).ok_or("invalid tax class `${args[2]}`")?
            let name = args.skip(3).join(" ")
            Ok(Command.AddProduct(sku: sku, name: name, price: price, tax: tax))
        },
        "warehouse" => {
            exactly(verb, args: args, count: 2)?
            let code = code(args[0])?
            let priority = parse_priority(args[1]).ok_or("invalid priority `${args[1]}`")?
            Ok(Command.AddWarehouse(code: code, priority: priority))
        },
        "restock" => {
            exactly(verb, args: args, count: 4)?
            let date = date(args[0])?
            let warehouse = code(args[1])?
            let sku = sku(args[2])?
            let qty = parse_quantity(args[3]).ok_or("invalid quantity `${args[3]}`")?
            Ok(Command.Restock(date: date, warehouse: warehouse, sku: sku, qty: qty))
        },
        "order" => {
            at_least(verb, args: args, count: 4)?
            let date = date(args[0])?
            let order = order_id(args[1])?
            if !valid_customer(args[2]) {
                return Err("invalid customer `${args[2]}`")
            }
            let lines = items(args.skip(3))?
            Ok(Command.PlaceOrder(date: date, order: order, customer: args[2], lines: lines))
        },
        "discontinue" => {
            exactly(verb, args: args, count: 2)?
            let date = date(args[0])?
            let sku = sku(args[1])?
            Ok(Command.Discontinue(date: date, sku: sku))
        },
        "cancel" => {
            exactly(verb, args: args, count: 2)?
            let date = date(args[0])?
            let order = order_id(args[1])?
            Ok(Command.Cancel(date: date, order: order))
        },
        other => Err("unknown command `${other}`"),
    }
}

fn exactly(verb: String, args: List[String], count: Int) -> Result[(), String] {
    if args.len() != count {
        return Err("`${verb}` takes ${count} arguments, got ${args.len()}")
    }
    Ok(())
}

fn at_least(verb: String, args: List[String], count: Int) -> Result[(), String] {
    if args.len() < count {
        return Err("`${verb}` takes at least ${count} arguments, got ${args.len()}")
    }
    Ok(())
}

fn sku(text: String) -> Result[String, String] {
    if !valid_sku(text) {
        return Err("invalid SKU `${text}`")
    }
    Ok(text)
}

fn code(text: String) -> Result[String, String] {
    if !valid_code(text) {
        return Err("invalid warehouse code `${text}`")
    }
    Ok(text)
}

fn order_id(text: String) -> Result[String, String] {
    if !valid_order_id(text) {
        return Err("invalid order id `${text}`")
    }
    Ok(text)
}

fn date(text: String) -> Result[Date, String] {
    parse_date(text).ok_or("invalid date `${text}`")
}

fn items(words: List[String]) -> Result[List[OrderLine], String] {
    var lines: List[OrderLine] = []
    for word in words {
        let line = parse_item(word).ok_or("invalid item `${word}`")?
        if lines.any(fn(l) => l.sku == line.sku) {
            return Err("SKU `${line.sku}` is ordered twice")
        }
        lines.push(line)
    }
    Ok(lines)
}
```

```glass path=src/engine.gls
use allocation.{parcels, plan}
use catalog.{Product}
use commands.{Command}
use dates.{Date}
use errors.{FulfillmentError}
use events.{Event}
use inventory.{Warehouse}
use invoices.{bill, invoice_number}
use orders.{Backorder, Order, OrderLine, OrderStatus, Shipment, shipment_id}
use store.{State}

/// Applies one command and returns the new state with the events it caused, in order. `state`
/// itself is not changed, and nothing changes when the command fails.
///
/// - AddProduct: DuplicateProduct when the SKU exists. Adds the product (not discontinued):
///   one ProductAdded event.
/// - AddWarehouse: DuplicateWarehouse when the code exists, then DuplicatePriority (naming the
///   warehouse that has it) when the priority is taken. One WarehouseAdded event.
/// - Restock: UnknownWarehouse, then UnknownProduct, then Discontinued. Adds the quantity at
///   the warehouse: one Restocked event, then the backorders of the SKU are filled (see `fill`).
/// - PlaceOrder: see `place`.
/// - Discontinue: UnknownProduct, then Discontinued when it already is, then HasBackorders
///   when the product has backorders. Marks the product discontinued: one ProductDiscontinued
///   event.
/// - Cancel: UnknownOrder, then NotCancellable unless the order is Backordered or
///   PartiallyShipped. Removes the order's backorders and marks it Cancelled: one OrderCancelled
///   event.
pub fn apply(state: State, command: Command) -> Result[(State, List[Event]), FulfillmentError] {
    var next = state
    var events: List[Event] = []
    match command {
        Command.AddProduct(sku, name, price, tax) => {
            if state.products.contains_key(sku) {
                return Err(FulfillmentError.DuplicateProduct(sku: sku))
            }
            next.products[sku] = Product { sku, name, price, tax, discontinued: false }
            events.push(Event.ProductAdded(sku: sku, name: name))
        },
        Command.AddWarehouse(code, priority) => {
            if state.inventory.has_warehouse(code) {
                return Err(FulfillmentError.DuplicateWarehouse(code: code))
            }
            match state.inventory.priority_owner(priority) {
                Some(owner) => {
                    return Err(FulfillmentError.DuplicatePriority(priority: priority, code: owner))
                },
                None => {},
            }
            next.inventory.add_warehouse(Warehouse { code, priority })
            events.push(Event.WarehouseAdded(code: code, priority: priority))
        },
        Command.Restock(date, warehouse, sku, qty) => {
            if !state.inventory.has_warehouse(warehouse) {
                return Err(FulfillmentError.UnknownWarehouse(code: warehouse))
            }
            let product = state.products.get(sku).ok_or(FulfillmentError.UnknownProduct(sku: sku))?
            if product.discontinued {
                return Err(FulfillmentError.Discontinued(sku: sku))
            }
            next.inventory.put(code: warehouse, sku: sku, qty: qty)
            events.push(Event.Restocked(date: date, warehouse: warehouse, sku: sku, qty: qty))
            let filled = fill(next, date: date, warehouse: warehouse, sku: sku)
            next = filled.0
            events = events + filled.1
        },
        Command.PlaceOrder(date, order, customer, lines) => {
            return place(state, date: date, id: order, customer: customer, lines: lines)
        },
        Command.Discontinue(date, sku) => {
            let product = state.products.get(sku).ok_or(FulfillmentError.UnknownProduct(sku: sku))?
            if product.discontinued {
                return Err(FulfillmentError.Discontinued(sku: sku))
            }
            let units = state.backorders.filter(fn(b) => b.sku == sku).map(fn(b) => b.qty).sum()
            if units > 0 {
                return Err(FulfillmentError.HasBackorders(sku: sku, units: units))
            }
            next.products[sku] = Product {
                sku,
                name: product.name,
                price: product.price,
                tax: product.tax,
                discontinued: true,
            }
            events.push(Event.ProductDiscontinued(date: date, sku: sku))
        },
        Command.Cancel(date, order) => {
            let found = state.orders.get(order).ok_or(FulfillmentError.UnknownOrder(order: order))?
            if found.status != OrderStatus.Backordered && found.status != OrderStatus.PartiallyShipped {
                return Err(FulfillmentError.NotCancellable(order: order, status: found.status))
            }
            let released = state.backordered_units(order)
            next.backorders = state.backorders.filter(fn(b) => b.order != order)
            next.orders[order] = Order {
                id: found.id,
                date: found.date,
                customer: found.customer,
                lines: found.lines,
                status: OrderStatus.Cancelled,
            }
            events.push(Event.OrderCancelled(date: date, order: order, released: released))
        },
    }
    Ok((next, events))
}

/// Fills the backorders of `sku` from what `warehouse` now holds of it, in two passes: whole
/// fills in fill order (a backorder it doesn't hold enough for is skipped), then one partial
/// fill of the first backorder still waiting, with everything the warehouse still holds.
fn fill(state: State, date: Date, warehouse: String, sku: String) -> (State, List[Event]) {
    var next = state
    var events: List[Event] = []
    for b in state.backlog(sku) {
        if next.inventory.on_hand(code: warehouse, sku: sku) >= b.qty {
            let step = ship_fill(next, date: date, warehouse: warehouse, b: b, units: b.qty)
            next = step.0
            events = events + step.1
        }
    }
    let held = next.inventory.on_hand(code: warehouse, sku: sku)
    if held > 0 {
        match next.backlog(sku).first() {
            Some(b) => {
                let step = ship_fill(next, date: date, warehouse: warehouse, b: b, units: held)
                next = step.0
                events = events + step.1
            },
            None => {},
        }
    }
    let out = (next, events)
    out
}

/// Ships `units` of the backorder `b` from `warehouse`: the stock leaves, the backorder shrinks
/// or goes away, one shipment and one invoice are made, and the order's status follows.
fn ship_fill(
    state: State,
    date: Date,
    warehouse: String,
    b: Backorder,
    units: Int,
) -> (State, List[Event]) {
    var next = state
    let order = state.orders[b.order]
    next.inventory.take(code: warehouse, sku: b.sku, qty: units)
    let left = b.qty - units
    var rest: List[Backorder] = []
    for x in state.backorders {
        if x.order == b.order && x.sku == b.sku {
            if left > 0 {
                rest.push(Backorder { order: x.order, date: x.date, sku: x.sku, qty: left })
            }
        } else {
            rest.push(x)
        }
    }
    next.backorders = rest
    let item = OrderLine { sku: b.sku, qty: units }
    let shipment = Shipment {
        id: shipment_id(state.shipments.len() + 1),
        order: b.order,
        warehouse,
        date,
        items: [item],
    }
    next.shipments.push(shipment)
    let invoice = bill(
        number: invoice_number(state.invoices.len() + 1),
        order: order,
        date: date,
        items: [item],
        products: state.products,
        earlier: state.invoices_of(b.order),
        shipments: 1,
    )
    next.invoices.push(invoice)
    let status = if next.backordered_units(b.order) == 0 {
        OrderStatus.Shipped
    } else {
        OrderStatus.PartiallyShipped
    }
    next.orders[b.order] = Order {
        id: order.id,
        date: order.date,
        customer: order.customer,
        lines: order.lines,
        status,
    }
    let events = [
        Event.BackorderFilled(
            date: date,
            order: b.order,
            sku: b.sku,
            qty: units,
            left: left,
        ),
        Event.Shipped(
            date: date,
            shipment: shipment.id,
            order: b.order,
            warehouse: warehouse,
            units: units,
        ),
        Event.Invoiced(date: date, invoice: invoice.number, order: b.order, total: invoice.total()),
    ]
    let out = (next, events)
    out
}

/// Places an order. DuplicateOrder when the id exists, then UnknownProduct for the first line,
/// in line order, whose SKU isn't in the catalog.
///
/// When a line of a discontinued product is short, the order is recorded as Rejected and
/// nothing else changes: one OrderRejected event naming the first such line. Otherwise the
/// order is recorded as Shipped (nothing short), Backordered (nothing picked) or
/// PartiallyShipped, the picks leave the stock, each shortage becomes a backorder, and each
/// parcel becomes a shipment with the next shipment id, in parcel order. When something
/// shipped, one invoice with the next number covers the lines that shipped. Events:
/// OrderPlaced, one Backordered per short line, one Shipped per shipment, then Invoiced.
fn place(
    state: State,
    date: Date,
    id: String,
    customer: String,
    lines: List[OrderLine],
) -> Result[(State, List[Event]), FulfillmentError] {
    if state.orders.contains_key(id) {
        return Err(FulfillmentError.DuplicateOrder(order: id))
    }
    for line in lines {
        if !state.products.contains_key(line.sku) {
            return Err(FulfillmentError.UnknownProduct(sku: line.sku))
        }
    }
    var next = state
    let planned = plan(state.inventory, lines: lines)
    for s in planned.short {
        if state.products[s.sku].discontinued {
            let rejected = Order { id, date, customer, lines, status: OrderStatus.Rejected }
            next.orders[id] = rejected
            let event = Event.OrderRejected(date: date, order: id, sku: s.sku, short: s.short)
            return Ok((next, [event]))
        }
    }
    let status = if planned.short.is_empty() {
        OrderStatus.Shipped
    } else if planned.picks.is_empty() {
        OrderStatus.Backordered
    } else {
        OrderStatus.PartiallyShipped
    }
    let order = Order { id, date, customer, lines, status }
    next.orders[id] = order
    var events = [
        Event.OrderPlaced(date: date, order: id, customer: customer, units: order.units()),
    ]
    var created: List[Backorder] = []
    for s in planned.short {
        created.push(Backorder { order: id, date, sku: s.sku, qty: s.short })
        events.push(Event.Backordered(date: date, order: id, sku: s.sku, qty: s.short))
    }
    next.backorders = (state.backorders + created).sorted_by(fn(b) => (b.date.key(), b.order, b.sku))
    for pick in planned.picks {
        next.inventory.take(code: pick.warehouse, sku: pick.sku, qty: pick.qty)
    }
    let boxes = parcels(state.inventory, picks: planned.picks)
    for parcel in boxes {
        let shipment = Shipment {
            id: shipment_id(next.shipments.len() + 1),
            order: id,
            warehouse: parcel.warehouse,
            date,
            items: parcel.items,
        }
        next.shipments.push(shipment)
        events.push(
            Event.Shipped(
                date: date,
                shipment: shipment.id,
                order: id,
                warehouse: parcel.warehouse,
                units: shipment.units(),
            ),
        )
    }
    if !boxes.is_empty() {
        let items = lines
            .map(fn(l) => OrderLine {
                sku: l.sku,
                qty: planned.picks.filter(fn(p) => p.sku == l.sku).map(fn(p) => p.qty).sum(),
            })
            .filter(fn(l) => l.qty > 0)
        let invoice = bill(
            number: invoice_number(next.invoices.len() + 1),
            order: order,
            date: date,
            items: items,
            products: state.products,
            earlier: [],
            shipments: boxes.len(),
        )
        next.invoices.push(invoice)
        events.push(
            Event.Invoiced(date: date, invoice: invoice.number, order: id, total: invoice.total()),
        )
    }
    Ok((next, events))
}
```

```glass path=src/persist.gls
use catalog.{Product, parse_tax_class, tax_word}
use dates.{Date, parse_date}
use invoices.{Invoice, invoice_number, price_items}
use inventory.{Warehouse}
use orders.{
    Backorder,
    Order,
    OrderLine,
    OrderStatus,
    Shipment,
    format_items,
    parse_item,
    shipment_id,
}
use store.{State}
use validate.{
    parse_digits,
    parse_priority,
    parse_quantity,
    valid_code,
    valid_customer,
    valid_order_id,
    valid_sku,
}

/// The format version `save` writes.
pub const VERSION: Int = 2

/// Saves a state as text, one record per line, each line ending with "\n":
///
///   fulfillment 2                            the header: the format and its version
///   product SKU PRICE TAX STATE NAME...      PRICE in cents; STATE `active` or `discontinued`
///   warehouse CODE PRIORITY
///   stock CODE SKU QTY
///   order ID DATE CUSTOMER STATUS ITEMS      STATUS `shipped`, `partial`, `backordered`,
///                                            `rejected` or `cancelled`
///   shipment ID ORDER CODE DATE ITEMS
///   invoice NUMBER ORDER DATE SHIPPING ITEMS SHIPPING in cents, negative for a credit
///   backorder ORDER SKU QTY
///
/// ITEMS is written by `format_items`; an invoice's ITEMS are its lines' SKUs and quantities.
/// The records come in this order: the header; the products in catalog order; the warehouses
/// in priority order; a stock record for every SKU a warehouse holds, warehouses in priority
/// order and SKUs sorted; the orders in the order they were placed; the shipments, then the
/// invoices, oldest first; then the backorders, in the order of `state.backorders`. The event
/// log isn't saved.
pub fn save(state: State) -> String {
    var out = ["fulfillment ${VERSION}"]
    for p in state.products.values() {
        let status = if p.discontinued { "discontinued" } else { "active" }
        out.push("product ${p.sku} ${p.price} ${tax_word(p.tax)} ${status} ${p.name}")
    }
    for w in state.inventory.warehouses {
        out.push("warehouse ${w.code} ${w.priority}")
    }
    for code in state.inventory.codes() {
        for sku in state.inventory.skus_at(code) {
            out.push("stock ${code} ${sku} ${state.inventory.on_hand(code: code, sku: sku)}")
        }
    }
    for o in state.orders.values() {
        let fields = "${o.id} ${o.date.iso()} ${o.customer} ${status_word(o.status)}"
        out.push("order ${fields} ${format_items(o.lines)}")
    }
    for s in state.shipments {
        out.push(
            "shipment ${s.id} ${s.order} ${s.warehouse} ${s.date.iso()} ${format_items(s.items)}",
        )
    }
    for i in state.invoices {
        let items = i.lines.map(fn(l) => OrderLine { sku: l.sku, qty: l.qty })
        out.push(
            "invoice ${i.number} ${i.order} ${i.date.iso()} ${i.shipping} ${format_items(items)}",
        )
    }
    for b in state.backorders {
        out.push("backorder ${b.order} ${b.sku} ${b.qty}")
    }
    out.join("\n") + "\n"
}

/// Loads a state that `save` wrote, in version 1 or 2. Line numbers count every line from 1;
/// blank lines are skipped, and fields are separated by any whitespace. The first error gives
/// "line N: message".
///
/// The first non-blank line must be the header: "missing header" when it isn't two words, the
/// first `fulfillment`; "unsupported version `X`" when the version isn't 1 or 2. A text with no
/// header gives "line 1: missing header". Every other line is a record:
/// - "unknown record `X`" for an unknown first word;
/// - "`stock` takes 3 fields, got 2" (fields after the first word), or "`product` takes at
///   least 5 fields, got 4";
/// - then the form of each field, from left to right: "invalid SKU `X`", "invalid price `X`"
///   (1 to 9 digits, at least 1), "invalid tax class `X`", "invalid product state `X`",
///   "invalid warehouse code `X`", "invalid priority `X`", "invalid quantity `X`", "invalid
///   order id `X`", "invalid date `X`", "invalid customer `X`", "invalid status `X`", "invalid
///   items `X`" (one or more `parse_item` items joined by `,`, no SKU twice), "invalid shipping
///   `X`" (1 to 9 digits, and in version 2 also a `-` and then 1 to 9 digits); a shipment id or
///   invoice number must be the next in sequence,
///   "expected shipment `S-0002`, got `X`" or "expected invoice `INV-0002`, got `X`";
/// - then, from left to right, what the fields refer to, which must come on earlier lines:
///   "duplicate product `X`", "duplicate warehouse `X`", "duplicate priority N", "duplicate
///   stock of `SKU` at `CODE`", "duplicate order `X`", "unknown warehouse `X`", "unknown
///   product `X`" (the first unknown SKU of the items), "unknown order `X`".
///
/// In version 1 the only statuses are `shipped` and `rejected`, and a `backorder` record gives
/// "`backorder` records need version 2" before any other check of its line.
///
/// A loaded invoice's lines are priced again with `price_line` for the order's ordered quantity
/// and the units already billed on the order's earlier invoices.
pub fn load(text: String) -> Result[State, String] {
    var state = State.new()
    var header = false
    var version = 0
    for (i, raw) in text.lines().enumerate() {
        let words = raw.split_whitespace()
        if words.is_empty() {
            continue
        }
        let at = "line ${i + 1}"
        if header {
            state = read_record(state, version: version, words: words).map_err(fn(e) => "${at}: ${e}")?
        } else {
            version = check_header(words).map_err(fn(e) => "${at}: ${e}")?
            header = true
        }
    }
    if !header {
        return Err("line 1: missing header")
    }
    Ok(state)
}

fn check_header(words: List[String]) -> Result[Int, String] {
    if words.len() != 2 || words[0] != "fulfillment" {
        return Err("missing header")
    }
    match words[1] {
        "1" => Ok(1),
        "2" => Ok(2),
        other => Err("unsupported version `${other}`"),
    }
}

fn status_word(status: OrderStatus) -> String {
    match status {
        OrderStatus.Shipped => "shipped",
        OrderStatus.PartiallyShipped => "partial",
        OrderStatus.Backordered => "backordered",
        OrderStatus.Rejected => "rejected",
        OrderStatus.Cancelled => "cancelled",
    }
}

fn parse_status(version: Int, word: String) -> Option[OrderStatus] {
    match word {
        "shipped" => Some(OrderStatus.Shipped),
        "rejected" => Some(OrderStatus.Rejected),
        "partial" => if version >= 2 { Some(OrderStatus.PartiallyShipped) } else { None },
        "backordered" => if version >= 2 { Some(OrderStatus.Backordered) } else { None },
        "cancelled" => if version >= 2 { Some(OrderStatus.Cancelled) } else { None },
        _ => None,
    }
}

fn shipping_field(version: Int, text: String) -> Option[Int] {
    if version >= 2 && text.starts_with("-") {
        let n = parse_digits(text.slice(start: 1, end: text.len()))?
        return Some(0 - n)
    }
    parse_digits(text)
}

fn read_record(state: State, version: Int, words: List[String]) -> Result[State, String] {
    let kind = words[0]
    let fields = words.skip(1)
    var next = state
    match kind {
        "product" => {
            if fields.len() < 5 {
                return Err("`product` takes at least 5 fields, got ${fields.len()}")
            }
            let sku = sku_field(fields[0])?
            let price = positive(fields[1]).ok_or("invalid price `${fields[1]}`")?
            let tax = parse_tax_class(fields[2]).ok_or("invalid tax class `${fields[2]}`")?
            let discontinued = match fields[3] {
                "active" => false,
                "discontinued" => true,
                other => return Err("invalid product state `${other}`"),
            }
            if state.products.contains_key(sku) {
                return Err("duplicate product `${sku}`")
            }
            let name = fields.skip(4).join(" ")
            next.products[sku] = Product { sku, name, price, tax, discontinued }
        },
        "warehouse" => {
            count(kind, fields: fields, expected: 2)?
            let code = code_field(fields[0])?
            let priority = parse_priority(fields[1]).ok_or("invalid priority `${fields[1]}`")?
            if state.inventory.has_warehouse(code) {
                return Err("duplicate warehouse `${code}`")
            }
            if state.inventory.priority_owner(priority).is_some() {
                return Err("duplicate priority ${priority}")
            }
            next.inventory.add_warehouse(Warehouse { code, priority })
        },
        "stock" => {
            count(kind, fields: fields, expected: 3)?
            let code = code_field(fields[0])?
            let sku = sku_field(fields[1])?
            let qty = quantity_field(fields[2])?
            known_warehouse(state, code: code)?
            known_products(state, skus: [sku])?
            if state.inventory.on_hand(code: code, sku: sku) > 0 {
                return Err("duplicate stock of `${sku}` at `${code}`")
            }
            next.inventory.put(code: code, sku: sku, qty: qty)
        },
        "order" => {
            count(kind, fields: fields, expected: 5)?
            let id = order_field(fields[0])?
            let date = date_field(fields[1])?
            if !valid_customer(fields[2]) {
                return Err("invalid customer `${fields[2]}`")
            }
            let status = parse_status(version: version, word: fields[3])
                .ok_or("invalid status `${fields[3]}`")?
            let lines = items_field(fields[4])?
            if state.orders.contains_key(id) {
                return Err("duplicate order `${id}`")
            }
            known_products(state, skus: lines.map(fn(l) => l.sku))?
            next.orders[id] = Order { id, date, customer: fields[2], lines, status }
        },
        "shipment" => {
            count(kind, fields: fields, expected: 5)?
            let expected = shipment_id(state.shipments.len() + 1)
            if fields[0] != expected {
                return Err("expected shipment `${expected}`, got `${fields[0]}`")
            }
            let order = order_field(fields[1])?
            let code = code_field(fields[2])?
            let date = date_field(fields[3])?
            let items = items_field(fields[4])?
            known_order(state, id: order)?
            known_warehouse(state, code: code)?
            known_products(state, skus: items.map(fn(l) => l.sku))?
            next.shipments.push(Shipment { id: expected, order, warehouse: code, date, items })
        },
        "invoice" => {
            count(kind, fields: fields, expected: 5)?
            let expected = invoice_number(state.invoices.len() + 1)
            if fields[0] != expected {
                return Err("expected invoice `${expected}`, got `${fields[0]}`")
            }
            let order = order_field(fields[1])?
            let date = date_field(fields[2])?
            let shipping = shipping_field(version: version, text: fields[3])
                .ok_or("invalid shipping `${fields[3]}`")?
            let items = items_field(fields[4])?
            known_order(state, id: order)?
            known_products(state, skus: items.map(fn(l) => l.sku))?
            let lines = price_items(
                order: state.orders[order],
                items: items,
                products: state.products,
                earlier: state.invoices_of(order),
            )
            next.invoices.push(Invoice { number: expected, order, date, lines, shipping })
        },
        "backorder" => {
            if version < 2 {
                return Err("`backorder` records need version 2")
            }
            count(kind, fields: fields, expected: 3)?
            let order = order_field(fields[0])?
            let sku = sku_field(fields[1])?
            let qty = quantity_field(fields[2])?
            known_order(state, id: order)?
            let owner = state.orders[order]
            if owner.ordered(sku) == 0 {
                return Err("order `${order}` has no line for `${sku}`")
            }
            if state.backorders.any(fn(b) => b.order == order && b.sku == sku) {
                return Err("duplicate backorder of `${sku}` for `${order}`")
            }
            let added = Backorder { order, date: owner.date, sku, qty }
            next.backorders = (state.backorders + [added])
                .sorted_by(fn(b) => (b.date.key(), b.order, b.sku))
        },
        other => return Err("unknown record `${other}`"),
    }
    Ok(next)
}

fn count(kind: String, fields: List[String], expected: Int) -> Result[(), String] {
    if fields.len() != expected {
        return Err("`${kind}` takes ${expected} fields, got ${fields.len()}")
    }
    Ok(())
}

fn positive(text: String) -> Option[Int] {
    let n = parse_digits(text)?
    if n < 1 {
        return None
    }
    Some(n)
}

fn sku_field(text: String) -> Result[String, String] {
    if !valid_sku(text) {
        return Err("invalid SKU `${text}`")
    }
    Ok(text)
}

fn code_field(text: String) -> Result[String, String] {
    if !valid_code(text) {
        return Err("invalid warehouse code `${text}`")
    }
    Ok(text)
}

fn order_field(text: String) -> Result[String, String] {
    if !valid_order_id(text) {
        return Err("invalid order id `${text}`")
    }
    Ok(text)
}

fn quantity_field(text: String) -> Result[Int, String] {
    parse_quantity(text).ok_or("invalid quantity `${text}`")
}

fn date_field(text: String) -> Result[Date, String] {
    parse_date(text).ok_or("invalid date `${text}`")
}

fn items_field(text: String) -> Result[List[OrderLine], String] {
    var items: List[OrderLine] = []
    for part in text.split(",") {
        let item = parse_item(part).ok_or("invalid items `${text}`")?
        if items.any(fn(l) => l.sku == item.sku) {
            return Err("invalid items `${text}`")
        }
        items.push(item)
    }
    Ok(items)
}

fn known_warehouse(state: State, code: String) -> Result[(), String] {
    if !state.inventory.has_warehouse(code) {
        return Err("unknown warehouse `${code}`")
    }
    Ok(())
}

fn known_order(state: State, id: String) -> Result[(), String] {
    if !state.orders.contains_key(id) {
        return Err("unknown order `${id}`")
    }
    Ok(())
}

fn known_products(state: State, skus: List[String]) -> Result[(), String] {
    for sku in skus {
        if !state.products.contains_key(sku) {
            return Err("unknown product `${sku}`")
        }
    }
    Ok(())
}
```

```glass path=src/reports.gls
use events.{Event, event_order, format_event}
use invoices.{price_line}
use money.{format_cents}
use orders.{Order, status_label}
use store.{State}

/// The stock report. For each warehouse in priority order, a line "EAST (priority 1)", then a
/// line "  A-100: 50" (two spaces) for each SKU it holds, sorted, or the line "  empty" when
/// it holds nothing.
pub fn stock_report(state: State) -> List[String] {
    var lines: List[String] = []
    for w in state.inventory.warehouses {
        lines.push("${w.code} (priority ${w.priority})")
        let skus = state.inventory.skus_at(w.code)
        if skus.is_empty() {
            lines.push("  empty")
        }
        for sku in skus {
            lines.push("  ${sku}: ${state.inventory.on_hand(code: w.code, sku: sku)}")
        }
    }
    lines
}

/// The order report: one line per order, in the order they were placed:
///   "O-1 2026-03-02 acme: shipped, 5 of 5 units, value 123.45, invoiced 128.45"
/// that is the id, date, customer, status label, the units shipped so far and the units
/// ordered, the order's value and the total of its invoices. When units are still backordered,
/// ", N backordered" follows the units part. The value is what its lines cost, each priced with
/// `price_line` for the quantity ordered: amount - discount + tax, without shipping.
pub fn order_report(state: State) -> List[String] {
    state.orders.values()
        .map(fn(o) => {
            let shipped = state.shipped_units(o.id)
            let waiting = state.backordered_units(o.id)
            let invoiced = state.invoices_of(o.id).map(fn(i) => i.total()).sum()
            let head = "${o.id} ${o.date.iso()} ${o.customer}: ${status_label(o.status)}"
            let base = "${shipped} of ${o.units()} units"
            let units = if waiting > 0 { "${base}, ${waiting} backordered" } else { base }
            "${head}, ${units}, value ${format_cents(value(state, order: o))}, invoiced ${format_cents(invoiced)}"
        })
}

fn value(state: State, order: Order) -> Int {
    order.lines.map(fn(l) => {
        let priced = price_line(state.products[l.sku], qty: l.qty, ordered: l.qty, billed: 0)
        priced.amount - priced.discount + priced.tax
    })
        .sum()
}

/// What a run of events did, in eight lines:
///   "orders placed: 3"                       OrderPlaced events
///   "orders rejected: 1"                     OrderRejected events
///   "shipments: 4, units shipped: 45"        Shipped events and the sum of their units
///   "invoices: 3, invoiced: 1,234.56"        Invoiced events and the sum of their totals
///   "units restocked: 120"                   the sum of the Restocked quantities
///   "units backordered: 10"                  the sum of the Backordered quantities
///   "units filled from backorder: 8"         the sum of the BackorderFilled quantities
///   "orders cancelled: 1, units released: 3" OrderCancelled events and their `released`
pub fn activity_report(events: List[Event]) -> List[String] {
    var placed = 0
    var rejected = 0
    var shipments = 0
    var shipped = 0
    var invoices = 0
    var invoiced = 0
    var restocked = 0
    var backordered = 0
    var filled = 0
    var cancelled = 0
    var released_units = 0
    for event in events {
        match event {
            Event.OrderPlaced(..) => placed += 1,
            Event.OrderRejected(..) => rejected += 1,
            Event.Shipped(units, ..) => {
                shipments += 1
                shipped += units
            },
            Event.Invoiced(total, ..) => {
                invoices += 1
                invoiced += total
            },
            Event.Restocked(qty, ..) => restocked += qty,
            Event.Backordered(qty, ..) => backordered += qty,
            Event.BackorderFilled(qty, ..) => filled += qty,
            Event.OrderCancelled(released, ..) => {
                cancelled += 1
                released_units += released
            },
            Event.ProductAdded(..) => {},
            Event.WarehouseAdded(..) => {},
            Event.ProductDiscontinued(..) => {},
        }
    }
    [
        "orders placed: ${placed}",
        "orders rejected: ${rejected}",
        "shipments: ${shipments}, units shipped: ${shipped}",
        "invoices: ${invoices}, invoiced: ${format_cents(invoiced)}",
        "units restocked: ${restocked}",
        "units backordered: ${backordered}",
        "units filled from backorder: ${filled}",
        "orders cancelled: ${cancelled}, units released: ${released_units}",
    ]
}

/// The backorder report. For each SKU with backorders, sorted, a line
/// "A-100 Blue widget: 9 units backordered", then for each of its backorders in fill order a
/// line "  O-1 2026-03-02 acme: 6" (two spaces; order id, the order's date, customer, units).
/// With no backorders at all it is just "no backorders".
pub fn backorder_report(state: State) -> List[String] {
    if state.backorders.is_empty() {
        return ["no backorders"]
    }
    var lines: List[String] = []
    let skus = state.backorders.map(fn(b) => b.sku).unique().sorted()
    for sku in skus {
        let name = state.products[sku].name
        let units = state.backorders.filter(fn(b) => b.sku == sku).map(fn(b) => b.qty).sum()
        lines.push("${sku} ${name}: ${units} units backordered")
        for b in state.backlog(sku) {
            let owner = state.orders[b.order]
            lines.push("  ${b.order} ${owner.date.iso()} ${owner.customer}: ${b.qty}")
        }
    }
    lines
}

/// The event log lines about one order, in order.
pub fn history(events: List[Event], order: String) -> List[String] {
    events.filter(fn(e) => event_order(e) == Some(order)).map(format_event)
}
```
