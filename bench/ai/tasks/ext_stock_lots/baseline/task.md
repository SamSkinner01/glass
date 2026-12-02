# Track lots and expiry dates in the warehouse stock tool

The package below reads a product catalog, a line `---` and a stock journal from standard input, applies the journal to the warehouse stock and prints an audit log and three reports. It is split across twelve modules:

- `dates.py`: the frozen dataclass `Date` (fields `year`, `month`, `day`; methods `key`, `is_before`, `iso`) and `parse_date(text) -> Date | None`.
- `validate.py`: `MAX_QTY`, `valid_sku`, `valid_location`, `parse_digits`, `parse_quantity`, `parse_delta`.
- `products.py`: `Product`, `Catalog` (methods `has`, `name_of`) and `parse_catalog(lines) -> Catalog`, which raises `ValueError`.
- `commands.py`: the command dataclasses `Receive`, `Ship`, `Adjust`, `Transfer`, the `Command` union, `JournalLine(date, command)` and `sku_of`.
- `parse.py`: `parse_line(line) -> JournalLine`, which raises `ValueError`.
- `stock.py`: the `StockError` exception, `explain(error) -> str`, and `Stock` with `Stock.empty()`, `on_hand(sku, location) -> int`, `total(sku) -> int`, `locations(sku) -> list[str]`, `skus() -> list[str]`, `copy`, `put` and `take`.
- `allocate.py`: `Pick` and `allocate`, which plans a shipment.
- `audit_log.py`: the audit entry dataclasses `Received`, `Shipped`, `Adjusted`, `Moved`, the `AuditEntry` union, `format_entry(entry) -> str` and `entry_sku`.
- `engine.py`: `apply(stock, catalog, line) -> tuple[Stock, list[AuditEntry]]`, which raises `StockError`.
- `reports.py`: `stock_report(stock, catalog) -> list[str]`, `reorder_report(stock, catalog) -> list[str]` and `activity_report(entries) -> list[str]`.
- `session.py`: `Session(stock, audit)` and `run(catalog, lines) -> Session`, which raises `ValueError`.
- `main.py`: the entry point.

Today the stock holds a single quantity for each SKU at each location. Change it to track **lots**: every receipt names a lot id and an expiry date, shipping takes the lots that expire first, and expired stock is never shipped.

## Definitions

- A **lot** is identified by its SKU and its lot id. A lot id is 1 to 12 characters, each an uppercase ASCII letter, a digit or `-`. Lot ids compare as strings, so `L10` comes before `L9`.
- A lot is **expired on** date D when its expiry date is before D. A lot whose expiry date is D can still be shipped on D.
- **Expiry order** means by expiry date, then by lot id.
- A line's **date** is the date at the start of the journal line; it is `line.date` in `apply`.
- Every stored quantity stays positive. A lot whose quantity at a location reaches 0 is no longer held there, and a location that holds no lots of a SKU doesn't appear in `locations`.

## What to change

1. **Commands** (`commands.py`). The command dataclasses become exactly these frozen dataclasses (fields in this order), and `Command` is their union:

   ```python
   Receive(sku: str, location: str, qty: int, lot: str, expiry: Date)
   Ship(sku: str, qty: int)
   Adjust(sku: str, location: str, lot: str, delta: int)
   Transfer(sku: str, source: str, target: str, qty: int)
   Discard(sku: str, location: str)
   ```

2. **Parsing** (`parse_line`). The journal forms become:

   ```
   DATE receive SKU LOCATION QTY LOT EXPIRY
   DATE ship SKU QTY
   DATE adjust SKU LOCATION LOT DELTA
   DATE transfer SKU FROM TO QTY
   DATE discard SKU LOCATION
   ```

   `ship` and `transfer` are unchanged. The argument counts are now 5 for `receive`, 4 for `adjust` and 2 for `discard`, reported with the existing message (``"`receive` takes 5 arguments, got 3"``). As before, the arguments are checked from left to right after the count, each with its existing message, plus two new `ValueError` messages:
   - ``"invalid lot `X`"`` when LOT isn't a valid lot id;
   - ``"invalid expiry date `X`"`` when EXPIRY isn't a date that `parse_date` accepts.

   So `2026-03-01 receive A-100 MAIN 0 l1 x` gives the quantity error, and `2026-03-01 receive A-100 MAIN 5 l1 x` gives ``"invalid lot `l1`"``.

3. **Stock** (`stock.py`).
   - Add a frozen dataclass `Lot` with fields `id: str`, `expiry: Date`, `qty: int` (in this order).
   - Add the method `Stock.lots(sku, location) -> list[Lot]`: the lots of `sku` held at `location`, in expiry order, each with its quantity at that location; `[]` when there are none.
   - `Stock.empty()`, `on_hand`, `total`, `locations` and `skus` keep their signatures and meaning, counting every lot (expired ones too). How `Stock` stores its data, and `copy`, `put` and `take`, are up to you; the hidden tests don't use them.
   - `StockError` gets three new keyword arguments and attributes, `location`, `lot` and `expiry`. Its constructor becomes exactly:

     ```python
     def __init__(self, kind: str, sku: str, have: int | None = None, want: int | None = None,
                  location: str | None = None, lot: str | None = None, expiry: Date | None = None):
     ```

     storing each argument in the attribute of the same name, with three new kinds and these `explain` messages:
     - `StockError("expired", sku, have=..., want=...)`: ``"not enough unexpired `A-100`: have 5, want 8"``
     - `StockError("unknown_lot", sku, location=..., lot=...)`: ``"no lot `L1` of `A-100` at MAIN"``
     - `StockError("lot_mismatch", sku, lot=..., expiry=...)`: ``"lot `L1` of `A-100` already expires 2026-05-01"`` (the date written with `iso`)

     Attributes that a kind doesn't use stay `None`.

