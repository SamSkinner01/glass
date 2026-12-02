```python path=commands.py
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


@dataclass(frozen=True)
class Rename:
    old: str
    new: str


Command = Add | Remove | Delete | Rename


def describe(command: Command) -> str:
    """A one-line description for the history log: "add 5 x A-1", "remove 2 x A-1", "delete A-1"."""
    match command:
        case Add(sku=sku, qty=qty):
            return f"add {qty} x {sku}"
        case Remove(sku=sku, qty=qty):
            return f"remove {qty} x {sku}"
        case Delete(sku=sku):
            return f"delete {sku}"
        case Rename(old=old, new=new):
            return f"rename {old} to {new}"
    raise TypeError(f"not a command: {command!r}")
```


```python path=parse.py
from commands import Add, Command, Delete, Remove, Rename

MAX_QTY = 1_000_000


def valid_sku(text: str) -> bool:
    """A SKU is an uppercase ASCII letter followed by uppercase letters, digits and `-`."""
    if not text or not ("A" <= text[0] <= "Z"):
        return False
    return all("A" <= c <= "Z" or "0" <= c <= "9" or c == "-" for c in text)


def parse_command(line: str) -> Command:
    """Parses "add SKU QTY", "remove SKU QTY", "delete SKU" or "rename OLD NEW"; raises ValueError."""
    words = line.split()
    if not words:
        raise ValueError("empty command")
    verb, args = words[0], words[1:]
    match verb:
        case "add" | "remove":
            if len(args) != 2:
                raise ValueError(f"`{verb}` takes 2 arguments, got {len(args)}")
            sku = _sku(args[0])
            qty = _quantity(args[1])
            return Add(sku=sku, qty=qty) if verb == "add" else Remove(sku=sku, qty=qty)
        case "delete":
            if len(args) != 1:
                raise ValueError(f"`delete` takes 1 argument, got {len(args)}")
            return Delete(sku=_sku(args[0]))
        case "rename":
            if len(args) != 2:
                raise ValueError(f"`rename` takes 2 arguments, got {len(args)}")
            old = _sku(args[0])
            new = _sku(args[1])
            if old == new:
                raise ValueError("`rename` needs two different SKUs")
            return Rename(old=old, new=new)
        case _:
            raise ValueError(f"unknown command `{verb}`")


def _sku(text: str) -> str:
    if not valid_sku(text):
        raise ValueError(f"invalid SKU `{text}`")
    return text


def _quantity(text: str) -> int:
    if not text or not all("0" <= c <= "9" for c in text) or len(text) > 7 or not (1 <= int(text) <= MAX_QTY):
        raise ValueError(f"quantity must be a whole number from 1 to {MAX_QTY}, got `{text}`")
    return int(text)
```


```python path=store.py
from commands import Add, Command, Delete, Remove, Rename


class StoreError(Exception):
    """Why a command couldn't be applied.

    kind is "unknown_sku" (sku is set), "not_enough" (sku, have and want are set),
    or "exists" (sku is set).
    """

    def __init__(self, kind: str, sku: str, have: int | None = None, want: int | None = None):
        super().__init__(kind, sku, have, want)
        self.kind = kind
        self.sku = sku
        self.have = have
        self.want = want


def apply(stock: dict[str, int], command: Command) -> dict[str, int]:
    """Applies a command to the stock (SKU to quantity) and returns the new stock.

    `stock` itself is not changed. Raises StoreError.
    """
    out = dict(stock)
    match command:
        case Add(sku=sku, qty=qty):
            out[sku] = out.get(sku, 0) + qty
        case Remove(sku=sku, qty=qty):
            have = _have(stock, sku)
            if have < qty:
                raise StoreError("not_enough", sku, have=have, want=qty)
            out[sku] = have - qty
        case Delete(sku=sku):
            _have(stock, sku)
            del out[sku]
        case Rename(old=old, new=new):
            have = _have(stock, old)
            if new in stock:
                raise StoreError("exists", new)
            del out[old]
            out[new] = have
        case _:
            raise TypeError(f"not a command: {command!r}")
    return out


def explain(error: StoreError) -> str:
    """A message for people: "unknown SKU `A-1`" or "not enough `A-1`: have 2, want 5"."""
    match error.kind:
        case "unknown_sku":
            return f"unknown SKU `{error.sku}`"
        case "not_enough":
            return f"not enough `{error.sku}`: have {error.have}, want {error.want}"
        case "exists":
            return f"SKU `{error.sku}` already exists"
    raise ValueError(f"unknown StoreError kind {error.kind!r}")


def _have(stock: dict[str, int], sku: str) -> int:
    if sku not in stock:
        raise StoreError("unknown_sku", sku)
    return stock[sku]
```
