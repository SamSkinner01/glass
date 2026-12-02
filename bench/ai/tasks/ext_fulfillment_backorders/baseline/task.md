# Backorders and partial shipments for the order-fulfillment system

The package below runs a small mail-order business from a script. It reads commands from standard input (add products and warehouses, restock, place orders, discontinue products), applies them to the state, and prints the event log, three reports and the saved state. It is split across sixteen modules:

- `money.py`: amounts are `int` cents. `format_cents`, `parse_price` and `percent_of` (which rounds halves up).
- `dates.py`: the frozen dataclass `Date` (fields `year`, `month`, `day`; methods `key`, `is_before`, `iso`) and `parse_date`.
- `validate.py`: `MAX_QTY`, `valid_sku`, `valid_code`, `valid_order_id`, `valid_customer`, `parse_digits`, `parse_quantity` and `parse_priority`.
- `catalog.py`: the `TaxClass` enum, `tax_percent`, `tax_word`, `parse_tax_class` and `Product`.
- `inventory.py`: `Warehouse` and `Inventory`: the warehouses in priority order and what each one holds.
- `orders.py`: `OrderLine`, the `OrderStatus` enum, `status_label`, `Order`, `Shipment`, `shipment_id`, `parse_item` and `format_items`.
- `allocation.py`: `Pick`, `Shortage`, `Parcel`, `pick_line`, `plan` and `parcels`: which warehouses ship what.
- `invoices.py`: `SHIPPING_FEE`, `FREE_SHIPPING_FROM`, `InvoiceLine`, `Invoice`, `discount_percent`, `price_line`, `shipping_for`, `invoice_number` and `make_invoice`.
- `errors.py`: the `FulfillmentError` exception (a `kind` string plus attributes) and `explain(error) -> str`.
- `events.py`: the event dataclasses, the `Event` union, `format_event(event) -> str` and `event_order(event) -> str | None`.
- `commands.py`: the command dataclasses, the `Command` union, `command_date` and `parse_command(line) -> Command`, which raises `ValueError`.
- `store.py`: the dataclass `State`, with `State.new()`, `copy`, `shipments_of`, `invoices_of` and `shipped_units`.
- `engine.py`: `apply(state, command) -> tuple[State, list[Event]]`, which raises `FulfillmentError` and doesn't change `state`.
- `persist.py`: `VERSION`, `save(state) -> str` and `load(text) -> State`, which raises `ValueError`.
- `reports.py`: `stock_report`, `order_report`, `activity_report` and `history`.
- `main.py`: the dataclass `Session(state, events)`, `resume(state, lines) -> Session` and `run(lines) -> Session` (both raise `ValueError`), and the entry point.

Today an order either ships in full the moment it is placed or, when the warehouses hold less than one of its lines asks for, is rejected and nothing ships. Change it to ship what is in stock and **backorder** the rest: restocking fills backorders oldest first, every later shipment gets its own invoice, and an order that is still waiting can be cancelled.

## Definitions

- An order's **ordered quantity** of a SKU is the quantity on its line for that SKU, `order.ordered(sku)` (0 when it has no such line).
- A **backorder** is the part of one order line that hasn't shipped and is waiting for stock. An order has at most one backorder per SKU, and a backorder's quantity is always positive.
- **Fill order**: backorders are filled by the order's date, then by order id. Order ids compare as strings, so `O-10` comes before `O-9`, whatever order they were placed in.
- An order's **first invoice** is the first invoice made for it, whether it is made when the order is placed or when a backorder is filled.
- "The next shipment id" and "the next invoice number" mean, as today, `shipment_id(n)` and `invoice_number(n)` with `n` one more than the number of shipments (invoices) in the state.

## What to change

