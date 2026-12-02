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
            return f"{date.iso()} received {qty} x {sku} lot {lot} at {location}, expires {expiry.iso()}"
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
