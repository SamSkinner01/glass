```glass path=src/commands.gls
use dates.{Date}

/// What one journal line does to the stock.
pub enum Command {
    Receive(sku: String, location: String, qty: Int, lot: String, expiry: Date),
    Ship(sku: String, qty: Int),
    Adjust(sku: String, location: String, lot: String, delta: Int),
    Transfer(sku: String, source: String, target: String, qty: Int),
    Discard(sku: String, location: String),
}

/// One line of the journal: when it happened and what happened.
pub struct JournalLine {
    date: Date,
    command: Command,
}

/// The SKU a command is about.
pub fn sku_of(command: Command) -> String {
    match command {
        Command.Receive(sku, ..) => sku,
        Command.Ship(sku, ..) => sku,
        Command.Adjust(sku, ..) => sku,
        Command.Transfer(sku, ..) => sku,
        Command.Discard(sku, ..) => sku,
    }
}
```

```glass path=src/parse.gls
use commands.{Command, JournalLine}
use dates.{Date, parse_date}
use validate.{MAX_QTY, parse_delta, parse_quantity, valid_location, valid_sku}

/// Parses one journal line: a date, a command word and its arguments, separated by any
/// whitespace.
///
///   DATE receive SKU LOCATION QTY LOT EXPIRY
///   DATE ship SKU QTY
///   DATE adjust SKU LOCATION LOT DELTA
///   DATE transfer SKU FROM TO QTY
///   DATE discard SKU LOCATION
///
/// Errors, checked in this order: "empty line"; "invalid date `X`"; "missing command";
/// "unknown command `X`"; "`VERB` takes N arguments, got M"; then each argument from left to
/// right ("invalid SKU `X`", "invalid location `X`", the quantity or adjustment message,
/// "invalid lot `X`", "invalid expiry date `X`"); then "`transfer` needs two different locations".
pub fn parse_line(line: String) -> Result[JournalLine, String] {
    let words = line.split_whitespace()
    if words.is_empty() {
        return Err("empty line")
    }
    let date = parse_date(words[0]).ok_or("invalid date `${words[0]}`")?
    if words.len() == 1 {
        return Err("missing command")
    }
    let command = parse_command(words[1], args: words.skip(2))?
    Ok(JournalLine { date, command })
}

fn parse_command(verb: String, args: List[String]) -> Result[Command, String] {
    match verb {
        "receive" => {
            expect_args(verb, args: args, count: 5)?
            let sku = sku(args[0])?
            let location = location(args[1])?
            let qty = quantity(args[2])?
            let lot = lot_id(args[3])?
            let expiry = expiry_date(args[4])?
            Ok(Command.Receive(sku: sku, location: location, qty: qty, lot: lot, expiry: expiry))
        },
        "ship" => {
            expect_args(verb, args: args, count: 2)?
            let sku = sku(args[0])?
            let qty = quantity(args[1])?
            Ok(Command.Ship(sku: sku, qty: qty))
        },
        "adjust" => {
            expect_args(verb, args: args, count: 4)?
            let sku = sku(args[0])?
            let location = location(args[1])?
            let lot = lot_id(args[2])?
            let delta = delta(args[3])?
            Ok(Command.Adjust(sku: sku, location: location, lot: lot, delta: delta))
        },
        "transfer" => {
            expect_args(verb, args: args, count: 4)?
            let sku = sku(args[0])?
            let source = location(args[1])?
            let target = location(args[2])?
            let qty = quantity(args[3])?
            if source == target {
                return Err("`transfer` needs two different locations")
            }
            Ok(Command.Transfer(sku: sku, source: source, target: target, qty: qty))
        },
        "discard" => {
            expect_args(verb, args: args, count: 2)?
            let sku = sku(args[0])?
            let location = location(args[1])?
            Ok(Command.Discard(sku: sku, location: location))
        },
        other => Err("unknown command `${other}`"),
    }
}

fn expect_args(verb: String, args: List[String], count: Int) -> Result[(), String] {
    if args.len() != count {
        return Err("`${verb}` takes ${count} arguments, got ${args.len()}")
    }
    Ok(())
}

fn sku(text: String) -> Result[String, String] {
    if !valid_sku(text) {
        return Err("invalid SKU `${text}`")
    }
    Ok(text)
}

fn location(text: String) -> Result[String, String] {
    if !valid_location(text) {
        return Err("invalid location `${text}`")
    }
    Ok(text)
}

fn quantity(text: String) -> Result[Int, String] {
    parse_quantity(text).ok_or("quantity must be a whole number from 1 to ${MAX_QTY}, got `${text}`")
}

fn delta(text: String) -> Result[Int, String] {
    let message = "adjustment must be a non-zero whole number from -${MAX_QTY} to ${MAX_QTY}, got `${text}`"
    parse_delta(text).ok_or(message)
}

/// A lot id is 1 to 12 characters, each an uppercase ASCII letter, a digit or `-`.
fn lot_id(text: String) -> Result[String, String] {
    let cs = text.chars()
    let ok = !cs.is_empty() && cs.len() <= 12 && cs.all(fn(c) => (c >= 'A' && c <= 'Z') || c.is_digit() || c == '-')
    if !ok {
        return Err("invalid lot `${text}`")
    }
    Ok(text)
}

fn expiry_date(text: String) -> Result[Date, String] {
    parse_date(text).ok_or("invalid expiry date `${text}`")
}
```