1. **Order statuses** (`orders.py`). `OrderStatus` gets three more members, so it has exactly `SHIPPED`, `PARTIALLY_SHIPPED`, `BACKORDERED`, `REJECTED` and `CANCELLED` (their values are up to you).

   `SHIPPED` still means every unit of the order has shipped. `PARTIALLY_SHIPPED`: some units have shipped and some are backordered. `BACKORDERED`: nothing has shipped yet and every line is backordered in full. `REJECTED` now only happens as rule 5 says. `CANCELLED`: see rule 8. `status_label` gives `"partially shipped"`, `"backordered"` and `"cancelled"` for the new members.

   Add a frozen dataclass `Backorder` with fields `order: str`, `date: Date`, `sku: str`, `qty: int` (in this order): `qty` units of `sku` that the order `order` is still waiting for. `date` is the order's date.

2. **State** (`store.py`). Add the field `backorders: list[Backorder] = field(default_factory=list)` to `State`, after `invoices`. It holds every outstanding backorder, sorted by date, then order id, then SKU, and `State.new()` has none. Add two methods:
   - `backlog(sku) -> list[Backorder]`: the backorders of `sku`, in fill order.
   - `backordered_units(order) -> int`: the units the order `order` still has backordered (0 for none, or for an unknown order).

3. **Allocation** (`allocation.py`). Add a frozen dataclass `Plan` with fields `picks: list[Pick]` and `short: list[Shortage]`, and `plan(inventory, lines)` returns a `Plan` (never a `Shortage` any more). It goes through the lines in line order:
   - a line whose SKU the warehouses hold at least the line's quantity of is picked with `pick_line`, as before (so when one warehouse holds the whole quantity, the first such warehouse in priority order still ships all of it);
   - any other line takes every unit the warehouses hold of its SKU, one pick per warehouse that holds some, in priority order (no picks when they hold none), and adds `Shortage(sku=..., short=...)` to `short`, where `short` is the line's quantity minus what they hold.

   `picks` and `short` are both lists in line order. `pick_line`, `parcels` and `Shortage` don't change.

