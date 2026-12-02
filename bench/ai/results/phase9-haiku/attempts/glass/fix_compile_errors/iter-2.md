`print_report` calls `print`, which uses `io`, so its signature now declares `uses io`. Nothing else changed.

```glass path=src/inventory.gls
/// One line of stock.
pub struct Item {
    sku: String,
    name: String,
    quantity: Int,
    price_cents: Int,
}

/// Why stock couldn't be taken.
pub enum StockError {
    UnknownSku(sku: String),
    Insufficient(sku: String, available: Int, requested: Int),
}

/// The value of all the stock, in cents.
pub fn stock_value(items: List[Item]) -> Int {
    var total = 0
    for item in items {
        total += item.quantity * item.price_cents
    }
    total
}

/// The items after removing `quantity` units of `sku`.
pub fn take(items: List[Item], sku: String, quantity: Int) -> Result[List[Item], StockError] {
    let found = items.find(fn(i) => i.sku == sku)
    if found.is_none() {
        return Err(StockError.UnknownSku(sku: sku))
    }
    let item = found.expect("found was checked above")
    if item.quantity < quantity {
        return Err(StockError.Insufficient(sku: sku, available: item.quantity, requested: quantity))
    }
    var out: List[Item] = []
    for i in items {
        if i.sku == sku {
            out.push(
                Item {
                    sku: i.sku,
                    name: i.name,
                    quantity: i.quantity - quantity,
                    price_cents: i.price_cents,
                },
            )
        } else {
            out.push(i)
        }
    }
    Ok(out)
}

/// The SKUs of the items with fewer than `threshold` units, in ascending order.
pub fn low_stock(items: List[Item], threshold: Int) -> List[String] {
    items.filter(fn(i) => i.quantity < threshold).map(fn(i) => i.sku).sorted()
}

/// A message for the user.
pub fn describe(error: StockError) -> String {
    match error {
        StockError.UnknownSku(sku) => "unknown SKU ${sku}",
        StockError.Insufficient(sku, available, requested) => "only ${available} of ${sku} left, ${requested} requested",
    }
}

/// `cents` as an amount with two decimals, such as "12.05" for 1205.
pub fn format_cents(cents: Int) -> String {
    let whole = cents / 100
    let rest = "${cents % 100}".pad_left(2, fill: '0')
    "${whole}.${rest}"
}

/// One line per item, then the total value.
pub fn report_lines(items: List[Item]) -> List[String] {
    var lines = items.map(
        fn(i) => "${i.sku} ${i.name} x${i.quantity} @ ${format_cents(i.price_cents)}",
    )
    lines.push("total ${format_cents(stock_value(items))}")
    lines
}

/// Prints the report lines.
pub fn print_report(items: List[Item]) uses io {
    for line in report_lines(items) {
        print(line)
    }
}
```
