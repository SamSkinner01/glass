```python path=stock.py
import copy
from dataclasses import dataclass, field

from dates import Date


@dataclass(frozen=True)
class Lot:
    """One lot of a SKU at one location: its id, its expiry date and its quantity there."""
    id: str
    expiry: Date
    qty: int


class StockError(Exception):
    """Why a command can't be applied to the stock.

    kind and the fields it sets:
      "unknown_product": sku
      "not_enough": sku, have, want
      "expired": sku, have, want (have is the quantity not expired)
      "unknown_lot": sku, location, lot
      "lot_mismatch": sku, lot, expiry (the expiry the lot already has)
    """

    def __init__(self, kind: str, sku: str, have: int | None = None, want: int | None = None,
                 location: str | None = None, lot: str | None = None, expiry: Date | None = None):
        super().__init__(kind, sku, have, want, location, lot, expiry)
        self.kind = kind
        self.sku = sku
        self.have = have
        self.want = want
        self.location = location
        self.lot = lot
        self.expiry = expiry


def explain(error: StockError) -> str:
    """A message for people, such as "unknown product `A-100`" or "no lot `L1` of `A-100` at MAIN"."""
    match error.kind:
        case "unknown_product":
            return f"unknown product `{error.sku}`"
        case "not_enough":
            return f"not enough `{error.sku}`: have {error.have}, want {error.want}"
        case "expired":
            return f"not enough unexpired `{error.sku}`: have {error.have}, want {error.want}"
        case "unknown_lot":
            return f"no lot `{error.lot}` of `{error.sku}` at {error.location}"
        case "lot_mismatch":
            return f"lot `{error.lot}` of `{error.sku}` already expires {error.expiry.iso()}"
    raise ValueError(f"unknown StockError kind {error.kind!r}")


def _expiry_order(lot: Lot) -> tuple[int, str]:
    return (lot.expiry.key(), lot.id)


@dataclass
class Stock:
    """What is held: for each SKU, its lots keyed by (location, lot id). Every stored quantity is
    positive: a lot whose quantity reaches 0 is dropped, and so is a SKU with no lots left."""
    held: dict[str, dict[tuple[str, str], Lot]] = field(default_factory=dict)

    @staticmethod
    def empty() -> "Stock":
        """No stock anywhere."""
        return Stock()

    def copy(self) -> "Stock":
        """An independent copy: changing it doesn't change this stock."""
        return Stock(held=copy.deepcopy(self.held))

    def lots(self, sku: str, location: str) -> list[Lot]:
        """The lots of `sku` held at `location`, in expiry order, each with its quantity there; [] when none."""
        found = [lot for (where, _), lot in self._of(sku).items() if where == location]
        return sorted(found, key=_expiry_order)

    def find(self, sku: str, location: str, lot: str) -> Lot | None:
        """The lot `lot` of `sku` at `location`, or None when that lot isn't held there."""
        return self._of(sku).get((location, lot))

    def expiry_of(self, sku: str, lot: str) -> Date | None:
        """The expiry date of lot `lot` of `sku` wherever it is held, or None when it isn't held anywhere."""
        for (_, held_id), found in self._of(sku).items():
            if held_id == lot:
                return found.expiry
        return None

    def on_hand(self, sku: str, location: str) -> int:
        """The quantity of `sku` at `location`, over every lot, 0 when there is none."""
        return sum(lot.qty for lot in self.lots(sku, location))

    def total(self, sku: str) -> int:
        """The quantity of `sku` over every location and lot."""
        return sum(lot.qty for lot in self._of(sku).values())

    def locations(self, sku: str) -> list[str]:
        """The locations holding `sku`, sorted."""
        return sorted({where for where, _ in self._of(sku)})

    def skus(self) -> list[str]:
        """The SKUs held anywhere, sorted."""
        return sorted(sku for sku, lots in self.held.items() if lots)

    def put(self, sku: str, location: str, lot: str, expiry: Date, qty: int) -> None:
        """Adds `qty` (> 0) of lot `lot` of `sku` at `location`, creating the lot there if needed,
        changing this stock."""
        assert qty > 0
        lots = self.held.setdefault(sku, {})
        have = lots[(location, lot)].qty if (location, lot) in lots else 0
        lots[(location, lot)] = Lot(id=lot, expiry=expiry, qty=have + qty)

    def take(self, sku: str, location: str, lot: str, qty: int) -> None:
        """Takes `qty` (> 0) of lot `lot` of `sku` from `location`, changing this stock. The lot must
        hold at least `qty` there."""
        assert qty > 0
        lots = self.held[sku]
        key = (location, lot)
        have = lots[key]
        assert qty <= have.qty
        if qty == have.qty:
            del lots[key]
        else:
            lots[key] = Lot(id=lot, expiry=have.expiry, qty=have.qty - qty)
        if not lots:
            del self.held[sku]

    def _of(self, sku: str) -> dict[tuple[str, str], Lot]:
        return self.held.get(sku, {})
```

