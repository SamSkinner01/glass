from commands import Add, Command, Delete, Remove, Rename


class StoreError(Exception):
    """Why a command couldn't be applied.

    kind is "unknown_sku" or "exists" (sku is set) or "not_enough" (sku, have and want are set).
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
            qty = _have(stock, old)
            if new in stock:
                raise StoreError("exists", new)
            del out[old]
            out[new] = qty
        case _:
            raise TypeError(f"not a command: {command!r}")
    return out


def explain(error: StoreError) -> str:
    """A message for people: "unknown SKU `A-1`", "SKU `B-2` already exists" or "not enough `A-1`: have 2, want 5"."""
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
