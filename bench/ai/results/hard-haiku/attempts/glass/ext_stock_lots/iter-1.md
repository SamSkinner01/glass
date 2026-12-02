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
/// right ("invalid SKU `X`", "invalid location `X`", the quantity, lot, expiry or adjustment
/// message); then "`transfer` needs two different locations".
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
            let lot = lot(args[3])?
            let expiry = expiry(args[4])?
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
            let lot = lot(args[2])?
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

/// A lot id: 1 to 12 characters, each an uppercase ASCII letter, a digit or `-`.
fn lot(text: String) -> Result[String, String] {
    let cs = text.chars()
    let valid = cs.len() >= 1 && cs.len() <= 12 && cs.all(fn(c) => (c >= 'A' && c <= 'Z') || c.is_digit() || c == '-')
    if !valid {
        return Err("invalid lot `${text}`")
    }
    Ok(text)
}

fn expiry(text: String) -> Result[Date, String] {
    parse_date(text).ok_or("invalid expiry date `${text}`")
}
```


```glass path=src/stock.gls
use dates.{Date}

/// Why a command can't be applied to the stock.
pub enum StockError {
    UnknownProduct(sku: String),
    NotEnough(sku: String, have: Int, want: Int),
    /// Not enough stock that hasn't expired.
    Expired(sku: String, have: Int, want: Int),
    UnknownLot(sku: String, location: String, lot: String),
    LotMismatch(sku: String, lot: String, expiry: Date),
}

/// A message for people, such as "unknown product `A-100`" or "not enough `A-100`: have 5, want 8".
pub fn explain(error: StockError) -> String {
    match error {
        StockError.UnknownProduct(sku) => "unknown product `${sku}`",
        StockError.NotEnough(sku, have, want) => "not enough `${sku}`: have ${have}, want ${want}",
        StockError.Expired(sku, have, want) => "not enough unexpired `${sku}`: have ${have}, want ${want}",
        StockError.UnknownLot(sku, location, lot) => "no lot `${lot}` of `${sku}` at ${location}",
        StockError.LotMismatch(sku, lot, expiry) => "lot `${lot}` of `${sku}` already expires ${expiry.iso()}",
    }
}

/// One lot of a SKU at one location: its id, its expiry date and its quantity there.
pub struct Lot {
    id: String,
    expiry: Date,
    qty: Int,
}

/// How much of each SKU is at each location, lot by lot. Every stored quantity is positive: a lot
/// whose quantity reaches 0 is dropped, and so are a location with no lots and a SKU with no
/// locations.
pub struct Stock {
    /// SKU, then location, then lot id, to the lot held at that location.
    levels: Map[String, Map[String, Map[String, Lot]]],
}

impl Stock {
    /// No stock anywhere.
    pub fn empty() -> Self {
        Stock { levels: [:] }
    }

    /// The lots of `sku` held at `location`, in expiry order (by expiry date, then lot id), each with
    /// its quantity there; `[]` when there are none.
    pub fn lots(self, sku: String, location: String) -> List[Lot] {
        lots_at(self, sku: sku, location: location).values().sorted_by(fn(l) => (l.expiry.key(), l.id))
    }

    /// The quantity of `sku` at `location`, 0 when there is none.
    pub fn on_hand(self, sku: String, location: String) -> Int {
        lots_at(self, sku: sku, location: location).values().map(fn(l) => l.qty).sum()
    }

    /// The quantity of `sku` over every location.
    pub fn total(self, sku: String) -> Int {
        var sum = 0
        for location in self.locations(sku) {
            sum += self.on_hand(sku: sku, location: location)
        }
        sum
    }

    /// The locations holding `sku`, sorted.
    pub fn locations(self, sku: String) -> List[String] {
        match self.levels.get(sku) {
            Some(at) => at.keys().sorted(),
            None => [],
        }
    }

    /// The SKUs held anywhere, sorted.
    pub fn skus(self) -> List[String] {
        self.levels.keys().sorted()
    }

    /// Adds `qty` of lot `lot` (with its expiry date) of `sku` at `location`.
    pub fn put(var self, sku: String, location: String, lot: String, expiry: Date, qty: Int)
        requires qty > 0
    {
        var at = self.levels.get(sku).unwrap_or([:])
        var here = at.get(location).unwrap_or([:])
        let have = match here.get(lot) {
            Some(held) => held.qty,
            None => 0,
        }
        here[lot] = Lot { id: lot, expiry: expiry, qty: have + qty }
        at[location] = here
        self.levels[sku] = at
    }

