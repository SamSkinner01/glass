import copy
from dataclasses import dataclass, field

from dates import Date


class StockError(Exception):
    """Why a command can't be applied to the stock.

    kind is "unknown_product" (sku is set), "not_enough" or "expired" (sku, have and want are
    set), "unknown_lot" (sku, location and lot are set) or "lot_mismatch" (sku, lot and expiry
    are set).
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
    """A message for people: "unknown product `A-100`", "not enough `A-100`: have 5, want 8",
    "not enough unexpired `A-100`: have 5, want 8", "no lot `L1` of `A-100` at MAIN" or
    "lot `L1` of `A-100` already expires 2026-05-01"."""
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


@dataclass(frozen=True)
class Lot:
    """Some quantity of one lot of a SKU at one location."""
    id: str
    expiry: Date
    qty: int


@dataclass
class Stock:
    """The lots of each SKU at each location. Every stored quantity is positive: a lot whose
    quantity reaches 0 is dropped, then a location with no lots left, then a SKU with no
    locations left. The lots at a location are kept by expiry date, then lot id."""
    levels: dict[str, dict[str, list[Lot]]] = field(default_factory=dict)

    @staticmethod
    def empty() -> "Stock":
        """No stock anywhere."""
        return Stock()

    def copy(self) -> "Stock":
        """An independent copy: changing it doesn't change this stock."""
        return Stock(levels=copy.deepcopy(self.levels))

    def lots(self, sku: str, location: str) -> list[Lot]:
        """The lots of `sku` at `location`, by expiry date, then lot id."""
        return list(self.levels.get(sku, {}).get(location, []))

    def on_hand(self, sku: str, location: str) -> int:
        """The quantity of `sku` at `location` over every lot, 0 when there is none."""
        return sum(lot.qty for lot in self.lots(sku, location))

    def total(self, sku: str) -> int:
        """The quantity of `sku` over every location."""
        return sum(self.on_hand(sku, location) for location in self.locations(sku))

    def locations(self, sku: str) -> list[str]:
        """The locations holding `sku`, sorted."""
        return sorted(self.levels.get(sku, {}))

    def skus(self) -> list[str]:
        """The SKUs held anywhere, sorted."""
        return sorted(self.levels)

    def expiry_of(self, sku: str, lot: str) -> Date | None:
        """The expiry date of lot `lot` of `sku`, wherever it is held, or None."""
        for location in self.locations(sku):
            for held in self.lots(sku, location):
                if held.id == lot:
                    return held.expiry
        return None

    def put(self, sku: str, location: str, lot: Lot) -> None:
        """Adds `lot` (qty > 0) at `location`, changing this stock; its quantity joins a lot with
        the same id already there."""
        assert lot.qty > 0
        lots = self.lots(sku, location)
        for i, held in enumerate(lots):
            if held.id == lot.id:
                lots[i] = Lot(id=held.id, expiry=held.expiry, qty=held.qty + lot.qty)
                break
        else:
            lots = sorted(lots + [lot], key=lambda l: (l.expiry.key(), l.id))
        self.levels.setdefault(sku, {})[location] = lots

    def take(self, sku: str, location: str, lot: str, qty: int) -> None:
        """Takes `qty` (> 0) of lot `lot` of `sku` from `location`, changing this stock. Raises
        StockError("unknown_lot") when the lot isn't there, and StockError("not_enough"), naming
        the lot's quantity, when it holds less than `qty`; the stock is then unchanged."""
        assert qty > 0
        lots = self.lots(sku, location)
        ids = [held.id for held in lots]
        if lot not in ids:
            raise StockError("unknown_lot", sku, location=location, lot=lot)
        i = ids.index(lot)
        have = lots[i].qty
        if have < qty:
            raise StockError("not_enough", sku, have=have, want=qty)
        if have == qty:
            del lots[i]
        else:
            lots[i] = Lot(id=lot, expiry=lots[i].expiry, qty=have - qty)
        at = self.levels[sku]
        if lots:
            at[location] = lots
        else:
            del at[location]
        if not at:
            del self.levels[sku]
