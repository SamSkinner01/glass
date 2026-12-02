import copy
from dataclasses import dataclass, field


@dataclass(frozen=True)
class Warehouse:
    """A warehouse. Orders are filled from warehouses with a lower priority number first."""

    code: str
    priority: int


@dataclass
class Inventory:
    """The warehouses, in priority order, and how much of each SKU each one holds
    (levels[code][sku]). Every stored quantity is positive: a SKU whose quantity at a warehouse
    reaches 0 is dropped there, and so is a warehouse that holds nothing."""

    warehouses: list[Warehouse] = field(default_factory=list)
    levels: dict[str, dict[str, int]] = field(default_factory=dict)

    @staticmethod
    def empty() -> "Inventory":
        """No warehouses and no stock."""
        return Inventory()

    def copy(self) -> "Inventory":
        """An independent copy: changing it doesn't change this inventory."""
        return copy.deepcopy(self)

    def has_warehouse(self, code: str) -> bool:
        """Whether a warehouse with this code exists."""
        return any(w.code == code for w in self.warehouses)

    def priority_owner(self, priority: int) -> str | None:
        """The code of the warehouse that has this priority, if any."""
        for w in self.warehouses:
            if w.priority == priority:
                return w.code
        return None

    def add_warehouse(self, warehouse: Warehouse) -> None:
        """Adds a warehouse, keeping the list in priority order."""
        self.warehouses = sorted(self.warehouses + [warehouse], key=lambda w: w.priority)

    def codes(self) -> list[str]:
        """The warehouse codes in priority order."""
        return [w.code for w in self.warehouses]

    def on_hand(self, code: str, sku: str) -> int:
        """How much of `sku` the warehouse `code` holds; 0 when it holds none."""
        return self.levels.get(code, {}).get(sku, 0)

    def total(self, sku: str) -> int:
        """How much of `sku` all the warehouses hold together."""
        return sum(self.on_hand(code, sku) for code in self.codes())

    def skus_at(self, code: str) -> list[str]:
        """The SKUs the warehouse `code` holds, sorted."""
        return sorted(self.levels.get(code, {}))

    def put(self, code: str, sku: str, qty: int) -> None:
        """Adds `qty` (> 0) of `sku` at the warehouse `code`."""
        assert qty > 0
        at = self.levels.setdefault(code, {})
        at[sku] = at.get(sku, 0) + qty

    def take(self, code: str, sku: str, qty: int) -> None:
        """Takes `qty` (> 0) of `sku` from the warehouse `code`, which must hold at least that much."""
        assert qty > 0 and self.on_hand(code, sku) >= qty
        at = self.levels[code]
        left = at[sku] - qty
        if left == 0:
            del at[sku]
        else:
            at[sku] = left
        if not at:
            del self.levels[code]