```python path=allocate.py
from dataclasses import dataclass

from dates import Date
from stock import Stock, StockError


@dataclass(frozen=True)
class Pick:
    """One part of a shipment: how much of one lot to take from one location."""
    location: str
    lot: str
    qty: int


def allocate(stock: Stock, sku: str, qty: int, today: Date) -> list[Pick]:
    """Plans where to take `qty` of `sku` from, first-expired first-out: the lots not expired on
    `today`, in expiry order, then lot id, then location, as much of each as it holds until `qty` is
    covered. Raises StockError("not_enough") when the total held, expired lots included, is less than
    `qty`, and StockError("expired") when the unexpired total is less than `qty`. Doesn't change `stock`."""
    total = stock.total(sku)
    if total < qty:
        raise StockError("not_enough", sku, have=total, want=qty)
    usable = []
    for location in stock.locations(sku):
        for lot in stock.lots(sku, location):
            if not lot.expiry.is_before(today):
                usable.append((lot, location))
    unexpired = sum(lot.qty for lot, _ in usable)
    if unexpired < qty:
        raise StockError("expired", sku, have=unexpired, want=qty)
    usable.sort(key=lambda item: (item[0].expiry.key(), item[0].id, item[1]))
    picks = []
    left = qty
    for lot, location in usable:
        if left == 0:
            break
        take = min(lot.qty, left)
        picks.append(Pick(location=location, lot=lot.id, qty=take))
        left -= take
    return picks
```

```python path=audit_log.py
from dataclasses import dataclass

from dates import Date


@dataclass(frozen=True)
class Received:
    date: Date
    sku: str
    location: str
    lot: str
    expiry: Date
    qty: int


@dataclass(frozen=True)
class Shipped:
    date: Date
    sku: str
    location: str
    lot: str
    qty: int


@dataclass(frozen=True)
class Adjusted:
    date: Date
    sku: str
    location: str
    lot: str
    delta: int


@dataclass(frozen=True)
class Moved:
    date: Date
    sku: str
    source: str
    target: str
    lot: str
    qty: int


@dataclass(frozen=True)
class Discarded:
    date: Date
    sku: str
    location: str
    lot: str
    qty: int


AuditEntry = Received | Shipped | Adjusted | Moved | Discarded
"""One change to the stock, as recorded in the audit log."""


def format_entry(entry: AuditEntry) -> str:
    """One audit log line:
      "2026-03-01 received 50 x A-100 lot L1 at MAIN, expires 2026-09-30"
      "2026-03-02 shipped 20 x A-100 lot L1 from MAIN"
      "2026-03-02 adjusted A-100 lot L1 at MAIN by -3" (a positive delta is written "+3")
      "2026-03-03 moved 10 x A-100 lot L1 from MAIN to B2"
      "2026-03-04 discarded 5 x A-100 lot L1 at MAIN"
    """
    match entry:
        case Received(date=date, sku=sku, location=location, lot=lot, expiry=expiry, qty=qty):
            return (f"{date.iso()} received {qty} x {sku} lot {lot} at {location}, "
                    f"expires {expiry.iso()}")
        case Shipped(date=date, sku=sku, location=location, lot=lot, qty=qty):
            return f"{date.iso()} shipped {qty} x {sku} lot {lot} from {location}"
        case Adjusted(date=date, sku=sku, location=location, lot=lot, delta=delta):
            return f"{date.iso()} adjusted {sku} lot {lot} at {location} by {_signed(delta)}"
        case Moved(date=date, sku=sku, source=source, target=target, lot=lot, qty=qty):
            return f"{date.iso()} moved {qty} x {sku} lot {lot} from {source} to {target}"
        case Discarded(date=date, sku=sku, location=location, lot=lot, qty=qty):
            return f"{date.iso()} discarded {qty} x {sku} lot {lot} at {location}"
    raise TypeError(f"not an audit entry: {entry!r}")


def entry_sku(entry: AuditEntry) -> str:
    """The SKU an entry is about."""
    match entry:
        case Received(sku=sku) | Shipped(sku=sku) | Adjusted(sku=sku) | Moved(sku=sku) | Discarded(sku=sku):
            return sku
    raise TypeError(f"not an audit entry: {entry!r}")


def _signed(n: int) -> str:
    return f"+{n}" if n > 0 else f"{n}"
```

