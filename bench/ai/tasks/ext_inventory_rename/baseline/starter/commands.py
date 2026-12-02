from dataclasses import dataclass


@dataclass(frozen=True)
class Add:
    sku: str
    qty: int


@dataclass(frozen=True)
class Remove:
    sku: str
    qty: int


@dataclass(frozen=True)
class Delete:
    sku: str


Command = Add | Remove | Delete


def describe(command: Command) -> str:
    """A one-line description for the history log: "add 5 x A-1", "remove 2 x A-1", "delete A-1"."""
    match command:
        case Add(sku=sku, qty=qty):
            return f"add {qty} x {sku}"
        case Remove(sku=sku, qty=qty):
            return f"remove {qty} x {sku}"
        case Delete(sku=sku):
            return f"delete {sku}"
    raise TypeError(f"not a command: {command!r}")
