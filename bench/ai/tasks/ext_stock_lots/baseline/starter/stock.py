import copy
from dataclasses import dataclass, field


class StockError(Exception):
    """Why a command can't be applied to the stock.

    kind is "unknown_product" (sku is set) or "not_enough" (sku, have and want are set).
    """

    def __init__(self, kind: str, sku: str, have: int | None = None, want: int | None = None):
        super().__init__(kind, sku, have, want)
        self.kind = kind
        self.sku = sku
        self.have = have
        self.want = want


def explain(error: StockError) -> str:
    """A message for people: "unknown product `A-100`" or "not enough `A-100`: have 5, want 8"."""
    match error.kind:
        case "unknown_product":
            return f"unknown product `{error.sku}`"
        case "not_enough":
            return f"not enough `{error.sku}`: have {error.have}, want {error.want}"
    raise ValueError(f"unknown StockError kind {error.kind!r}")


@dataclass
class Stock:
    """How much of each SKU is at each location. Every stored quantity is positive: a location
    whose quantity reaches 0 is dropped, and so is a SKU with no locations left."""
    levels: dict[str, dict[str, int]] = field(default_factory=dict)

    @staticmethod
    def empty() -> "Stock":
        """No stock anywhere."""
        return Stock()

    def copy(self) -> "Stock":
        """An independent copy: changing it doesn't change this stock."""
        return Stock(levels=copy.deepcopy(self.levels))

    def on_hand(self, sku: str, location: str) -> int:
        """The quantity of `sku` at `location`, 0 when there is none."""
        return self.levels.get(sku, {}).get(location, 0)

    def total(self, sku: str) -> int:
        """The quantity of `sku` over every location."""
        return sum(self.levels.get(sku, {}).values())

    def locations(self, sku: str) -> list[str]:
        """The locations holding `sku`, sorted."""
        return sorted(self.levels.get(sku, {}))

    def skus(self) -> list[str]:
        """The SKUs held anywhere, sorted."""
        return sorted(self.levels)

    def put(self, sku: str, location: str, qty: int) -> None:
        """Adds `qty` (> 0) of `sku` at `location`, changing this stock."""
        assert qty > 0
        at = self.levels.setdefault(sku, {})
        at[location] = at.get(location, 0) + qty

    def take(self, sku: str, location: str, qty: int) -> None:
        """Takes `qty` (> 0) of `sku` from `location`, changing this stock. Raises
        StockError("not_enough"), naming the quantity there, when the location holds less than
        `qty`; the stock is then unchanged."""
        assert qty > 0
        have = self.on_hand(sku, location)
        if have < qty:
            raise StockError("not_enough", sku, have=have, want=qty)
        at = self.levels[sku]
        if have == qty:
            del at[location]
        else:
            at[location] = have - qty
        if not at:
            del self.levels[sku]