```python path=commands.py
from dataclasses import dataclass

from dates import Date


@dataclass(frozen=True)
class Receive:
    """Goods arrive at a location, as a lot with an expiry date."""
    sku: str
    location: str
    qty: int
    lot: str
    expiry: Date


@dataclass(frozen=True)
class Ship:
    """Goods leave the warehouse from the lots `allocate` picks."""
    sku: str
    qty: int


@dataclass(frozen=True)
class Adjust:
    """A stock count correction to one lot at one location."""
    sku: str
    location: str
    lot: str
    delta: int


@dataclass(frozen=True)
class Transfer:
    """Goods move from one location to another."""
    sku: str
    source: str
    target: str
    qty: int


@dataclass(frozen=True)
class Discard:
    """Expired lots are removed from a location."""
    sku: str
    location: str


Command = Receive | Ship | Adjust | Transfer | Discard


@dataclass(frozen=True)
class JournalLine:
    """One line of the journal: when it happened and what happened."""
    date: Date
    command: Command


def sku_of(command: Command) -> str:
    """The SKU a command is about."""
    match command:
        case Receive(sku=sku) | Ship(sku=sku) | Adjust(sku=sku) | Transfer(sku=sku) | Discard(sku=sku):
            return sku
    raise TypeError(f"not a command: {command!r}")
```

```python path=parse.py
from commands import Adjust, Command, Discard, JournalLine, Receive, Ship, Transfer
from dates import Date, parse_date
from validate import MAX_QTY, parse_delta, parse_quantity, valid_location, valid_sku

MAX_LOT = 12  # the longest lot id


def parse_line(line: str) -> JournalLine:
    """Parses one journal line: a date, a command word and its arguments, separated by any
    whitespace.

      DATE receive SKU LOCATION QTY LOT EXPIRY
      DATE ship SKU QTY
      DATE adjust SKU LOCATION LOT DELTA
      DATE transfer SKU FROM TO QTY
      DATE discard SKU LOCATION

    Raises ValueError, checking in this order: "empty line"; "invalid date `X`"; "missing command";
    "unknown command `X`"; "`VERB` takes N arguments, got M"; then each argument from left to
    right ("invalid SKU `X`", "invalid location `X`", the quantity, lot, expiry or adjustment
    message); then "`transfer` needs two different locations".
    """
    words = line.split()
    if not words:
        raise ValueError("empty line")
    date = parse_date(words[0])
    if date is None:
        raise ValueError(f"invalid date `{words[0]}`")
    if len(words) == 1:
        raise ValueError("missing command")
    return JournalLine(date=date, command=_parse_command(words[1], words[2:]))


def _parse_command(verb: str, args: list[str]) -> Command:
    match verb:
        case "receive":
            _expect_args(verb, args, 5)
            sku = _sku(args[0])
            location = _location(args[1])
            qty = _quantity(args[2])
            lot = _lot(args[3])
            expiry = _expiry(args[4])
            return Receive(sku=sku, location=location, qty=qty, lot=lot, expiry=expiry)
        case "ship":
            _expect_args(verb, args, 2)
            sku = _sku(args[0])
            qty = _quantity(args[1])
            return Ship(sku=sku, qty=qty)
        case "adjust":
            _expect_args(verb, args, 4)
            sku = _sku(args[0])
            location = _location(args[1])
            lot = _lot(args[2])
            delta = _delta(args[3])
            return Adjust(sku=sku, location=location, lot=lot, delta=delta)
        case "transfer":
            _expect_args(verb, args, 4)
            sku = _sku(args[0])
            source = _location(args[1])
            target = _location(args[2])
            qty = _quantity(args[3])
            if source == target:
                raise ValueError("`transfer` needs two different locations")
            return Transfer(sku=sku, source=source, target=target, qty=qty)
        case "discard":
            _expect_args(verb, args, 2)
            sku = _sku(args[0])
            location = _location(args[1])
            return Discard(sku=sku, location=location)
    raise ValueError(f"unknown command `{verb}`")


def _expect_args(verb: str, args: list[str], count: int) -> None:
    if len(args) != count:
        raise ValueError(f"`{verb}` takes {count} arguments, got {len(args)}")


def _sku(text: str) -> str:
    if not valid_sku(text):
        raise ValueError(f"invalid SKU `{text}`")
    return text


def _location(text: str) -> str:
    if not valid_location(text):
        raise ValueError(f"invalid location `{text}`")
    return text


def _quantity(text: str) -> int:
    qty = parse_quantity(text)
    if qty is None:
        raise ValueError(f"quantity must be a whole number from 1 to {MAX_QTY}, got `{text}`")
    return qty


def _delta(text: str) -> int:
    delta = parse_delta(text)
    if delta is None:
        raise ValueError(f"adjustment must be a non-zero whole number from -{MAX_QTY} to {MAX_QTY}, got `{text}`")
    return delta


def _lot(text: str) -> str:
    if not (1 <= len(text) <= MAX_LOT) or not all(_lot_char(c) for c in text):
        raise ValueError(f"invalid lot `{text}`")
    return text


def _lot_char(c: str) -> bool:
    return "A" <= c <= "Z" or "0" <= c <= "9" or c == "-"


def _expiry(text: str) -> Date:
    date = parse_date(text)
    if date is None:
        raise ValueError(f"invalid expiry date `{text}`")
    return date
```