```glass path=src/stock.gls
use dates.{Date}

/// Why a command can't be applied to the stock.
pub enum StockError {
    UnknownProduct(sku: String),
    NotEnough(sku: String, have: Int, want: Int),
    Expired(sku: String, have: Int, want: Int),
    UnknownLot(sku: String, location: String, lot: String),
    LotMismatch(sku: String, lot: String, expiry: Date),
}

/// A message for people: "unknown product `A-100`" or "not enough `A-100`: have 5, want 8", and so on.
pub fn explain(error: StockError) -> String {
    match error {
        StockError.UnknownProduct(sku) => "unknown product `${sku}`",
        StockError.NotEnough(sku, have, want) => "not enough `${sku}`: have ${have}, want ${want}",
        StockError.Expired(sku, have, want) => {
            "not enough unexpired `${sku}`: have ${have}, want ${want}"
        },
        StockError.UnknownLot(sku, location, lot) => "no lot `${lot}` of `${sku}` at ${location}",
        StockError.LotMismatch(sku, lot, expiry) => {
            "lot `${lot}` of `${sku}` already expires ${expiry.iso()}"
        },
    }
}

/// One lot of a SKU at one location: its id, its expiry date and the quantity held there.
pub struct Lot {
    id: String,
    expiry: Date,
    qty: Int,
}

/// A positive quantity of one lot of one SKU at one location.
pub struct Held {
    sku: String,
    location: String,
    lot: String,
    expiry: Date,
    qty: Int,
}

/// Every lot of every SKU at every location. Each (SKU, location, lot) appears at most once
/// and every stored quantity is positive.
pub struct Stock {
    held: List[Held],
}

impl Stock {
    /// No stock anywhere.
    pub fn empty() -> Self {
        Stock { held: [] }
    }

    /// The quantity of `sku` at `location` over every lot, 0 when there is none.
    pub fn on_hand(self, sku: String, location: String) -> Int {
        self.held
            .filter(fn(h) => h.sku == sku && h.location == location)
            .map(fn(h) => h.qty)
            .sum()
    }

    /// The quantity of `sku` over every location and lot.
    pub fn total(self, sku: String) -> Int {
        self.held.filter(fn(h) => h.sku == sku).map(fn(h) => h.qty).sum()
    }

    /// The locations holding `sku`, sorted.
    pub fn locations(self, sku: String) -> List[String] {
        self.held.filter(fn(h) => h.sku == sku).map(fn(h) => h.location).unique().sorted()
    }

    /// The SKUs held anywhere, sorted.
    pub fn skus(self) -> List[String] {
        self.held.map(fn(h) => h.sku).unique().sorted()
    }

    /// The lots of `sku` held at `location`, in expiry order (expiry date, then lot id).
    pub fn lots(self, sku: String, location: String) -> List[Lot] {
        let here = self.held.filter(fn(h) => h.sku == sku && h.location == location)
        here
            .map(fn(h) => Lot { id: h.lot, expiry: h.expiry, qty: h.qty })
            .sorted_by(fn(l) => (l.expiry.key(), l.id))
    }

    /// Everything held of `sku`, ordered by expiry date, then lot id, then location.
    pub fn held_of(self, sku: String) -> List[Held] {
        self.held
            .filter(fn(h) => h.sku == sku)
            .sorted_by(fn(h) => (h.expiry.key(), h.lot, h.location))
    }

    /// The held quantity of one lot at one location, if any.
    pub fn find_held(self, sku: String, location: String, lot: String) -> Option[Held] {
        self.held.find(fn(h) => h.sku == sku && h.location == location && h.lot == lot)
    }

    /// The expiry date of lot `lot` of `sku` wherever it is held, if it is held anywhere.
    pub fn lot_expiry(self, sku: String, lot: String) -> Option[Date] {
        self.held.find(fn(h) => h.sku == sku && h.lot == lot).map(fn(h) => h.expiry)
    }

    /// Adds `qty` of lot `lot` of `sku` at `location`, creating the lot there if needed.
    pub fn put(var self, sku: String, location: String, lot: String, expiry: Date, qty: Int)
        requires qty > 0
    {
        var found = false
        var next: List[Held] = []
        for h in self.held {
            if h.sku == sku && h.location == location && h.lot == lot {
                var updated = h
                updated.qty += qty
                next.push(updated)
                found = true
            } else {
                next.push(h)
            }
        }
        if !found {
            next.push(Held { sku, location, lot, expiry, qty })
        }
        self.held = next
    }

    /// Takes `qty` of lot `lot` of `sku` from `location`. Fails with UnknownLot when the lot
    /// isn't held there and NotEnough when it holds less than `qty`.
    pub fn take(var self, sku: String, location: String, lot: String, qty: Int) -> Result[(), StockError]
        requires qty > 0
    {
        let current = match self.find_held(sku: sku, location: location, lot: lot) {
            Some(h) => h,
            None => return Err(StockError.UnknownLot(sku: sku, location: location, lot: lot)),
        }
        if current.qty < qty {
            return Err(StockError.NotEnough(sku: sku, have: current.qty, want: qty))
        }
        var next: List[Held] = []
        for h in self.held {
            if h.sku == sku && h.location == location && h.lot == lot {
                if h.qty > qty {
                    var updated = h
                    updated.qty -= qty
                    next.push(updated)
                }
            } else {
                next.push(h)
            }
        }
        self.held = next
        Ok(())
    }
}
```

