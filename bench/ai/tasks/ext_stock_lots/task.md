# Track lots and expiry dates in the warehouse stock tool

The package below reads a product catalog, a line `---` and a stock journal from standard input, applies the journal to the warehouse stock and prints an audit log and three reports. It is split across twelve modules:

- `src/dates.gls`: `Date` (fields `year`, `month`, `day`; methods `key`, `is_before`, `iso`) and `parse_date(text: String) -> Option[Date]`.
- `src/validate.gls`: `MAX_QTY`, `valid_sku`, `valid_location`, `parse_digits`, `parse_quantity`, `parse_delta`.
- `src/products.gls`: `Product`, `Catalog` (methods `has`, `name_of`) and `parse_catalog(lines: List[String]) -> Result[Catalog, String]`.
- `src/commands.gls`: the `Command` enum, `JournalLine { date: Date, command: Command }` and `sku_of`.
- `src/parse.gls`: `parse_line(line: String) -> Result[JournalLine, String]`.
- `src/stock.gls`: the `StockError` enum, `explain(error: StockError) -> String`, and `Stock` with `Stock.empty()`, `on_hand(sku: String, location: String) -> Int`, `total(sku: String) -> Int`, `locations(sku: String) -> List[String]`, `skus() -> List[String]`, `put` and `take`.
- `src/allocate.gls`: `Pick` and `allocate`, which plans a shipment.
- `src/audit_log.gls`: the `AuditEntry` enum, `format_entry(entry: AuditEntry) -> String` and `entry_sku`.
- `src/engine.gls`: `apply(stock: Stock, catalog: Catalog, line: JournalLine) -> Result[(Stock, List[AuditEntry]), StockError]`.
- `src/reports.gls`: `stock_report(stock: Stock, catalog: Catalog) -> List[String]`, `reorder_report(stock: Stock, catalog: Catalog) -> List[String]` and `activity_report(entries: List[AuditEntry]) -> List[String]`.
- `src/session.gls`: `Session { stock: Stock, audit: List[AuditEntry] }` and `run(catalog: Catalog, lines: List[String]) -> Result[Session, String]`.
- `src/main.gls`: the entry point.

Today the stock holds a single quantity for each SKU at each location. Change it to track **lots**: every receipt names a lot id and an expiry date, shipping takes the lots that expire first, and expired stock is never shipped.

## Definitions

- A **lot** is identified by its SKU and its lot id. A lot id is 1 to 12 characters, each an uppercase ASCII letter, a digit or `-`. Lot ids compare as strings, so `L10` comes before `L9`.
- A lot is **expired on** date D when its expiry date is before D. A lot whose expiry date is D can still be shipped on D.
- **Expiry order** means by expiry date, then by lot id.
- A line's **date** is the date at the start of the journal line; it is `line.date` in `apply`.
- Every stored quantity stays positive. A lot whose quantity at a location reaches 0 is no longer held there, and a location that holds no lots of a SKU doesn't appear in `locations`.

## What to change

1. **Commands** (`src/commands.gls`). The variants of `Command` become exactly:

   ```glass
   Receive(sku: String, location: String, qty: Int, lot: String, expiry: Date),
   Ship(sku: String, qty: Int),
   Adjust(sku: String, location: String, lot: String, delta: Int),
   Transfer(sku: String, source: String, target: String, qty: Int),
   Discard(sku: String, location: String),
   ```

2. **Parsing** (`parse_line`). The journal forms become:

   ```
   DATE receive SKU LOCATION QTY LOT EXPIRY
   DATE ship SKU QTY
   DATE adjust SKU LOCATION LOT DELTA
   DATE transfer SKU FROM TO QTY
   DATE discard SKU LOCATION
   ```

   `ship` and `transfer` are unchanged. The argument counts are now 5 for `receive`, 4 for `adjust` and 2 for `discard`, reported with the existing message (``"`receive` takes 5 arguments, got 3"``). As before, the arguments are checked from left to right after the count, each with its existing message, plus two new ones:
   - ``"invalid lot `X`"`` when LOT isn't a valid lot id;
   - ``"invalid expiry date `X`"`` when EXPIRY isn't a date that `parse_date` accepts.

   So `2026-03-01 receive A-100 MAIN 0 l1 x` gives the quantity error, and `2026-03-01 receive A-100 MAIN 5 l1 x` gives ``"invalid lot `l1`"``.

3. **Stock** (`src/stock.gls`).
   - Add `pub struct Lot { id: String, expiry: Date, qty: Int }` (in this field order).
   - Add the method `pub fn lots(self, sku: String, location: String) -> List[Lot]`: the lots of `sku` held at `location`, in expiry order, each with its quantity at that location; `[]` when there are none.
   - `Stock.empty()`, `on_hand`, `total`, `locations` and `skus` keep their signatures and meaning, counting every lot (expired ones too). How `Stock` stores its data, and `put` and `take`, are up to you; the hidden tests don't use them.
   - Add three variants to `StockError`, with these `explain` messages:
     - `Expired(sku: String, have: Int, want: Int)`: ``"not enough unexpired `A-100`: have 5, want 8"``
     - `UnknownLot(sku: String, location: String, lot: String)`: ``"no lot `L1` of `A-100` at MAIN"``
     - `LotMismatch(sku: String, lot: String, expiry: Date)`: ``"lot `L1` of `A-100` already expires 2026-05-01"`` (the date written with `iso`)