```python path=engine.py
from allocate import allocate
from audit_log import Adjusted, AuditEntry, Discarded, Moved, Received, Shipped
from commands import Adjust, Discard, JournalLine, Receive, Ship, Transfer, sku_of
from products import Catalog
from stock import Stock, StockError


def apply(stock: Stock, catalog: Catalog, line: JournalLine) -> tuple[Stock, list[AuditEntry]]:
    """Applies one journal line to the stock and returns the new stock with the audit entries
    for the change, in order. `stock` itself is not changed. Raises StockError.

    The command's SKU must be in the catalog ("unknown_product"), checked first. Then:
    - Receive adds the lot at the location, unless the SKU already holds that lot id with another
      expiry date ("lot_mismatch"): one Received entry.
    - Ship takes the quantity from the lots `allocate` picks: one Shipped entry per pick, in pick order.
    - Adjust changes one lot at one location by delta ("unknown_lot" when that lot isn't held there,
      "not_enough" when a negative delta exceeds it): one Adjusted entry.
    - Transfer takes the quantity from the source, expired lots included ("not_enough" when it holds
      less), and adds each part at the target: one Moved entry per lot moved.
    - Discard removes the lots at the location that are expired on the line's date: one Discarded
      entry per lot removed.
    """
    date = line.date
    sku = sku_of(line.command)
    if not catalog.has(sku):
        raise StockError("unknown_product", sku)
    out = stock.copy()
    entries: list[AuditEntry] = []
    match line.command:
        case Receive(sku=sku, location=location, qty=qty, lot=lot, expiry=expiry):
            held = stock.expiry_of(sku, lot)
            if held is not None and held != expiry:
                raise StockError("lot_mismatch", sku, lot=lot, expiry=held)
            out.put(sku, location, lot, expiry, qty)
            entries.append(Received(date=date, sku=sku, location=location, lot=lot,
                                    expiry=expiry, qty=qty))
        case Ship(sku=sku, qty=qty):
            for pick in allocate(stock, sku, qty, date):
                out.take(sku, pick.location, pick.lot, pick.qty)
                entries.append(Shipped(date=date, sku=sku, location=pick.location, lot=pick.lot,
                                       qty=pick.qty))
        case Adjust(sku=sku, location=location, lot=lot, delta=delta):
            current = stock.find(sku, location, lot)
            if current is None:
                raise StockError("unknown_lot", sku, location=location, lot=lot)
            if delta > 0:
                out.put(sku, location, lot, current.expiry, delta)
            else:
                if current.qty < -delta:
                    raise StockError("not_enough", sku, have=current.qty, want=-delta)
                out.take(sku, location, lot, -delta)
            entries.append(Adjusted(date=date, sku=sku, location=location, lot=lot, delta=delta))
        case Transfer(sku=sku, source=source, target=target, qty=qty):
            have = stock.on_hand(sku, source)
            if have < qty:
                raise StockError("not_enough", sku, have=have, want=qty)
            left = qty
            for lot in stock.lots(sku, source):
                if left == 0:
                    break
                part = min(lot.qty, left)
                out.take(sku, source, lot.id, part)
                out.put(sku, target, lot.id, lot.expiry, part)
                entries.append(Moved(date=date, sku=sku, source=source, target=target,
                                     lot=lot.id, qty=part))
                left -= part
        case Discard(sku=sku, location=location):
            for lot in stock.lots(sku, location):
                if lot.expiry.is_before(date):
                    out.take(sku, location, lot.id, lot.qty)
                    entries.append(Discarded(date=date, sku=sku, location=location, lot=lot.id,
                                             qty=lot.qty))
        case _:
            raise TypeError(f"not a command: {line.command!r}")
    return out, entries
```