    /// Takes `qty` of lot `lot` of `sku` from `location`. Fails with UnknownLot when that lot isn't
    /// held there, and with NotEnough, naming the lot's quantity there, when it holds less than `qty`.
    pub fn take(var self, sku: String, location: String, lot: String, qty: Int) -> Result[(), StockError]
        requires qty > 0
    {
        let here = lots_at(self, sku: sku, location: location)
        let current = match here.get(lot) {
            Some(held) => held,
            None => return Err(StockError.UnknownLot(sku: sku, location: location, lot: lot)),
        }
        if current.qty < qty {
            return Err(StockError.NotEnough(sku: sku, have: current.qty, want: qty))
        }
        var kept = here
        if current.qty == qty {
            kept.remove(lot)
        } else {
            kept[lot] = Lot { id: lot, expiry: current.expiry, qty: current.qty - qty }
        }
        var at = self.levels[sku]
        if kept.is_empty() {
            at.remove(location)
        } else {
            at[location] = kept
        }
        if at.is_empty() {
            self.levels.remove(sku)
        } else {
            self.levels[sku] = at
        }
        Ok(())
    }
}

/// The lots of `sku` at `location`, by lot id; empty when there are none.
fn lots_at(stock: Stock, sku: String, location: String) -> Map[String, Lot] {
    match stock.levels.get(sku) {
        Some(at) => at.get(location).unwrap_or([:]),
        None => [:],
    }
}
```


```glass path=src/allocate.gls
use dates.{Date}
use stock.{Stock, StockError}

/// One part of a shipment: how much of one lot to take from one location.
pub struct Pick {
    location: String,
    lot: String,
    qty: Int,
}

/// Plans a shipment first-expired, first-out: every lot of `sku` at every location that isn't
/// expired on `today`, in expiry order, then lot id, then location, as much of each as is needed
/// until `qty` is covered. Fails with NotEnough when the total held is less than `qty`, and with
/// Expired when the unexpired total is less than `qty`.
pub fn allocate(stock: Stock, sku: String, qty: Int, today: Date) -> Result[List[Pick], StockError] {
    let total = stock.total(sku)
    if total < qty {
        return Err(StockError.NotEnough(sku: sku, have: total, want: qty))
    }
    var parts: List[(Int, String, String, Int)] = []
    var usable = 0
    for location in stock.locations(sku) {
        for lot in stock.lots(sku: sku, location: location) {
            if !lot.expiry.is_before(today) {
                parts.push((lot.expiry.key(), lot.id, location, lot.qty))
                usable += lot.qty
            }
        }
    }
    if usable < qty {
        return Err(StockError.Expired(sku: sku, have: usable, want: qty))
    }
    var picks: List[Pick] = []
    var left = qty
    for (_, lot, location, held) in parts.sorted() {
        if left == 0 {
            break
        }
        let take = held.min(left)
        picks.push(Pick { location: location, lot: lot, qty: take })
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
use dates.{Date}
use products.{Catalog}
use stock.{Lot, Stock, StockError}

/// Applies one journal line to the stock and returns the new stock with the audit entries
/// for the change, in order. `stock` itself is not changed.
///
/// The command's SKU must be in the catalog (UnknownProduct), checked first. Then:
/// - Receive adds the lot at the location, creating it if needed. A lot id the SKU already holds
///   with another expiry date is a LotMismatch.
/// - Ship takes the picks of `allocate`, first-expired first-out: one Shipped entry per pick.
/// - Adjust changes the quantity of a held lot at the location (UnknownLot when it isn't held
///   there; NotEnough when a negative delta is larger than the lot's quantity there).
/// - Transfer moves `qty` from the source's lots in expiry order, expired lots included, to the
///   target: one Moved entry per lot moved.
/// - Discard removes the lots at the location that have expired on the line's date: one
///   Discarded entry per lot removed.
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
            match held_expiry(stock, sku: sku, lot: lot) {
                Some(known) => {
                    if known != expiry {
                        return Err(StockError.LotMismatch(sku: sku, lot: lot, expiry: known))
                    }
                },
                None => {},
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
            let held = match find_lot(stock, sku: sku, location: location, lot: lot) {
                Some(found) => found,
                None => return Err(StockError.UnknownLot(sku: sku, location: location, lot: lot)),
            }
            if delta > 0 {
                out.put(sku: sku, location: location, lot: lot, expiry: held.expiry, qty: delta)
            } else if delta < 0 {
                out.take(sku: sku, location: location, lot: lot, qty: -delta)?
            }
            entries.push(
                AuditEntry.Adjusted(date: date, sku: sku, location: location, lot: lot, delta: delta),
            )
        },
        Command.Transfer(sku, source, target, qty) => {
            let have = stock.on_hand(sku: sku, location: source)
            if have < qty {
                return Err(StockError.NotEnough(sku: sku, have: have, want: qty))
            }
            var left = qty
            for lot in stock.lots(sku: sku, location: source) {
                if left == 0 {
                    break
                }
                let part = lot.qty.min(left)
                out.take(sku: sku, location: source, lot: lot.id, qty: part)?
                out.put(sku: sku, location: target, lot: lot.id, expiry: lot.expiry, qty: part)
                entries.push(
                    AuditEntry.Moved(
                        date: date,
                        sku: sku,
                        source: source,
                        target: target,
                        lot: lot.id,
                        qty: part,
                    ),
                )
                left -= part
            }
        },
        Command.Discard(sku, location) => {
            for lot in stock.lots(sku: sku, location: location) {
                if lot.expiry.is_before(date) {
                    out.take(sku: sku, location: location, lot: lot.id, qty: lot.qty)?
                    entries.push(
                        AuditEntry.Discarded(
                            date: date,
                            sku: sku,
                            location: location,
                            lot: lot.id,
                            qty: lot.qty,
                        ),
                    )
                }
            }
        },
    }
    Ok((out, entries))
}