4. **Allocation** (`src/allocate.gls`). `Pick` becomes `pub struct Pick { location: String, lot: String, qty: Int }`, and the signature becomes `pub fn allocate(stock: Stock, sku: String, qty: Int, today: Date) -> Result[List[Pick], StockError]`. It plans a shipment first-expired, first-out: it considers every lot of `sku` at every location that isn't expired on `today`, ordered by expiry date, then lot id, then location, and takes as much of each as it holds until `qty` is covered. Errors, checked in this order:
   - `NotEnough(sku, have: H, want: qty)` when the total held, expired lots included, is less than `qty` (H is that total);
   - `Expired(sku, have: U, want: qty)` when the total of the lots not expired on `today` is less than `qty` (U is that total).

5. **Applying commands** (`apply` in `src/engine.gls`). As before, `stock` itself is not changed, and `UnknownProduct(sku)` comes first when the command's SKU isn't in the catalog (for `Discard` too). Then:
   - **Receive** adds `qty` to the lot `lot` at `location`, creating it if needed. If the SKU already holds a lot with this id, at any location, whose expiry date differs from `expiry`, it fails with `LotMismatch(sku, lot, expiry: E)`, where E is the held lot's expiry date. A lot id that is no longer held anywhere can be received again with any expiry date. One `Received` entry.
   - **Ship** takes the picks of `allocate(stock, sku: sku, qty: qty, today: <the line's date>)`, failing with its errors. One `Shipped` entry per pick, in pick order.
   - **Adjust** changes the quantity of lot `lot` at `location` by `delta`. It fails with `UnknownLot(sku, location, lot)` when that lot isn't held at that location (whatever the sign of `delta`), and with `NotEnough(sku, have: Q, want: -delta)` when `delta` is negative and the lot's quantity Q there is less than `-delta`. Expiry doesn't matter. One `Adjusted` entry.
   - **Transfer** fails with `NotEnough(sku, have: H, want: qty)` when `source` holds less than `qty` (H is `on_hand` at `source`). Otherwise it takes `qty` from the lots at `source` in expiry order, **expired lots included**, as much of each as needed, and adds each part at `target` to the lot with the same id and expiry date. One `Moved` entry per lot moved, in that order.
   - **Discard** removes every lot of the SKU at `location` that is expired on the line's date. One `Discarded` entry per lot removed, in expiry order, with the quantity removed. When nothing there is expired (or nothing is held there) it succeeds with no entries and the stock unchanged.

6. **Audit log** (`src/audit_log.gls`). The variants of `AuditEntry` become exactly:

   ```glass
   Received(date: Date, sku: String, location: String, lot: String, expiry: Date, qty: Int),
   Shipped(date: Date, sku: String, location: String, lot: String, qty: Int),
   Adjusted(date: Date, sku: String, location: String, lot: String, delta: Int),
   Moved(date: Date, sku: String, source: String, target: String, lot: String, qty: Int),
   Discarded(date: Date, sku: String, location: String, lot: String, qty: Int),
   ```

   `date` is the line's date. `format_entry` gives:
   - `"2026-03-01 received 50 x A-100 lot L1 at MAIN, expires 2026-09-30"`
   - `"2026-03-02 shipped 20 x A-100 lot L1 from MAIN"`
   - `"2026-03-02 adjusted A-100 lot L1 at MAIN by -3"` (a positive delta is still written `+3`)
   - `"2026-03-03 moved 10 x A-100 lot L1 from MAIN to B2"`
   - `"2026-03-04 discarded 5 x A-100 lot L1 at MAIN"`

7. **Reports** (`src/reports.gls`).
   - `stock_report` groups by lot. For each SKU held anywhere, sorted, the line `"A-100 Paracetamol 500mg: 45"` is unchanged (SKU, catalog name, total). Under it, for each lot of the SKU in expiry order, a line `"  lot L1, expires 2026-05-01: 30"` (two spaces; the lot's total over every location), then a line `"    MAIN: 20"` (four spaces) for each location holding that lot, sorted by location.
   - `reorder_report` is unchanged: it counts every lot, expired ones too.
   - `activity_report` adds the discarded total at the end of every line: `"A-100: received 50, shipped 20, adjusted -3, moved 10, discarded 5"` (`discarded 0` when there were none).

Keep every other behavior, message and signature as it is. `session.gls` and `main.gls` need no change: a failing line is still reported as `"line N: message"`, for example ``"line 4: not enough unexpired `A-100`: have 5, want 6"``.

The hidden tests call `parse_date`, the `Date` methods, `parse_catalog`, `Catalog.has` and `name_of`, `parse_line`, `Stock.empty`, `lots`, `on_hand`, `total`, `locations`, `allocate`, `apply`, `explain`, `format_entry`, `stock_report`, `reorder_report`, `activity_report` and `run`, and build `Date`, `Lot`, `Pick` and `JournalLine` values and `Command`, `StockError` and `AuditEntry` variants to compare against. No capabilities are needed beyond `io`, which `main` already declares.

Reply with every file you change, in full.
