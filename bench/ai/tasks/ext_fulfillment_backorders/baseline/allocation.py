from dataclasses import dataclass

from inventory import Inventory
from orders import OrderLine


@dataclass(frozen=True)
class Pick:
    """Part of an order line, taken from one warehouse."""

    warehouse: str
    sku: str
    qty: int


@dataclass(frozen=True)
class Shortage:
    """An order line the warehouses can't fill, and how many units they are short."""

    sku: str
    short: int


@dataclass(frozen=True)
class Parcel:
    """What one warehouse ships for an order: the picks taken there, in order-line order."""

    warehouse: str
    items: list[OrderLine]


def pick_line(inventory: Inventory, sku: str, qty: int) -> list[Pick]:
    """Picks `qty` units of `sku`. When some warehouse holds all of them, they all come from the
    first such warehouse in priority order. Otherwise the line is split: each warehouse, in
    priority order, gives as much as it holds until `qty` is covered. The warehouses together
    must hold at least `qty`."""
    assert qty > 0 and inventory.total(sku) >= qty
    codes = inventory.codes()
    for code in codes:
        if inventory.on_hand(code, sku) >= qty:
            return [Pick(warehouse=code, sku=sku, qty=qty)]
    picks: list[Pick] = []
    left = qty
    for code in codes:
        take = min(inventory.on_hand(code, sku), left)
        if take > 0:
            picks.append(Pick(warehouse=code, sku=sku, qty=take))
            left -= take
    return picks


@dataclass(frozen=True)
class Plan:
    """The plan for an order: what ships now, and what is short."""

    picks: list[Pick]
    short: list[Shortage]


def plan(inventory: Inventory, lines: list[OrderLine]) -> Plan:
    """Plans an order, line by line in line order. A line the warehouses hold enough of is picked
    with `pick_line`. A line they hold less of takes every unit they hold, warehouses in priority
    order, and the missing units go into `short`, in line order."""
    picks: list[Pick] = []
    short: list[Shortage] = []
    for line in lines:
        total = inventory.total(line.sku)
        if total >= line.qty:
            picks += pick_line(inventory, line.sku, line.qty)
        else:
            for code in inventory.codes():
                held = inventory.on_hand(code, line.sku)
                if held > 0:
                    picks.append(Pick(warehouse=code, sku=line.sku, qty=held))
            short.append(Shortage(sku=line.sku, short=line.qty - total))
    return Plan(picks=picks, short=short)


def parcels(inventory: Inventory, picks: list[Pick]) -> list[Parcel]:
    """Groups picks into parcels: one per warehouse picked from, in the inventory's priority order,
    each holding that warehouse's picks in the order they come."""
    out: list[Parcel] = []
    for code in inventory.codes():
        items = [OrderLine(sku=p.sku, qty=p.qty) for p in picks if p.warehouse == code]
        if items:
            out.append(Parcel(warehouse=code, items=items))
    return out