```python path=reports.py
from audit_log import Adjusted, AuditEntry, Discarded, Moved, Received, Shipped, entry_sku
from dates import Date
from products import Catalog
from stock import Stock


def stock_report(stock: Stock, catalog: Catalog) -> list[str]:
    """The stock report. For each SKU held anywhere, sorted, a line "A-100 Paracetamol 500mg: 45"
    (SKU, catalog name, total). Under it, for each lot of the SKU in expiry order, a line
    "  lot L1, expires 2026-05-01: 30" (the lot's total over every location), then a line
    "    MAIN: 20" (four spaces) for each location holding that lot, sorted by location."""
    lines = []
    for sku in stock.skus():
        lines.append(f"{sku} {catalog.name_of(sku)}: {stock.total(sku)}")
        lots: dict[str, tuple[Date, dict[str, int]]] = {}
        for location in stock.locations(sku):
            for lot in stock.lots(sku, location):
                _, at = lots.setdefault(lot.id, (lot.expiry, {}))
                at[location] = lot.qty
        ordered = sorted(lots.items(), key=lambda item: (item[1][0].key(), item[0]))
        for lot_id, (expiry, at) in ordered:
            lines.append(f"  lot {lot_id}, expires {expiry.iso()}: {sum(at.values())}")
            for location in sorted(at):
                lines.append(f"    {location}: {at[location]}")
    return lines


def reorder_report(stock: Stock, catalog: Catalog) -> list[str]:
    """The products, in catalog order, whose total stock (expired lots included) is below their
    reorder level: "A-100 Paracetamol 500mg: 5 on hand, reorder level 20"."""
    lines = []
    for product in catalog.products.values():
        total = stock.total(product.sku)
        if total < product.reorder_level:
            lines.append(f"{product.sku} {product.name}: {total} on hand, reorder level {product.reorder_level}")
    return lines


def activity_report(entries: list[AuditEntry]) -> list[str]:
    """What happened to each SKU over a run of audit entries, SKUs in the order they first
    appear: "A-100: received 50, shipped 20, adjusted -3, moved 10, discarded 5". Each number is the
    sum over that kind of entry (adjusted is the sum of the deltas, so it may be negative)."""
    totals: dict[str, _Activity] = {}
    for entry in entries:
        a = totals.setdefault(entry_sku(entry), _Activity())
        match entry:
            case Received(qty=qty):
                a.received += qty
            case Shipped(qty=qty):
                a.shipped += qty
            case Adjusted(delta=delta):
                a.adjusted += delta
            case Moved(qty=qty):
                a.moved += qty
            case Discarded(qty=qty):
                a.discarded += qty
            case _:
                raise TypeError(f"not an audit entry: {entry!r}")
    return [
        f"{sku}: received {a.received}, shipped {a.shipped}, adjusted {a.adjusted}, "
        f"moved {a.moved}, discarded {a.discarded}"
        for sku, a in totals.items()
    ]


@dataclass
class _Activity:
    received: int = 0
    shipped: int = 0
    adjusted: int = 0
    moved: int = 0
    discarded: int = 0
```
