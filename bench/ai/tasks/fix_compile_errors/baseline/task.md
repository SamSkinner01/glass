# Fix the inventory module

`inventory.py` (shown below) was written in a hurry by someone used to other languages. It imports, but most functions crash or return the wrong thing when called. Fix it so that every function does what is described here. Keep the names, parameters and return types of the public items, and keep `Item` and `StockError` as they are.

## Intended behavior

- `Item` is one line of stock: a SKU (unique within a list), a name, the number of units in stock and the price of one unit in cents. `StockError` is as declared.
- `stock_value(items)` is the sum of `quantity * price_cents` over all items, in cents. `0` for an empty list.
- `take(items, sku, quantity)` removes `quantity` units (never negative) of the item with that SKU and returns the updated list: the same items in the same order, with only that item's `quantity` lowered. An item whose quantity reaches 0 stays in the list. The list passed in is not modified.
  - Raises `StockError("unknown_sku", sku)` if no item has that SKU.
  - Raises `StockError("insufficient", sku, available=..., requested=...)` if the item has fewer units than `quantity`; `available` is its quantity and `requested` is `quantity`.
- `low_stock(items, threshold)` returns the SKUs of the items with **fewer than** `threshold` units, sorted in ascending string order.
- `describe(error)` returns `unknown SKU {sku}` for an `"unknown_sku"` error and `only {available} of {sku} left, {requested} requested` for an `"insufficient"` one; for example `only 4 of B-7 left, 5 requested`.
- `format_cents(cents)` formats an amount in cents (never negative) with exactly two decimals: `1205` → `12.05`, `5` → `0.05`, `0` → `0.00`, `123456` → `1234.56`.
- `report_lines(items)` returns one line per item, in order, as `{sku} {name} x{quantity} @ {price}`, where `{price}` is `format_cents(price_cents)`; then a last line `total {value}`, where `{value}` is `format_cents(stock_value(items))`. For example `B-7 hinge x4 @ 12.05` and `total 316.20`. An empty list gives just `total 0.00`.
- `print_report(items)` prints each line of `report_lines(items)` on its own line. (The tests don't call it.)

The hidden tests import `Item`, `StockError`, `describe`, `format_cents`, `low_stock`, `report_lines`, `stock_value` and `take` from the module `inventory`.

Reply with the fixed `inventory.py`, in full.