4. **Pricing** (`invoices.py`). `price_line` becomes `price_line(product, qty, ordered, billed) -> InvoiceLine`: it prices `qty` units of an order line of `ordered` units, of which `billed` units were already billed on earlier invoices, so that the invoices of a line always add up to the whole line billed at once. With `d = discount_percent(ordered)` (the rate for the order line's ordered quantity, not for `qty`), `t` the product's tax percent, and for `n` units `D(n) = percent_of(n * price, d)` and `T(n) = percent_of(n * price - D(n), t)`, the line has `amount` = `qty` × price, `discount` = `D(billed + qty) - D(billed)` and `tax` = `T(billed + qty) - T(billed)`. With `billed` 0 that is today's pricing, at the discount rate of `ordered`. For example, a line of 30 `D-400` (0.25 each, standard tax, so a 5% discount) billed as 1 unit and then 29: the first invoice line has discount 1 and tax 5, the second discount 37 and tax 137.

   Every invoice line is priced with `ordered` set to its order's ordered quantity of the SKU and `billed` set to the units of that SKU on the same order's earlier invoices (the ones before it in `state.invoices`). The order report's value, which prices whole lines, uses `ordered` equal to `qty` and `billed` 0.

5. **Placing an order** (`PlaceOrder` in `apply`). `"duplicate_order"`, then `"unknown_product"`, are checked as before. Then, with the result of `plan`:
   - When the product of any line in `short` is discontinued, the order is recorded as `REJECTED` and nothing else changes: no stock moves, nothing is backordered, and the only event is `OrderRejected` naming the first such line, in line order, with its `short`. A short line of a product that isn't discontinued never rejects an order any more.
   - Otherwise the order is recorded with status `SHIPPED` when `short` is empty, `BACKORDERED` when `picks` is empty, and `PARTIALLY_SHIPPED` when there are both. The picks leave the stock, each `Shortage` becomes a backorder of `short` units, and each parcel of `parcels(...)` becomes a shipment with the next shipment id, in parcel order, as before.
   - When at least one unit shipped, one invoice with the next invoice number bills each line that shipped something, in line order, for the units it shipped, with shipping for the number of shipments made (it is the order's first invoice). When nothing shipped there is no shipment and no invoice.
   - The events are, in this order: `OrderPlaced` (with every unit ordered); one `Backordered` per short line, in line order; one `Shipped` per shipment; then `Invoiced`, if there is an invoice.

6. **Restocking** (`Restock`). The checks and the `Restocked` event don't change. After the quantity is added, the backorders of the SKU are filled from what the restocked warehouse now holds of the SKU (the units that were already there count too; other warehouses are never used), in two passes:
   - **whole fills**: the backorders are taken in fill order, and each one whose whole quantity the warehouse still holds is filled in full. One that the warehouse doesn't hold enough for is skipped, and the later ones are still tried;
   - **then one partial fill**: if the warehouse still holds some of the SKU after that, the first backorder in fill order that is still waiting gets all of it. It is filled in part and keeps its place, with the units still missing;
   - each fill, in the order the fills happen, makes: a `BackorderFilled` event with the units taken and the units still backordered on that line (`left`); a shipment with the next shipment id, from the restocked warehouse, holding that one item, and its `Shipped` event; and an invoice with the next invoice number billing that item, and its `Invoiced` event. A backorder whose quantity reaches 0 is removed;
   - the order's status then becomes `SHIPPED` when it has no backorders left, and `PARTIALLY_SHIPPED` otherwise.

   The shipments, invoices and events made by a restock carry the restock's date.

7. **Shipping charges.** An order's first invoice is charged `shipping_for(net, shipments)`: its own net (subtotal - discount) and the shipments it covers (a fill invoice covers one shipment). So when an order that was `BACKORDERED` is filled, its first fill invoice is charged shipping, unless that invoice's net reaches `FREE_SHIPPING_FROM`. A later invoice of the order is charged nothing, except that an order whose goods reach `FREE_SHIPPING_FROM` ships free after all: when the net of all the order's invoices, this one included, is at least `FREE_SHIPPING_FROM`, the invoice's `shipping` is minus the sum of the `shipping` of the order's earlier invoices. That credits the shipping charged earlier on the invoice that gets the order there; later invoices then have 0.

8. **Cancelling** (`commands.py`, `apply`). Add a frozen dataclass `Cancel` with fields `date: Date` and `order: str` to `commands.py`, and to the `Command` union.
   - `parse_command` reads `cancel DATE ORDER`: exactly 2 arguments (``"`cancel` takes 2 arguments, got 1"``), then ``"invalid date `X`"`` and ``"invalid order id `X`"``, as for the other commands. `command_date` gives its date, so `resume`'s date check covers it.
   - `apply` raises `FulfillmentError("unknown_order", order=...)` when there is no such order, then `FulfillmentError("not_cancellable", order=..., status=...)` (`status` is the order's `OrderStatus`) unless the order is `BACKORDERED` or `PARTIALLY_SHIPPED`. Otherwise it removes every backorder of the order, sets its status to `CANCELLED`, and gives one event, `OrderCancelled`, with `released` the number of units those backorders held. Shipments, invoices and stock don't change.

9. **Discontinuing.** After `"unknown_product"` and `"discontinued"`, discontinuing a product that has backorders raises `FulfillmentError("has_backorders", sku=..., units=...)`, `units` being the total units backordered of that SKU.

10. **Errors** (`errors.py`). `FulfillmentError` gets two new attributes and keyword arguments, `status` and `units`. Its constructor becomes exactly:

    ```python
    def __init__(self, kind: str, sku: str | None = None, code: str | None = None,
                 priority: int | None = None, order: str | None = None,
                 status: OrderStatus | None = None, units: int | None = None):
    ```

    storing each argument in the attribute of the same name (attributes a kind doesn't use stay `None`), with three new kinds and these `explain` messages:
    - `FulfillmentError("unknown_order", order="O-1")`: ``"unknown order `O-1`"``
    - `FulfillmentError("not_cancellable", order="O-1", status=OrderStatus.SHIPPED)`: ``"order `O-1` is shipped and can't be cancelled"`` (the status written with `status_label`)
    - `FulfillmentError("has_backorders", sku="A-100", units=6)`: ``"product `A-100` has 6 backordered units"``

11. **Events** (`events.py`). Add three frozen dataclasses (fields in this order) to the `Event` union, formatted by `format_event` as shown; `event_order` gives their `order`:
    - `Backordered(date: Date, order: str, sku: str, qty: int)`: `"2026-03-02 order O-1 backordered 6 x A-100"`
    - `BackorderFilled(date: Date, order: str, sku: str, qty: int, left: int)`: `"2026-03-05 order O-1 filled 3 x A-100 from backorder, 3 left"` (also when `left` is 0)
    - `OrderCancelled(date: Date, order: str, released: int)`: `"2026-03-06 order O-1 cancelled, 3 backordered units released"`

12. **Saved files** (`persist.py`).
    - `VERSION` becomes 2, so `save` writes the header `fulfillment 2`. The status words in `order` records are `shipped`, `partial` (for `PARTIALLY_SHIPPED`), `backordered`, `rejected` and `cancelled`. After the invoices, `save` writes one record `backorder ORDER SKU QTY` per backorder, in the order of `state.backorders`.
    - `load` reads both versions; any other version is ``"unsupported version `X`"``. In a version 1 file every record reads as before: the only statuses are `shipped` and `rejected` (the other three words are ``"invalid status `X`"``), and a `backorder` record gives ``"`backorder` records need version 2"``, before any other check of that line.
    - In a version 2 file, a `backorder` record has 3 fields (``"`backorder` takes 3 fields, got 2"``), checked like the other records: first their form from left to right (``"invalid order id `X`"``, ``"invalid SKU `X`"``, ``"invalid quantity `X`"``), then ``"unknown order `X`"`` (the order must come on an earlier line), ``"order `O-1` has no line for `A-100`"`` when the order has no line for the SKU, and ``"duplicate backorder of `A-100` for `O-1`"`` for a second record with the same order and SKU. The backorder's date is its order's date, and `state.backorders` stays sorted as rule 2 says, whatever order the records come in.
    - A loaded invoice's lines are priced with `price_line`, as rule 4 says.
    - `load(save(state))` gives back `state`, for every state that `apply` can produce.
    - So in a version 2 file an invoice's `SHIPPING` may be negative (a `-` and then digits, as `save` writes the credit of rule 7); in a version 1 file it is still digits only, and `-500` is ``"invalid shipping `-500`"``.

13. **Reports** (`reports.py`).
    - `order_report`: when an order still has units backordered, `", N backordered"` follows the units part: `"O-2 2026-03-02 acme: partially shipped, 4 of 10 units, 6 backordered, value 125.00, invoiced 55.00"`. Orders with nothing backordered keep today's line. The value is still the whole order, priced for the quantities ordered.
    - `activity_report` gets three more lines at its end: `"units backordered: N"` (the sum of the `Backordered` quantities), `"units filled from backorder: N"` (the sum of the `BackorderFilled` quantities) and `"orders cancelled: N, units released: U"` (the number of `OrderCancelled` events and the sum of their `released`).
    - Add `backorder_report(state) -> list[str]`. For each SKU with backorders, sorted, a line `"A-100 Blue widget: 9 units backordered"` (SKU, product name, its backordered units), then for each of its backorders in fill order a line `"  O-1 2026-03-02 acme: 6"` (two spaces; order id, the order's date, customer, units). With no backorders at all it is `["no backorders"]`.

For example, starting from warehouses `EAST` (priority 1) and `WEST` (priority 2), product `A-100` at 12.50 with standard tax, 10 units at `EAST` and 5 at `WEST`, this script

```
order 2026-03-02 O-9 acme A-100:25
order 2026-03-02 O-10 bob A-100:4
restock 2026-03-03 WEST A-100 12
```

gives these events:

```
2026-03-02 order O-9 placed by acme: 25 units
2026-03-02 order O-9 backordered 10 x A-100
2026-03-02 shipment S-0001 for O-9 from EAST: 10 units
2026-03-02 shipment S-0002 for O-9 from WEST: 5 units
2026-03-02 invoice INV-0001 for O-9: 213.74
2026-03-02 order O-10 placed by bob: 4 units
2026-03-02 order O-10 backordered 4 x A-100
2026-03-03 restocked 12 x A-100 at WEST
2026-03-03 order O-10 filled 4 x A-100 from backorder, 0 left
2026-03-03 shipment S-0003 for O-10 from WEST: 4 units
2026-03-03 invoice INV-0002 for O-10: 65.00
2026-03-03 order O-9 filled 8 x A-100 from backorder, 2 left
2026-03-03 shipment S-0004 for O-9 from WEST: 8 units
2026-03-03 invoice INV-0003 for O-9: 114.00
```

The restock fills `O-10`'s backorder first, whole (it comes first in fill order, as `O-10` < `O-9`); `O-9`'s 10 units don't fit in the 8 left, so `O-9` gets those 8 as the partial fill. `INV-0001` bills 15 units at the 5% discount of a 25-unit line and ships free; `INV-0002` is `O-10`'s first invoice, so it pays shipping; `INV-0003` is not `O-9`'s first invoice, so it doesn't, and its discount and tax are those of 23 units less those of the 15 already billed. Afterwards `O-9` is `PARTIALLY_SHIPPED` with 2 units backordered and `O-10` is `SHIPPED`.

Keep every other behavior, message and signature as it is: the other commands and their errors, the single-warehouse preference and the split rule of `pick_line`, how an invoice adds up to its total, the other records and errors of saved files, the stock report, `history`, line numbers and messages of `resume`, and `apply` leaving its `state` argument unchanged. `dates.py`, `money.py`, `validate.py`, `catalog.py`, `inventory.py` and `main.py` need no change.

The hidden tests call `parse_date`, `format_cents`, `parse_price`, `percent_of`, `parse_command`, `command_date`, `apply`, `explain`, `format_event`, `event_order`, `plan`, `price_line`, `discount_percent`, `shipping_for`, `status_label`, `save`, `load`, `stock_report`, `order_report`, `activity_report`, `backorder_report`, `history`, `run` and `resume`; they read the fields of `State`, `Inventory` (through `on_hand`), `Order`, `Shipment`, `Invoice`, `InvoiceLine`, `Backorder` and `FulfillmentError`, call `State.new`, `backlog`, `backordered_units`, `shipped_units`, `shipments_of`, `invoices_of`, `Shipment.units` and `Invoice.total`, and compare against dataclass values built with keyword arguments and `OrderStatus` and `TaxClass` members. They import `Pick`, `Plan`, `Shortage` and `plan` from `allocation`; `Product` and `TaxClass` from `catalog`; `AddProduct`, `AddWarehouse`, `Cancel`, `Discontinue`, `PlaceOrder`, `Restock`, `command_date` and `parse_command` from `commands`; `Date` and `parse_date` from `dates`; `apply` from `engine`; `FulfillmentError` and `explain` from `errors`; `BackorderFilled`, `Backordered`, `OrderCancelled`, `OrderPlaced`, `Restocked`, `event_order` and `format_event` from `events`; `InvoiceLine`, `discount_percent`, `price_line` and `shipping_for` from `invoices`; `resume` and `run` from `main`; `format_cents`, `parse_price` and `percent_of` from `money`; `Backorder`, `OrderLine`, `OrderStatus` and `status_label` from `orders`; `load` and `save` from `persist`; `stock_report`, `order_report`, `activity_report`, `backorder_report` and `history` from `reports`; and `State` from `store`.

Reply with every file you change, in full.