/// The expiry date of the lot `lot` wherever the SKU holds it, if it holds it anywhere.
fn held_expiry(stock: Stock, sku: String, lot: String) -> Option[Date] {
    for location in stock.locations(sku) {
        for held in stock.lots(sku: sku, location: location) {
            if held.id == lot {
                return Some(held.expiry)
            }
        }
    }
    None
}

/// The lot `lot` of `sku` held at `location`, if there is one.
fn find_lot(stock: Stock, sku: String, location: String, lot: String) -> Option[Lot] {
    for held in stock.lots(sku: sku, location: location) {
        if held.id == lot {
            return Some(held)
        }
    }
    None
}
```


```glass path=src/reports.gls
use audit_log.{AuditEntry, entry_sku}
use products.{Catalog}
use stock.{Stock}

/// The stock report. For each SKU held anywhere, sorted, a line "A-100 Paracetamol 500mg: 45"
/// (SKU, catalog name, total), then for each lot of the SKU in expiry order a line
/// "  lot L1, expires 2026-05-01: 30" (the lot's total over every location), then a line
/// "    MAIN: 20" (four spaces) for each location holding that lot, sorted.
pub fn stock_report(stock: Stock, catalog: Catalog) -> List[String] {
    var lines: List[String] = []
    for sku in stock.skus() {
        lines.push("${sku} ${catalog.name_of(sku)}: ${stock.total(sku)}")
        lines = lines + lot_lines(stock, sku)
    }
    lines
}

/// The products, in catalog order, whose total stock is below their reorder level:
/// "A-100 Paracetamol 500mg: 5 on hand, reorder level 20". Counts every lot, expired ones too.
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

/// The stock report lines under one SKU: each lot in expiry order, then its locations.
fn lot_lines(stock: Stock, sku: String) -> List[String] {
    var rows: List[(Int, String, String, Int, String)] = []
    for location in stock.locations(sku) {
        for lot in stock.lots(sku: sku, location: location) {
            rows.push((lot.expiry.key(), lot.id, location, lot.qty, lot.expiry.iso()))
        }
    }
    let ordered = rows.sorted()
    var lines: List[String] = []
    var done: List[String] = []
    for row in ordered {
        if done.contains(row.1) {
            continue
        }
        done.push(row.1)
        let same = ordered.filter(fn(r) => r.1 == row.1)
        let total = same.map(fn(r) => r.3).sum()
        lines.push("  lot ${row.1}, expires ${row.4}: ${total}")
        for r in same {
            lines.push("    ${r.2}: ${r.3}")
        }
    }
    lines
}

struct Activity {
    received: Int,
    shipped: Int,
    adjusted: Int,
    moved: Int,
    discarded: Int,
}
```