```glass path=src/allocate.gls
use dates.{Date}
use stock.{Stock, StockError}

/// One part of a shipment: how much to take from one lot at one location.
pub struct Pick {
    location: String,
    lot: String,
    qty: Int,
}

/// Plans where to take `qty` of `sku` from, first-expired, first-out: every lot of the SKU at
/// every location that isn't expired on `today`, by expiry date, then lot id, then location,
/// as much of each as it holds until `qty` is covered. Fails with NotEnough, naming the total
/// held (expired lots included), when the warehouse holds less than `qty`, and with Expired,
/// naming the total of the unexpired lots, when those hold less than `qty`.
pub fn allocate(stock: Stock, sku: String, qty: Int, today: Date) -> Result[List[Pick], StockError] {
    let total = stock.total(sku)
    if total < qty {
        return Err(StockError.NotEnough(sku: sku, have: total, want: qty))
    }
    let usable = stock.held_of(sku).filter(fn(h) => !h.expiry.is_before(today))
    let unexpired = usable.map(fn(h) => h.qty).sum()
    if unexpired < qty {
        return Err(StockError.Expired(sku: sku, have: unexpired, want: qty))
    }
    var picks: List[Pick] = []
    var left = qty
    for h in usable {
        if left == 0 {
            break
        }
        let take = h.qty.min(left)
        picks.push(Pick { location: h.location, lot: h.lot, qty: take })
        left -= take
    }
    Ok(picks)
}
```

