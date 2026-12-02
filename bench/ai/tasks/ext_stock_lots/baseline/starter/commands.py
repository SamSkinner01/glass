from dataclasses import dataclass

from dates import Date


@dataclass(frozen=True)
class Receive:
    """Goods arrive at a location."""
    sku: str
    location: str
    qty: int


@dataclass(frozen=True)
class Ship:
    """Goods leave the warehouse from the locations `allocate` picks."""
    sku: str
    qty: int


@dataclass(frozen=True)
class Adjust:
    """A stock count correction at one location."""
    sku: str
    location: str
    delta: int


@dataclass(frozen=True)
class Transfer:
    """Goods move from one location to another."""
    sku: str
    source: str
    target: str
    qty: int


Command = Receive | Ship | Adjust | Transfer


@dataclass(frozen=True)
class JournalLine:
    """One line of the journal: when it happened and what happened."""
    date: Date
    command: Command


def sku_of(command: Command) -> str:
    """The SKU a command is about."""
    match command:
        case Receive(sku=sku) | Ship(sku=sku) | Adjust(sku=sku) | Transfer(sku=sku):
            return sku
    raise TypeError(f"not a command: {command!r}")