4. **Allocation** (`allocate.py`). `Pick` becomes the frozen dataclass `Pick(location: str, lot: str, qty: int)`, and the signature becomes `allocate(stock, sku, qty, today) -> list[Pick]`, with `today` a `Date`. It doesn't change `stock`. It plans a shipment first-expired, first-out: it considers every lot of `sku` at every location that isn't expired on `today`, ordered by expiry date, then lot id, then location, and takes as much of each as it holds until `qty` is covered. It raises, checking in this order:
   - `StockError("not_enough", sku, have=H, want=qty)` when the total held, expired lots included, is less than `qty` (H is that total);
   - `StockError("expired", sku, have=U, want=qty)` when the total of the lots not expired on `today` is less than `qty` (U is that total).

5. **Applying commands** (`apply` in `engine.py`). As before, `stock` itself is not changed, and `StockError("unknown_product", sku)` comes first when the command's SKU isn't in the catalog (for `Discard` too). Then:
   - **Receive** adds `qty` to the lot `lot` at `location`, creating it if needed. If the SKU already holds a lot with this id, at any location, whose expiry date differs from `expiry`, it raises `StockError("lot_mismatch", sku, lot=lot, expiry=E)`, where E is the held lot's expiry date. A lot id that is no longer held anywhere can be received again with any expiry date. One `Received` entry.
   - **Ship** takes the picks of `allocate(stock, sku, qty, <the line's date>)`, raising its errors. One `Shipped` entry per pick, in pick order.
   - **Adjust** changes the quantity of lot `lot` at `location` by `delta`. It raises `StockError("unknown_lot", sku, location=location, lot=lot)` when that lot isn't held at that location (whatever the sign of `delta`), and `StockError("not_enough", sku, have=Q, want=-delta)` when `delta` is negative and the lot's quantity Q there is less than `-delta`. Expiry doesn't matter. One `Adjusted` entry.
   - **Transfer** raises `StockError("not_enough", sku, have=H, want=qty)` when `source` holds less than `qty` (H is `on_hand` at `source`). Otherwise it takes `qty` from the lots at `source` in expiry order, **expired lots included**, as much of each as needed, and adds each part at `target` to the lot with the same id and expiry date. One `Moved` entry per lot moved, in that order.
   - **Discard** removes every lot of the SKU at `location` that is expired on the line's date. One `Discarded` entry per lot removed, in expiry order, with the quantity removed. When nothing there is expired (or nothing is held there) it returns no entries and the stock unchanged.

6. **Audit log** (`audit_log.py`). The audit entry dataclasses become exactly these frozen dataclasses (fields in this order), and `AuditEntry` is their union:

   ```python
   Received(date: Date, sku: str, location: str, lot: str, expiry: Date, qty: int)
   Shipped(date: Date, sku: str, location: str, lot: str, qty: int)
   Adjusted(date: Date, sku: str, location: str, lot: str, delta: int)
   Moved(date: Date, sku: str, source: str, target: str, lot: str, qty: int)
   Discarded(date: Date, sku: str, location: str, lot: str, qty: int)
   ```

   `date` is the line's date. `format_entry` gives:
   - `"2026-03-01 received 50 x A-100 lot L1 at MAIN, expires 2026-09-30"`
   - `"2026-03-02 shipped 20 x A-100 lot L1 from MAIN"`
   - `"2026-03-02 adjusted A-100 lot L1 at MAIN by -3"` (a positive delta is still written `+3`)
   - `"2026-03-03 moved 10 x A-100 lot L1 from MAIN to B2"`
   - `"2026-03-04 discarded 5 x A-100 lot L1 at MAIN"`

7. **Reports** (`reports.py`).
   - `stock_report` groups by lot. For each SKU held anywhere, sorted, the line `"A-100 Paracetamol 500mg: 45"` is unchanged (SKU, catalog name, total). Under it, for each lot of the SKU in expiry order, a line `"  lot L1, expires 2026-05-01: 30"` (two spaces; the lot's total over every location), then a line `"    MAIN: 20"` (four spaces) for each location holding that lot, sorted by location.
   - `reorder_report` is unchanged: it counts every lot, expired ones too.
   - `activity_report` adds the discarded total at the end of every line: `"A-100: received 50, shipped 20, adjusted -3, moved 10, discarded 5"` (`discarded 0` when there were none).

Keep every other behavior, message and signature as it is. `session.py` and `main.py` need no change: a failing line is still reported as `ValueError("line N: message")`, for example ``"line 4: not enough unexpired `A-100`: have 5, want 6"``.

The hidden tests call `parse_date`, the `Date` methods, `parse_catalog`, `Catalog.has` and `name_of`, `parse_line`, `Stock.empty`, `lots`, `on_hand`, `total`, `locations`, `allocate`, `apply`, `explain`, `format_entry`, `stock_report`, `reorder_report`, `activity_report` and `run`, and compare against `Date`, `Lot`, `Pick`, `JournalLine`, command and audit entry values built with keyword arguments and against `StockError` attributes. They import `Pick` and `allocate` from `allocate`; `Received`, `Shipped`, `Adjusted`, `Moved`, `Discarded` and `format_entry` from `audit_log`; `Receive`, `Ship`, `Adjust`, `Transfer`, `Discard` and `JournalLine` from `commands`; `Date` and `parse_date` from `dates`; `apply` from `engine`; `parse_line` from `parse`; `parse_catalog` from `products`; the three reports from `reports`; `run` from `session`; and `Lot`, `Stock`, `StockError` and `explain` from `stock`.

Reply with every file you change, in full.