```glass path=src/audit_log.gls
use dates.{Date}

/// One change to the stock, as recorded in the audit log.
pub enum AuditEntry {
    Received(date: Date, sku: String, location: String, lot: String, expiry: Date, qty: Int),
    Shipped(date: Date, sku: String, location: String, lot: String, qty: Int),
    Adjusted(date: Date, sku: String, location: String, lot: String, delta: Int),
    Moved(date: Date, sku: String, source: String, target: String, lot: String, qty: Int),
    Discarded(date: Date, sku: String, location: String, lot: String, qty: Int),
}

/// One audit log line:
///   "2026-03-01 received 50 x A-100 lot L1 at MAIN, expires 2026-09-30"
///   "2026-03-02 shipped 20 x A-100 lot L1 from MAIN"
///   "2026-03-02 adjusted A-100 lot L1 at MAIN by -3" (a positive delta is written "+3")
///   "2026-03-03 moved 10 x A-100 lot L1 from MAIN to B2"
///   "2026-03-04 discarded 5 x A-100 lot L1 at MAIN"
pub fn format_entry(entry: AuditEntry) -> String {
    match entry {
        AuditEntry.Received(date, sku, location, lot, expiry, qty) => {
            "${date.iso()} received ${qty} x ${sku} lot ${lot} at ${location}, expires ${expiry.iso()}"
        },
        AuditEntry.Shipped(date, sku, location, lot, qty) => {
            "${date.iso()} shipped ${qty} x ${sku} lot ${lot} from ${location}"
        },
        AuditEntry.Adjusted(date, sku, location, lot, delta) => {
            "${date.iso()} adjusted ${sku} lot ${lot} at ${location} by ${signed(delta)}"
        },
        AuditEntry.Moved(date, sku, source, target, lot, qty) => {
            "${date.iso()} moved ${qty} x ${sku} lot ${lot} from ${source} to ${target}"
        },
        AuditEntry.Discarded(date, sku, location, lot, qty) => {
            "${date.iso()} discarded ${qty} x ${sku} lot ${lot} at ${location}"
        },
    }
}

/// The SKU an entry is about.
pub fn entry_sku(entry: AuditEntry) -> String {
    match entry {
        AuditEntry.Received(sku, ..) => sku,
        AuditEntry.Shipped(sku, ..) => sku,
        AuditEntry.Adjusted(sku, ..) => sku,
        AuditEntry.Moved(sku, ..) => sku,
        AuditEntry.Discarded(sku, ..) => sku,
    }
}

fn signed(n: Int) -> String {
    if n > 0 { "+${n}" } else { "${n}" }
}
```

```glass path=src/engine.gls
use allocate.{allocate}
use audit_log.{AuditEntry}
use commands.{Command, JournalLine, sku_of}
use products.{Catalog}
use stock.{Stock, StockError}

/// Applies one journal line to the stock and returns the new stock with the audit entries
/// for the change, in order. `stock` itself is not changed.
///
/// The command's SKU must be in the catalog (UnknownProduct), checked first. Then:
/// - Receive adds the quantity to the lot at the location (LotMismatch when the SKU already
///   holds that lot id with another expiry date): one Received entry.
/// - Ship takes the picks of `allocate` for the line's date: one Shipped entry per pick.
/// - Adjust changes a lot's quantity at the location (UnknownLot, NotEnough): one Adjusted entry.
/// - Transfer moves the quantity from the source's lots in expiry order, expired ones included:
///   one Moved entry per lot moved.
/// - Discard removes the lots at the location that are expired on the line's date: one
///   Discarded entry per lot.
pub fn apply(
    stock: Stock,
    catalog: Catalog,
    line: JournalLine,
) -> Result[(Stock, List[AuditEntry]), StockError] {
    let date = line.date
    let sku = sku_of(line.command)
    if !catalog.has(sku) {
        return Err(StockError.UnknownProduct(sku: sku))
    }
    var out = stock
    var entries: List[AuditEntry] = []
    match line.command {
        Command.Receive(sku, location, qty, lot, expiry) => {
            match stock.lot_expiry(sku: sku, lot: lot) {
                Some(held) if held != expiry => {
                    return Err(StockError.LotMismatch(sku: sku, lot: lot, expiry: held))
                },
                _ => {},
            }
            out.put(sku: sku, location: location, lot: lot, expiry: expiry, qty: qty)
            entries.push(
                AuditEntry.Received(
                    date: date,
                    sku: sku,
                    location: location,
                    lot: lot,
                    expiry: expiry,
                    qty: qty,
                ),
            )
        },
        Command.Ship(sku, qty) => {
            for pick in allocate(stock, sku: sku, qty: qty, today: date)? {
                out.take(sku: sku, location: pick.location, lot: pick.lot, qty: pick.qty)?
                entries.push(
                    AuditEntry.Shipped(
                        date: date,
                        sku: sku,
                        location: pick.location,
                        lot: pick.lot,
                        qty: pick.qty,
                    ),
                )
            }
        },
        Command.Adjust(sku, location, lot, delta) => {
            let held = match stock.find_held(sku: sku, location: location, lot: lot) {
                Some(h) => h,
                None => return Err(StockError.UnknownLot(sku: sku, location: location, lot: lot)),
            }
            if delta < 0 && held.qty < -delta {
                return Err(StockError.NotEnough(sku: sku, have: held.qty, want: -delta))
            }
            if delta > 0 {
                out.put(sku: sku, location: location, lot: lot, expiry: held.expiry, qty: delta)
            } else {
                out.take(sku: sku, location: location, lot: lot, qty: -delta)?
            }
            entries.push(
                AuditEntry.Adjusted(
                    date: date,
                    sku: sku,
                    location: location,
                    lot: lot,
                    delta: delta,
                ),
            )
        },
        Command.Transfer(sku, source, target, qty) => {
            let have = stock.on_hand(sku: sku, location: source)
            if have < qty {
                return Err(StockError.NotEnough(sku: sku, have: have, want: qty))
            }
            var left = qty
            for l in stock.lots(sku: sku, location: source) {
                if left == 0 {
                    break
                }
                let part = l.qty.min(left)
                out.take(sku: sku, location: source, lot: l.id, qty: part)?
                out.put(sku: sku, location: target, lot: l.id, expiry: l.expiry, qty: part)
                entries.push(
                    AuditEntry.Moved(
                        date: date,
                        sku: sku,
                        source: source,
                        target: target,
                        lot: l.id,
                        qty: part,
                    ),
                )
                left -= part
            }
        },
        Command.Discard(sku, location) => {
            for l in stock.lots(sku: sku, location: location) {
                if l.expiry.is_before(date) {
                    out.take(sku: sku, location: location, lot: l.id, qty: l.qty)?
                    entries.push(
                        AuditEntry.Discarded(
                            date: date,
                            sku: sku,
                            location: location,
                            lot: l.id,
                            qty: l.qty,
                        ),
                    )
                }
            }
        },
    }
    Ok((out, entries))
}
```

