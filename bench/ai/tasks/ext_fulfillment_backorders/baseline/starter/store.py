import copy
from dataclasses import dataclass, field

from catalog import Product
from inventory import Inventory
from invoices import Invoice
from orders import Order, Shipment


@dataclass
class State:
    """Everything the business knows: the catalog by SKU (in the order products were added), the
    warehouses and their stock, the orders by id (in the order they were placed), and every
    shipment and invoice in the order they were made."""

    products: dict[str, Product] = field(default_factory=dict)
    inventory: Inventory = field(default_factory=Inventory.empty)
    orders: dict[str, Order] = field(default_factory=dict)
    shipments: list[Shipment] = field(default_factory=list)
    invoices: list[Invoice] = field(default_factory=list)

    @staticmethod
    def new() -> "State":
        """No products, warehouses, stock, orders, shipments or invoices."""
        return State()

    def copy(self) -> "State":
        """An independent copy: changing it doesn't change this state."""
        return copy.deepcopy(self)

    def shipments_of(self, order: str) -> list[Shipment]:
        """The shipments made for `order`, oldest first."""
        return [s for s in self.shipments if s.order == order]

    def invoices_of(self, order: str) -> list[Invoice]:
        """The invoices made for `order`, oldest first."""
        return [i for i in self.invoices if i.order == order]

    def shipped_units(self, order: str) -> int:
        """The units shipped for `order` so far."""
        return sum(s.units() for s in self.shipments_of(order))