```glass path=src/reports.gls
use audit_log.{AuditEntry, entry_sku}
use products.{Catalog}
use stock.{Stock}

/// The stock report. For each SKU held anywhere, sorted, a line "A-100 Paracetamol 500mg: 45"
/// (SKU, catalog name, total). Under it, for each lot in expiry order, a line
/// "  lot L1, expires 2026-05-01: 30" (two spaces; the lot's total over every location), then a
/// line "    MAIN: 20" (four spaces) for each location holding that lot, sorted.
pub fn stock_report(stock: Stock, catalog: Catalog) -> List[String] {
    var lines: List[String] = []
    for sku in stock.skus() {
        lines.push("${sku} ${catalog.name_of(sku)}: ${stock.total(sku)}")
        let held = stock.held_of(sku)
        var seen: List[String] = []
        for h in held {
            if seen.contains(h.lot) {
                continue
            }
            seen.push(h.lot)
            let mine = held.filter(fn(x) => x.lot == h.lot)
            let lot_total = mine.map(fn(x) => x.qty).sum()
            lines.push("  lot ${h.lot}, expires ${h.expiry.iso()}: ${lot_total}")
            for m in mine.sorted_by(fn(x) => x.location) {
                lines.push("    ${m.location}: ${m.qty}")
            }
        }
    }
    lines
}

/// The products, in catalog order, whose total stock is below their reorder level:
/// "A-100 Paracetamol 500mg: 5 on hand, reorder level 20".
pub fn reorder_report(stock: Stock, catalog: Catalog) -> List[String] {
    var lines: List[String] = []
    for product in catalog.products.values() {
        let total = stock.total(product.sku)
        if total < product.reorder_level {
            lines.push(
                "${product.sku} ${product.name}: ${total} on hand, reorder level ${product.reorder_level}",
            )
        }
    }
    lines
}

/// What happened to each SKU over a run of audit entries, SKUs in the order they first
/// appear: "A-100: received 50, shipped 20, adjusted -3, moved 10, discarded 5". Each number is
/// the sum over that kind of entry (adjusted is the sum of the deltas, so it may be negative).
pub fn activity_report(entries: List[AuditEntry]) -> List[String] {
    var totals: Map[String, Activity] = [:]
    for entry in entries {
        let sku = entry_sku(entry)
        if !totals.contains_key(sku) {
            totals[sku] = Activity { received: 0, shipped: 0, adjusted: 0, moved: 0, discarded: 0 }
        }
        match entry {
            AuditEntry.Received(qty, ..) => totals[sku].received += qty,
            AuditEntry.Shipped(qty, ..) => totals[sku].shipped += qty,
            AuditEntry.Adjusted(delta, ..) => totals[sku].adjusted += delta,
            AuditEntry.Moved(qty, ..) => totals[sku].moved += qty,
            AuditEntry.Discarded(qty, ..) => totals[sku].discarded += qty,
        }
    }
    totals.entries()
        .map(fn(e) => {
            let a = e.value
            "${e.key}: received ${a.received}, shipped ${a.shipped}, adjusted ${a.adjusted}, moved ${a.moved}, discarded ${a.discarded}"
        })
}

struct Activity {
    received: Int,
    shipped: Int,
    adjusted: Int,
    moved: Int,
    discarded: Int,
}
```
