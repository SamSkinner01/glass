import copy
import random

from allocation import Pick, Plan, Shortage, plan
from catalog import Product, TaxClass
from commands import AddProduct, AddWarehouse, Cancel, Discontinue, PlaceOrder, Restock, command_date, parse_command
from dates import Date, parse_date
from engine import apply
from errors import FulfillmentError, explain
from events import (BackorderFilled, Backordered, OrderCancelled, OrderPlaced, Restocked, event_order,
                    format_event)
from invoices import InvoiceLine, discount_percent, price_line, shipping_for
from main import resume, run
from money import format_cents, parse_price, percent_of
from orders import Backorder, OrderLine, OrderStatus, status_label
from persist import load, save
from reports import activity_report, backorder_report, history, order_report, stock_report
from store import State

SETUP = [
    "product A-100 12.50 std Blue widget",
    "product B-200 3.99 reduced Bolt pack",
    "product C-300 40.00 zero Big crate",
    "product D-400 0.25 std Washer",
    "warehouse WEST 2",
    "warehouse EAST 1",
    "warehouse NORTH 3",
]

V2_HEAD = """fulfillment 2
product A-100 1250 std active Blue widget
product B-200 399 reduced active Bolt pack
warehouse EAST 1
warehouse WEST 2
"""


def day(text):
    d = parse_date(text)
    assert d is not None, f"a valid test date: {text}"
    return d


def base():
    return run(SETUP).state


def after(lines, state=None):
    return resume(base() if state is None else state, lines).state


def log(lines, state=None):
    return [format_event(e) for e in resume(base() if state is None else state, lines).events]


def apply_line(state, line):
    return apply(state, parse_command(line))


def error_of(state, line):
    try:
        apply_line(state, line)
    except FulfillmentError as e:
        return (e.kind, e.sku, e.code, e.priority, e.order, e.status, e.units)
    return None


def err(kind, sku=None, code=None, priority=None, order=None, status=None, units=None):
    return (kind, sku, code, priority, order, status, units)


def parse_error(line):
    try:
        parse_command(line)
    except ValueError as e:
        return str(e)
    return "no error"


def run_error(lines, state=None):
    try:
        resume(base() if state is None else state, lines)
    except ValueError as e:
        return str(e)
    return "no error"


def load_error(text):
    try:
        load(text)
    except ValueError as e:
        return str(e)
    return "no error"


def bo(order, date, sku, qty):
    return Backorder(order=order, date=day(date), sku=sku, qty=qty)


def statuses(state):
    return {o.id: o.status for o in state.orders.values()}


def test_money_and_dates_are_unchanged():
    assert format_cents(123456) == "1,234.56"
    assert format_cents(5) == "0.05"
    assert format_cents(0) == "0.00"
    assert format_cents(-150000) == "-1,500.00"
    assert format_cents(100000000) == "1,000,000.00"
    assert parse_price("12.50") == 1250
    assert parse_price("0.01") == 1
    for bad in ["12.5", "1,250.00", "-1.00", "0.00", "12", ".50", "12345678.00", "1.234", "1.2a"]:
        assert parse_price(bad) is None
    assert percent_of(250, 5) == 13
    assert percent_of(249, 5) == 12
    assert percent_of(1197, 5) == 60
    assert percent_of(0, 20) == 0
    assert parse_date("2026-03-01") == Date(year=2026, month=3, day=1)
    assert parse_date("2026-02-29") is None


def test_existing_commands_parse():
    assert parse_command("product A-100 12.50 std Blue   widget") == AddProduct(
        sku="A-100", name="Blue widget", price=1250, tax=TaxClass.STANDARD)
    assert parse_command("  warehouse   EAST 1 ") == AddWarehouse(code="EAST", priority=1)
    assert parse_command("restock 2026-03-01 EAST A-100 50") == Restock(
        date=day("2026-03-01"), warehouse="EAST", sku="A-100", qty=50)
    assert parse_command("order 2026-03-02 O-1 acme A-100:3 B-200:2") == PlaceOrder(
        date=day("2026-03-02"), order="O-1", customer="acme",
        lines=[OrderLine(sku="A-100", qty=3), OrderLine(sku="B-200", qty=2)])
    assert parse_command("discontinue 2026-03-04 C-300") == Discontinue(date=day("2026-03-04"), sku="C-300")
    assert command_date(parse_command("warehouse EAST 1")) is None
    assert command_date(parse_command("restock 2026-03-01 EAST A-100 50")) == day("2026-03-01")


def test_existing_parse_errors():
    cases = [
        ("", "empty line"),
        ("   ", "empty line"),
        ("ship A-100 1", "unknown command `ship`"),
        ("restock 2026-03-01 EAST A-100", "`restock` takes 4 arguments, got 3"),
        ("order 2026-03-01 O-1 acme", "`order` takes at least 4 arguments, got 3"),
        ("product A-100 12.50 std", "`product` takes at least 4 arguments, got 3"),
        ("product a-100 12.50 std X", "invalid SKU `a-100`"),
        ("product A-100 12.5 std X", "invalid price `12.5`"),
        ("product A-100 12.50 vat X", "invalid tax class `vat`"),
        ("warehouse east 1", "invalid warehouse code `east`"),
        ("warehouse EAST 100", "invalid priority `100`"),
        ("warehouse EAST 0", "invalid priority `0`"),
        ("restock 2026-02-30 EAST A-100 5", "invalid date `2026-02-30`"),
        ("restock 2026-03-01 EAST A-100 10001", "invalid quantity `10001`"),
        ("order 2026-03-01 o-1 acme A-100:1", "invalid order id `o-1`"),
        ("order 2026-03-01 O-1 ac-me A-100:1", "invalid customer `ac-me`"),
        ("order 2026-03-01 O-1 acme A-100:0", "invalid item `A-100:0`"),
        ("order 2026-03-01 O-1 acme A-100:1 B-200:2 A-100:3", "SKU `A-100` is ordered twice"),
        ("order 2026-03-01 O-1 acme A-100:1 A-100:2 x", "SKU `A-100` is ordered twice"),
        ("discontinue 2026-03-01", "`discontinue` takes 2 arguments, got 1"),
    ]
    for line, message in cases:
        assert parse_error(line) == message


def test_parse_cancel():
    assert parse_command("cancel 2026-03-05 O-1") == Cancel(date=day("2026-03-05"), order="O-1")
    assert parse_command("  cancel  2026-03-05   O-10 ") == Cancel(date=day("2026-03-05"), order="O-10")
    assert command_date(parse_command("cancel 2026-03-05 O-1")) == day("2026-03-05")
    assert parse_error("cancel 2026-03-05") == "`cancel` takes 2 arguments, got 1"
    assert parse_error("cancel 2026-03-05 O-1 now") == "`cancel` takes 2 arguments, got 3"
    assert parse_error("cancel 2026-13-05 o-1") == "invalid date `2026-13-05`"
    assert parse_error("cancel 2026-03-05 o-1") == "invalid order id `o-1`"
    lines = ["order 2026-03-05 O-1 acme A-100:1", "", "cancel 2026-03-04 O-1"]
    assert run_error(lines) == "line 3: date 2026-03-04 comes before 2026-03-05"


def test_full_orders_still_prefer_one_warehouse():
    state = after([
        "restock 2026-03-01 EAST A-100 10",
        "restock 2026-03-01 WEST A-100 30",
        "restock 2026-03-01 NORTH A-100 30",
        "order 2026-03-02 O-1 acme A-100:25",
        "order 2026-03-02 O-2 acme A-100:40",
    ])
    shipped = [(s.id, s.order, s.warehouse, s.items) for s in state.shipments]
    assert shipped == [
        ("S-0001", "O-1", "WEST", [OrderLine(sku="A-100", qty=25)]),
        ("S-0002", "O-2", "EAST", [OrderLine(sku="A-100", qty=10)]),
        ("S-0003", "O-2", "WEST", [OrderLine(sku="A-100", qty=5)]),
        ("S-0004", "O-2", "NORTH", [OrderLine(sku="A-100", qty=25)]),
    ]
    assert statuses(state) == {"O-1": OrderStatus.SHIPPED, "O-2": OrderStatus.SHIPPED}
    assert state.backorders == []
    assert state.inventory.on_hand("NORTH", "A-100") == 5
    assert state.inventory.on_hand("EAST", "A-100") == 0
    assert [i.number for i in state.invoices] == ["INV-0001", "INV-0002"]
    assert state.invoices[1].lines == [
        InvoiceLine(sku="A-100", qty=40, price=1250, amount=50000, discount=2500, tax=9500)]
    assert state.invoices[1].shipping == 0
    assert state.invoices[1].total() == 57000


def test_invoice_arithmetic_is_unchanged():
    assert [discount_percent(q) for q in [1, 19, 20, 99, 100, 5000]] == [0, 0, 5, 5, 10, 10]
    assert shipping_for(9999, 3) == 1500
    assert shipping_for(10000, 3) == 0
    widget = base().products["A-100"]
    assert widget == Product(sku="A-100", name="Blue widget", price=1250, tax=TaxClass.STANDARD, discontinued=False)
    assert price_line(widget, 3, 3, 0) == InvoiceLine(sku="A-100", qty=3, price=1250, amount=3750, discount=0, tax=750)
    state = after([
        "restock 2026-03-01 EAST B-200 50",
        "restock 2026-03-01 WEST D-400 100",
        "order 2026-03-02 O-1 acme B-200:3 D-400:20",
    ])
    invoice = state.invoices[0]
    assert invoice.lines == [
        InvoiceLine(sku="B-200", qty=3, price=399, amount=1197, discount=0, tax=60),
        InvoiceLine(sku="D-400", qty=20, price=25, amount=500, discount=25, tax=95),
    ]
    assert invoice.shipping == 1000
    assert invoice.total() == 2827
    assert (invoice.number, invoice.order, invoice.date) == ("INV-0001", "O-1", day("2026-03-02"))


def test_errors_that_already_existed():
    state = after([
        "restock 2026-03-01 EAST A-100 5",
        "discontinue 2026-03-01 C-300",
        "order 2026-03-02 O-1 acme A-100:1",
    ])
    cases = [
        ("product A-100 1.00 std Other", err("duplicate_product", sku="A-100"), "product `A-100` already exists"),
        ("warehouse EAST 4", err("duplicate_warehouse", code="EAST"), "warehouse `EAST` already exists"),
        ("warehouse SOUTH 2", err("duplicate_priority", code="WEST", priority=2),
         "priority 2 is already used by `WEST`"),
        ("restock 2026-03-03 SOUTH Z-999 1", err("unknown_warehouse", code="SOUTH"), "unknown warehouse `SOUTH`"),
        ("restock 2026-03-03 EAST Z-999 1", err("unknown_product", sku="Z-999"), "unknown product `Z-999`"),
        ("restock 2026-03-03 EAST C-300 1", err("discontinued", sku="C-300"), "product `C-300` is discontinued"),
        ("discontinue 2026-03-03 C-300", err("discontinued", sku="C-300"), "product `C-300` is discontinued"),
        ("discontinue 2026-03-03 Z-999", err("unknown_product", sku="Z-999"), "unknown product `Z-999`"),
        ("order 2026-03-03 O-1 bob B-200:1", err("duplicate_order", order="O-1"), "order `O-1` already exists"),
        ("order 2026-03-03 O-2 bob B-200:1 Z-999:1", err("unknown_product", sku="Z-999"),
         "unknown product `Z-999`"),
    ]
    for line, expected, message in cases:
        assert error_of(state, line) == expected
        assert run_error([line], state) == f"line 1: {message}"


def test_a_failed_command_changes_nothing():
    state = after([
        "restock 2026-03-01 EAST A-100 2",
        "order 2026-03-02 O-1 acme A-100:5",
        "order 2026-03-02 O-2 acme A-100:1",
    ])
    before = copy.deepcopy(state)
    for line in ["cancel 2026-03-03 O-9", "discontinue 2026-03-03 A-100", "order 2026-03-03 O-1 bob A-100:1",
                 "restock 2026-03-03 SOUTH A-100 1"]:
        assert error_of(state, line) is not None
        assert state == before
    apply_line(state, "restock 2026-03-03 EAST A-100 9")
    apply_line(state, "cancel 2026-03-03 O-1")
    assert state == before


def test_a_short_line_ships_what_there_is():
    start = after([
        "restock 2026-03-01 EAST A-100 6",
        "restock 2026-03-01 NORTH A-100 4",
        "restock 2026-03-01 WEST B-200 50",
    ])
    line = "order 2026-03-02 O-1 acme A-100:25 B-200:3"
    assert log([line], start) == [
        "2026-03-02 order O-1 placed by acme: 28 units",
        "2026-03-02 order O-1 backordered 15 x A-100",
        "2026-03-02 shipment S-0001 for O-1 from EAST: 6 units",
        "2026-03-02 shipment S-0002 for O-1 from WEST: 3 units",
        "2026-03-02 shipment S-0003 for O-1 from NORTH: 4 units",
        "2026-03-02 invoice INV-0001 for O-1: 155.07",
    ]
    state = after([line], start)
    assert state.orders["O-1"].status == OrderStatus.PARTIALLY_SHIPPED
    assert state.backorders == [bo("O-1", "2026-03-02", "A-100", 15)]
    assert state.inventory.on_hand("EAST", "A-100") == 0
    assert state.inventory.on_hand("NORTH", "A-100") == 0
    assert state.inventory.on_hand("WEST", "B-200") == 47
    assert state.shipped_units("O-1") == 13
    assert state.backordered_units("O-1") == 15
    assert state.backordered_units("O-7") == 0
    invoice = state.invoices[0]
    assert invoice.lines == [
        InvoiceLine(sku="A-100", qty=10, price=1250, amount=12500, discount=625, tax=2375),
        InvoiceLine(sku="B-200", qty=3, price=399, amount=1197, discount=0, tax=60),
    ]
    assert invoice.shipping == 0
    assert invoice.total() == 15507


def test_nothing_in_stock_means_backordered_without_an_invoice():
    start = after([
        "restock 2026-03-01 EAST B-200 5",
        "order 2026-03-02 O-1 acme B-200:2",
    ])
    lines = [
        "order 2026-03-03 O-2 bob C-300:1 A-100:3",
        "order 2026-03-03 O-3 bob A-100:1 B-200:3",
    ]
    assert log(lines, start) == [
        "2026-03-03 order O-2 placed by bob: 4 units",
        "2026-03-03 order O-2 backordered 1 x C-300",
        "2026-03-03 order O-2 backordered 3 x A-100",
        "2026-03-03 order O-3 placed by bob: 4 units",
        "2026-03-03 order O-3 backordered 1 x A-100",
        "2026-03-03 shipment S-0002 for O-3 from EAST: 3 units",
        "2026-03-03 invoice INV-0002 for O-3: 17.57",
    ]
    state = after(lines, start)
    assert statuses(state) == {
        "O-1": OrderStatus.SHIPPED,
        "O-2": OrderStatus.BACKORDERED,
        "O-3": OrderStatus.PARTIALLY_SHIPPED,
    }
    assert state.shipments_of("O-2") == []
    assert state.invoices_of("O-2") == []
    assert len(state.shipments) == 2
    assert state.invoices[1].lines == [InvoiceLine(sku="B-200", qty=3, price=399, amount=1197, discount=0, tax=60)]
    assert state.invoices[1].shipping == 500
    assert state.backorders == [
        bo("O-2", "2026-03-03", "A-100", 3),
        bo("O-2", "2026-03-03", "C-300", 1),
        bo("O-3", "2026-03-03", "A-100", 1),
    ]


def test_full_lines_keep_the_single_warehouse_rule_in_a_partial_order():
    start = after([
        "restock 2026-03-01 EAST A-100 5",
        "restock 2026-03-01 WEST A-100 8",
        "restock 2026-03-01 EAST B-200 2",
        "restock 2026-03-01 NORTH B-200 1",
    ])
    lines = [OrderLine(sku="A-100", qty=7), OrderLine(sku="B-200", qty=5), OrderLine(sku="D-400", qty=4)]
    assert plan(start.inventory, lines) == Plan(
        picks=[
            Pick(warehouse="WEST", sku="A-100", qty=7),
            Pick(warehouse="EAST", sku="B-200", qty=2),
            Pick(warehouse="NORTH", sku="B-200", qty=1),
        ],
        short=[Shortage(sku="B-200", short=2), Shortage(sku="D-400", short=4)],
    )
    assert plan(start.inventory, [OrderLine(sku="A-100", qty=13)]) == Plan(
        picks=[Pick(warehouse="EAST", sku="A-100", qty=5), Pick(warehouse="WEST", sku="A-100", qty=8)], short=[])
    state = after(["order 2026-03-02 O-1 acme A-100:7 B-200:5"], start)
    shipped = [(s.id, s.warehouse, s.items) for s in state.shipments]
    assert shipped == [
        ("S-0001", "EAST", [OrderLine(sku="B-200", qty=2)]),
        ("S-0002", "WEST", [OrderLine(sku="A-100", qty=7)]),
        ("S-0003", "NORTH", [OrderLine(sku="B-200", qty=1)]),
    ]
    invoice = state.invoices[0]
    assert invoice.lines == [
        InvoiceLine(sku="A-100", qty=7, price=1250, amount=8750, discount=0, tax=1750),
        InvoiceLine(sku="B-200", qty=3, price=399, amount=1197, discount=0, tax=60),
    ]
    assert invoice.shipping == 1500
    assert invoice.total() == 13257
    assert state.inventory.on_hand("EAST", "A-100") == 5
    assert state.backorders == [bo("O-1", "2026-03-02", "B-200", 2)]


def test_a_short_discontinued_product_rejects_the_order():
    start = after([
        "restock 2026-03-01 EAST A-100 5",
        "restock 2026-03-01 EAST C-300 1",
        "restock 2026-03-01 WEST B-200 10",
        "discontinue 2026-03-01 C-300",
    ])
    line = "order 2026-03-02 O-1 acme B-200:2 A-100:9 C-300:3"
    assert log([line], start) == ["2026-03-02 order O-1 rejected: 2 x C-300 short"]
    state = after([line], start)
    assert state.orders["O-1"].status == OrderStatus.REJECTED
    assert state.backorders == []
    assert state.shipments == []
    assert state.invoices == []
    assert state.inventory == start.inventory
    more = [
        "order 2026-03-03 O-2 acme C-300:1 A-100:9",
        "order 2026-03-03 O-3 bob B-200:3",
    ]
    assert log(more, state) == [
        "2026-03-03 order O-2 placed by acme: 10 units",
        "2026-03-03 order O-2 backordered 4 x A-100",
        "2026-03-03 shipment S-0001 for O-2 from EAST: 6 units",
        "2026-03-03 invoice INV-0001 for O-2: 115.00",
        "2026-03-03 order O-3 placed by bob: 3 units",
        "2026-03-03 shipment S-0002 for O-3 from WEST: 3 units",
        "2026-03-03 invoice INV-0002 for O-3: 17.57",
    ]
    assert after(more, state).orders["O-2"].status == OrderStatus.PARTIALLY_SHIPPED


def test_restocking_fills_by_date_then_order_id():
    start = after([
        "order 2026-03-02 O-9 acme A-100:3",
        "order 2026-03-02 O-10 bob A-100:2",
        "order 2026-03-03 O-1 carol A-100:4",
        "order 2026-03-03 O-11 dave B-200:1",
    ])
    assert start.backlog("A-100") == [
        bo("O-10", "2026-03-02", "A-100", 2),
        bo("O-9", "2026-03-02", "A-100", 3),
        bo("O-1", "2026-03-03", "A-100", 4),
    ]
    line = "restock 2026-03-04 EAST A-100 20"
    assert log([line], start) == [
        "2026-03-04 restocked 20 x A-100 at EAST",
        "2026-03-04 order O-10 filled 2 x A-100 from backorder, 0 left",
        "2026-03-04 shipment S-0001 for O-10 from EAST: 2 units",
        "2026-03-04 invoice INV-0001 for O-10: 35.00",
        "2026-03-04 order O-9 filled 3 x A-100 from backorder, 0 left",
        "2026-03-04 shipment S-0002 for O-9 from EAST: 3 units",
        "2026-03-04 invoice INV-0002 for O-9: 50.00",
        "2026-03-04 order O-1 filled 4 x A-100 from backorder, 0 left",
        "2026-03-04 shipment S-0003 for O-1 from EAST: 4 units",
        "2026-03-04 invoice INV-0003 for O-1: 65.00",
    ]
    state = after([line], start)
    assert state.inventory.on_hand("EAST", "A-100") == 11
    assert state.backlog("A-100") == []
    assert state.backorders == [bo("O-11", "2026-03-03", "B-200", 1)]
    assert statuses(state) == {
        "O-9": OrderStatus.SHIPPED,
        "O-10": OrderStatus.SHIPPED,
        "O-1": OrderStatus.SHIPPED,
        "O-11": OrderStatus.BACKORDERED,
    }
    assert state.shipments[2].date == day("2026-03-04")
    assert state.invoices[2].date == day("2026-03-04")


def test_a_partly_filled_backorder_keeps_its_place():
    start = after([
        "order 2026-03-02 O-1 acme A-100:5",
        "order 2026-03-02 O-2 bob A-100:3",
    ])
    first = after(["restock 2026-03-03 WEST A-100 2"], start)
    assert log(["restock 2026-03-03 WEST A-100 2"], start) == [
        "2026-03-03 restocked 2 x A-100 at WEST",
        "2026-03-03 order O-1 filled 2 x A-100 from backorder, 3 left",
        "2026-03-03 shipment S-0001 for O-1 from WEST: 2 units",
        "2026-03-03 invoice INV-0001 for O-1: 35.00",
    ]
    assert first.backlog("A-100") == [bo("O-1", "2026-03-02", "A-100", 3), bo("O-2", "2026-03-02", "A-100", 3)]
    assert statuses(first) == {"O-1": OrderStatus.PARTIALLY_SHIPPED, "O-2": OrderStatus.BACKORDERED}
    assert first.inventory.on_hand("WEST", "A-100") == 0
    assert log(["restock 2026-03-04 EAST A-100 4"], first) == [
        "2026-03-04 restocked 4 x A-100 at EAST",
        "2026-03-04 order O-1 filled 3 x A-100 from backorder, 0 left",
        "2026-03-04 shipment S-0002 for O-1 from EAST: 3 units",
        "2026-03-04 invoice INV-0002 for O-1: 45.00",
        "2026-03-04 order O-2 filled 1 x A-100 from backorder, 2 left",
        "2026-03-04 shipment S-0003 for O-2 from EAST: 1 units",
        "2026-03-04 invoice INV-0003 for O-2: 20.00",
    ]
    second = after(["restock 2026-03-04 EAST A-100 4"], first)
    assert statuses(second) == {"O-1": OrderStatus.SHIPPED, "O-2": OrderStatus.PARTIALLY_SHIPPED}
    assert second.backorders == [bo("O-2", "2026-03-02", "A-100", 2)]
    assert second.inventory.on_hand("EAST", "A-100") == 0


def test_restocking_fills_whole_backorders_before_a_partial_one():
    start = after([
        "order 2026-03-02 O-1 acme A-100:5",
        "order 2026-03-02 O-2 bob A-100:3",
        "order 2026-03-02 O-3 carol A-100:4",
    ])
    assert log(["restock 2026-03-03 EAST A-100 4"], start) == [
        "2026-03-03 restocked 4 x A-100 at EAST",
        "2026-03-03 order O-2 filled 3 x A-100 from backorder, 0 left",
        "2026-03-03 shipment S-0001 for O-2 from EAST: 3 units",
        "2026-03-03 invoice INV-0001 for O-2: 50.00",
        "2026-03-03 order O-1 filled 1 x A-100 from backorder, 4 left",
        "2026-03-03 shipment S-0002 for O-1 from EAST: 1 units",
        "2026-03-03 invoice INV-0002 for O-1: 20.00",
    ]
    first = after(["restock 2026-03-03 EAST A-100 4"], start)
    assert first.backorders == [bo("O-1", "2026-03-02", "A-100", 4), bo("O-3", "2026-03-02", "A-100", 4)]
    assert statuses(first) == {"O-1": OrderStatus.PARTIALLY_SHIPPED, "O-2": OrderStatus.SHIPPED,
                               "O-3": OrderStatus.BACKORDERED}
    assert log(["restock 2026-03-04 WEST A-100 6"], first) == [
        "2026-03-04 restocked 6 x A-100 at WEST",
        "2026-03-04 order O-1 filled 4 x A-100 from backorder, 0 left",
        "2026-03-04 shipment S-0003 for O-1 from WEST: 4 units",
        "2026-03-04 invoice INV-0003 for O-1: 60.00",
        "2026-03-04 order O-3 filled 2 x A-100 from backorder, 2 left",
        "2026-03-04 shipment S-0004 for O-3 from WEST: 2 units",
        "2026-03-04 invoice INV-0004 for O-3: 35.00",
    ]
    second = after(["restock 2026-03-04 WEST A-100 6"], first)
    assert second.backorders == [bo("O-3", "2026-03-02", "A-100", 2)]
    assert second.inventory.on_hand("WEST", "A-100") == 0


def test_a_backorder_too_big_to_fill_is_skipped():
    start = after([
        "order 2026-03-02 O-1 acme A-100:2",
        "order 2026-03-02 O-2 bob A-100:5",
        "order 2026-03-02 O-3 carol A-100:1",
        "order 2026-03-03 O-4 dave A-100:3",
    ])
    assert log(["restock 2026-03-04 NORTH A-100 6"], start) == [
        "2026-03-04 restocked 6 x A-100 at NORTH",
        "2026-03-04 order O-1 filled 2 x A-100 from backorder, 0 left",
        "2026-03-04 shipment S-0001 for O-1 from NORTH: 2 units",
        "2026-03-04 invoice INV-0001 for O-1: 35.00",
        "2026-03-04 order O-3 filled 1 x A-100 from backorder, 0 left",
        "2026-03-04 shipment S-0002 for O-3 from NORTH: 1 units",
        "2026-03-04 invoice INV-0002 for O-3: 20.00",
        "2026-03-04 order O-4 filled 3 x A-100 from backorder, 0 left",
        "2026-03-04 shipment S-0003 for O-4 from NORTH: 3 units",
        "2026-03-04 invoice INV-0003 for O-4: 50.00",
    ]
    state = after(["restock 2026-03-04 NORTH A-100 6"], start)
    assert state.backorders == [bo("O-2", "2026-03-02", "A-100", 5)]
    assert state.orders["O-2"].status == OrderStatus.BACKORDERED
    assert state.inventory.on_hand("NORTH", "A-100") == 0
    assert log(["restock 2026-03-05 EAST A-100 4"], state) == [
        "2026-03-05 restocked 4 x A-100 at EAST",
        "2026-03-05 order O-2 filled 4 x A-100 from backorder, 1 left",
        "2026-03-05 shipment S-0004 for O-2 from EAST: 4 units",
        "2026-03-05 invoice INV-0004 for O-2: 65.00",
    ]


def test_filling_uses_only_the_restocked_warehouse():
    text = V2_HEAD + """stock EAST A-100 3
stock WEST A-100 10
order O-1 2026-03-02 acme backordered A-100:8
backorder O-1 A-100 8
"""
    state = load(text)
    assert log(["restock 2026-03-05 EAST A-100 1"], state) == [
        "2026-03-05 restocked 1 x A-100 at EAST",
        "2026-03-05 order O-1 filled 4 x A-100 from backorder, 4 left",
        "2026-03-05 shipment S-0001 for O-1 from EAST: 4 units",
        "2026-03-05 invoice INV-0001 for O-1: 65.00",
    ]
    filled = after(["restock 2026-03-05 EAST A-100 1"], state)
    assert filled.inventory.on_hand("WEST", "A-100") == 10
    assert filled.inventory.on_hand("EAST", "A-100") == 0
    assert filled.backorders == [bo("O-1", "2026-03-02", "A-100", 4)]
    assert filled.orders["O-1"].status == OrderStatus.PARTIALLY_SHIPPED
    untouched = after(["restock 2026-03-05 WEST B-200 1"], state)
    assert untouched.backorders == [bo("O-1", "2026-03-02", "A-100", 8)]
    assert untouched.inventory.on_hand("WEST", "B-200") == 1


def test_statuses_follow_the_backorders():
    steps = [
        ("order 2026-03-02 O-1 acme A-100:2 B-200:4 C-300:1", {"O-1": OrderStatus.PARTIALLY_SHIPPED}),
        ("order 2026-03-02 O-2 acme B-200:1 C-300:1",
         {"O-1": OrderStatus.PARTIALLY_SHIPPED, "O-2": OrderStatus.BACKORDERED}),
        ("restock 2026-03-03 WEST B-200 4", {"O-1": OrderStatus.PARTIALLY_SHIPPED, "O-2": OrderStatus.BACKORDERED}),
        ("restock 2026-03-04 WEST C-300 1", {"O-1": OrderStatus.SHIPPED, "O-2": OrderStatus.BACKORDERED}),
        ("restock 2026-03-05 WEST B-200 1", {"O-1": OrderStatus.SHIPPED, "O-2": OrderStatus.PARTIALLY_SHIPPED}),
        ("restock 2026-03-06 EAST C-300 1", {"O-1": OrderStatus.SHIPPED, "O-2": OrderStatus.SHIPPED}),
    ]
    state = after(["restock 2026-03-01 EAST A-100 2"])
    left = [(5, 0), (5, 2), (1, 2), (0, 2), (0, 1), (0, 0)]
    for (line, expected), (left1, left2) in zip(steps, left):
        state = after([line], state)
        assert statuses(state) == expected
        assert (state.backordered_units("O-1"), state.backordered_units("O-2")) == (left1, left2)
    assert state.backorders == []
    assert [s.units() for s in state.shipments_of("O-1")] == [2, 4, 1]
    assert [i.shipping for i in state.invoices_of("O-1")] == [500, 0, 0]
    assert [i.shipping for i in state.invoices_of("O-2")] == [500, 0]


def test_fill_invoices_price_discounts_by_the_ordered_quantity():
    widget = base().products["A-100"]
    assert price_line(widget, 15, 120, 10) == InvoiceLine(
        sku="A-100", qty=15, price=1250, amount=18750, discount=1875, tax=3375)
    assert price_line(widget, 19, 20, 0) == InvoiceLine(
        sku="A-100", qty=19, price=1250, amount=23750, discount=1188, tax=4512)
    assert price_line(widget, 120, 19, 0) == InvoiceLine(
        sku="A-100", qty=120, price=1250, amount=150000, discount=0, tax=30000)
    state = after([
        "restock 2026-03-01 EAST A-100 10",
        "order 2026-03-02 O-1 acme A-100:120 D-400:30",
        "restock 2026-03-03 WEST A-100 15",
        "restock 2026-03-03 WEST D-400 30",
    ])
    assert [i.lines for i in state.invoices] == [
        [InvoiceLine(sku="A-100", qty=10, price=1250, amount=12500, discount=1250, tax=2250)],
        [InvoiceLine(sku="A-100", qty=15, price=1250, amount=18750, discount=1875, tax=3375)],
        [InvoiceLine(sku="D-400", qty=30, price=25, amount=750, discount=38, tax=142)],
    ]
    assert [i.total() for i in state.invoices] == [13500, 20250, 854]


def test_price_line_bills_running_totals():
    products = base().products
    washer, bolts = products["D-400"], products["B-200"]
    assert price_line(washer, 1, 30, 0) == InvoiceLine(sku="D-400", qty=1, price=25, amount=25, discount=1, tax=5)
    assert price_line(washer, 29, 30, 1) == InvoiceLine(
        sku="D-400", qty=29, price=25, amount=725, discount=37, tax=137)
    assert price_line(washer, 29, 30, 0) == InvoiceLine(
        sku="D-400", qty=29, price=25, amount=725, discount=36, tax=138)
    assert price_line(washer, 30, 30, 0) == InvoiceLine(
        sku="D-400", qty=30, price=25, amount=750, discount=38, tax=142)
    assert price_line(bolts, 10, 11, 1) == InvoiceLine(
        sku="B-200", qty=10, price=399, amount=3990, discount=0, tax=199)
    assert price_line(bolts, 10, 11, 0) == InvoiceLine(
        sku="B-200", qty=10, price=399, amount=3990, discount=0, tax=200)


def test_an_orders_invoices_add_up_to_its_lines():
    state = after([
        "restock 2026-03-01 EAST D-400 1",
        "restock 2026-03-01 EAST B-200 1",
        "order 2026-03-02 O-1 acme D-400:30 B-200:11",
        "restock 2026-03-03 WEST B-200 10",
        "restock 2026-03-03 WEST D-400 29",
    ])
    assert [i.lines for i in state.invoices] == [
        [InvoiceLine(sku="D-400", qty=1, price=25, amount=25, discount=1, tax=5),
         InvoiceLine(sku="B-200", qty=1, price=399, amount=399, discount=0, tax=20)],
        [InvoiceLine(sku="B-200", qty=10, price=399, amount=3990, discount=0, tax=199)],
        [InvoiceLine(sku="D-400", qty=29, price=25, amount=725, discount=37, tax=137)],
    ]
    assert [i.total() for i in state.invoices] == [948, 4189, 825]
    assert state.orders["O-1"].status == OrderStatus.SHIPPED
    assert order_report(state) == ["O-1 2026-03-02 acme: shipped, 41 of 41 units, value 54.62, invoiced 59.62"]
    back = load(save(state))
    assert back == state
    assert back.invoices[2].lines == state.invoices[2].lines


def test_shipping_is_charged_on_an_orders_first_invoice_only():
    state = after([
        "restock 2026-03-01 EAST A-100 1",
        "order 2026-03-02 O-1 acme A-100:3",
        "order 2026-03-02 O-2 bob C-300:3",
        "restock 2026-03-03 EAST A-100 2",
        "restock 2026-03-03 WEST C-300 1",
        "restock 2026-03-04 WEST C-300 2",
    ])
    summary = [(i.number, i.order, i.shipping, i.total()) for i in state.invoices]
    assert summary == [
        ("INV-0001", "O-1", 500, 2000),
        ("INV-0002", "O-1", 0, 3000),
        ("INV-0003", "O-2", 500, 4500),
        ("INV-0004", "O-2", -500, 7500),
    ]
    free = after(["order 2026-03-02 O-3 carol A-100:8", "restock 2026-03-03 EAST A-100 8"])
    assert [(i.shipping, i.total()) for i in free.invoices] == [(0, 12000)]
    paid = after(["order 2026-03-02 O-3 carol A-100:8", "restock 2026-03-03 EAST A-100 7"])
    assert [(i.shipping, i.total()) for i in paid.invoices] == [(500, 11000)]


def test_shipping_is_credited_when_the_order_reaches_free_shipping():
    start = after([
        "restock 2026-03-01 EAST A-100 7",
        "restock 2026-03-01 WEST B-200 3",
        "restock 2026-03-01 NORTH D-400 2",
        "order 2026-03-02 O-1 acme A-100:7 B-200:3 D-400:6",
    ])
    assert [(i.number, i.shipping, i.total()) for i in start.invoices] == [("INV-0001", 1500, 13317)]
    lines = ["restock 2026-03-03 NORTH D-400 2", "restock 2026-03-04 NORTH D-400 2"]
    assert log(lines, start) == [
        "2026-03-03 restocked 2 x D-400 at NORTH",
        "2026-03-03 order O-1 filled 2 x D-400 from backorder, 2 left",
        "2026-03-03 shipment S-0004 for O-1 from NORTH: 2 units",
        "2026-03-03 invoice INV-0002 for O-1: -14.40",
        "2026-03-04 restocked 2 x D-400 at NORTH",
        "2026-03-04 order O-1 filled 2 x D-400 from backorder, 0 left",
        "2026-03-04 shipment S-0005 for O-1 from NORTH: 2 units",
        "2026-03-04 invoice INV-0003 for O-1: 0.60",
    ]
    state = after(lines, start)
    assert [(i.shipping, i.total()) for i in state.invoices] == [(1500, 13317), (-1500, -1440), (0, 60)]
    assert state.invoices[1].lines == [InvoiceLine(sku="D-400", qty=2, price=25, amount=50, discount=0, tax=10)]
    assert order_report(state) == ["O-1 2026-03-02 acme: shipped, 16 of 16 units, value 119.37, invoiced 119.37"]
    text = save(state)
    assert "invoice INV-0002 O-1 2026-03-03 -1500 D-400:2\n" in text
    assert load(text) == state
    assert save(load(text)) == text


def test_cancelling_releases_backorders():
    start = after([
        "restock 2026-03-01 EAST A-100 2",
        "order 2026-03-02 O-1 acme A-100:5 B-200:2",
        "order 2026-03-02 O-2 bob A-100:1",
    ])
    assert log(["cancel 2026-03-03 O-1"], start) == ["2026-03-03 order O-1 cancelled, 5 backordered units released"]
    cancelled = after(["cancel 2026-03-03 O-1"], start)
    assert cancelled.orders["O-1"].status == OrderStatus.CANCELLED
    assert cancelled.backorders == [bo("O-2", "2026-03-02", "A-100", 1)]
    assert cancelled.shipments == start.shipments
    assert cancelled.invoices == start.invoices
    assert cancelled.inventory == start.inventory
    state = after(["restock 2026-03-04 EAST A-100 4", "restock 2026-03-04 EAST B-200 6"], cancelled)
    assert statuses(state) == {"O-1": OrderStatus.CANCELLED, "O-2": OrderStatus.SHIPPED}
    assert state.inventory.on_hand("EAST", "A-100") == 3
    assert state.inventory.on_hand("EAST", "B-200") == 6
    assert state.shipped_units("O-1") == 2
    gone = after(["cancel 2026-03-03 O-2"], start)
    assert gone.orders["O-2"].status == OrderStatus.CANCELLED
    assert gone.backlog("A-100") == [bo("O-1", "2026-03-02", "A-100", 3)]


def test_cancel_errors():
    state = after([
        "restock 2026-03-01 EAST A-100 3",
        "discontinue 2026-03-01 D-400",
        "order 2026-03-02 O-1 acme B-200:2",
        "order 2026-03-02 O-3 acme A-100:3",
        "order 2026-03-02 O-4 acme D-400:1",
        "cancel 2026-03-03 O-1",
    ])
    assert error_of(state, "cancel 2026-03-04 O-7") == err("unknown_order", order="O-7")
    assert error_of(state, "cancel 2026-03-04 O-3") == err("not_cancellable", order="O-3",
                                                           status=OrderStatus.SHIPPED)
    assert error_of(state, "cancel 2026-03-04 O-4") == err("not_cancellable", order="O-4",
                                                           status=OrderStatus.REJECTED)
    assert error_of(state, "cancel 2026-03-04 O-1") == err("not_cancellable", order="O-1",
                                                           status=OrderStatus.CANCELLED)
    assert run_error(["cancel 2026-03-04 O-7"], state) == "line 1: unknown order `O-7`"
    assert run_error(["", "cancel 2026-03-04 O-3"], state) == "line 2: order `O-3` is shipped and can't be cancelled"
    assert run_error(["cancel 2026-03-04 O-4"], state) == "line 1: order `O-4` is rejected and can't be cancelled"
    assert run_error(["cancel 2026-03-04 O-1"], state) == "line 1: order `O-1` is cancelled and can't be cancelled"


def test_discontinuing_a_backordered_product_fails():
    state = after([
        "order 2026-03-02 O-1 acme C-300:2",
        "order 2026-03-02 O-2 bob C-300:3 A-100:1",
    ])
    assert error_of(state, "discontinue 2026-03-03 C-300") == err("has_backorders", sku="C-300", units=5)
    assert run_error(["discontinue 2026-03-03 C-300"], state) == "line 1: product `C-300` has 5 backordered units"
    assert error_of(after(["cancel 2026-03-03 O-1"], state), "discontinue 2026-03-03 C-300") == err(
        "has_backorders", sku="C-300", units=3)
    done = after(["cancel 2026-03-03 O-1", "cancel 2026-03-03 O-2", "discontinue 2026-03-03 C-300"], state)
    assert done.products["C-300"].discontinued
    assert error_of(state, "discontinue 2026-03-03 Z-999") == err("unknown_product", sku="Z-999")
    odd = load("""fulfillment 2
product C-300 4000 zero discontinued Big crate
order O-1 2026-03-02 acme backordered C-300:2
backorder O-1 C-300 2
""")
    assert error_of(odd, "discontinue 2026-03-03 C-300") == err("discontinued", sku="C-300")


def test_new_events_errors_and_statuses_format():
    d = day("2026-03-05")
    assert format_event(Backordered(date=d, order="O-1", sku="A-100", qty=6)) == \
        "2026-03-05 order O-1 backordered 6 x A-100"
    assert format_event(BackorderFilled(date=d, order="O-1", sku="A-100", qty=3, left=3)) == \
        "2026-03-05 order O-1 filled 3 x A-100 from backorder, 3 left"
    assert format_event(BackorderFilled(date=d, order="O-1", sku="A-100", qty=3, left=0)) == \
        "2026-03-05 order O-1 filled 3 x A-100 from backorder, 0 left"
    assert format_event(OrderCancelled(date=d, order="O-1", released=1)) == \
        "2026-03-05 order O-1 cancelled, 1 backordered units released"
    assert event_order(Backordered(date=d, order="O-1", sku="A-100", qty=6)) == "O-1"
    assert event_order(BackorderFilled(date=d, order="O-2", sku="A-100", qty=3, left=3)) == "O-2"
    assert event_order(OrderCancelled(date=d, order="O-3", released=1)) == "O-3"
    assert event_order(Restocked(date=d, warehouse="EAST", sku="A-100", qty=1)) is None
    assert event_order(OrderPlaced(date=d, order="O-4", customer="acme", units=1)) == "O-4"
    assert explain(FulfillmentError("unknown_order", order="O-1")) == "unknown order `O-1`"
    assert explain(FulfillmentError("not_cancellable", order="O-1", status=OrderStatus.PARTIALLY_SHIPPED)) == \
        "order `O-1` is partially shipped and can't be cancelled"
    assert explain(FulfillmentError("has_backorders", sku="A-100", units=6)) == \
        "product `A-100` has 6 backordered units"
    assert explain(FulfillmentError("duplicate_priority", priority=3, code="NORTH")) == \
        "priority 3 is already used by `NORTH`"
    labels = [status_label(s) for s in [OrderStatus.SHIPPED, OrderStatus.PARTIALLY_SHIPPED, OrderStatus.BACKORDERED,
                                        OrderStatus.REJECTED, OrderStatus.CANCELLED]]
    assert labels == ["shipped", "partially shipped", "backordered", "rejected", "cancelled"]


def test_history_includes_backorder_events():
    session = resume(base(), [
        "order 2026-03-02 O-1 acme A-100:5",
        "order 2026-03-02 O-2 bob A-100:3",
        "restock 2026-03-03 WEST A-100 6",
        "cancel 2026-03-04 O-2",
    ])
    assert history(session.events, "O-2") == [
        "2026-03-02 order O-2 placed by bob: 3 units",
        "2026-03-02 order O-2 backordered 3 x A-100",
        "2026-03-03 order O-2 filled 1 x A-100 from backorder, 2 left",
        "2026-03-03 shipment S-0002 for O-2 from WEST: 1 units",
        "2026-03-03 invoice INV-0002 for O-2: 20.00",
        "2026-03-04 order O-2 cancelled, 2 backordered units released",
    ]
    assert history(session.events, "O-9") == []


SAVED = """fulfillment 2
product A-100 1250 std active Blue widget
product B-200 399 reduced active Bolt pack
product C-300 4000 zero active Big crate
product D-400 25 std discontinued Washer
warehouse EAST 1
warehouse WEST 2
warehouse NORTH 3
stock NORTH D-400 6
order O-2 2026-03-02 acme partial C-300:3,B-200:2,A-100:1
order O-10 2026-03-02 bob partial A-100:4
order O-3 2026-03-02 carol cancelled B-200:1
order O-4 2026-03-03 dave rejected D-400:9
order O-5 2026-03-03 erin shipped D-400:1
shipment S-0001 O-2 EAST 2026-03-02 A-100:1
shipment S-0002 O-2 WEST 2026-03-02 C-300:1
shipment S-0003 O-10 EAST 2026-03-02 A-100:1
shipment S-0004 O-5 NORTH 2026-03-03 D-400:1
invoice INV-0001 O-2 2026-03-02 1000 C-300:1,A-100:1
invoice INV-0002 O-10 2026-03-02 500 A-100:1
invoice INV-0003 O-5 2026-03-03 500 D-400:1
backorder O-10 A-100 3
backorder O-2 B-200 2
backorder O-2 C-300 2
"""

SAVED_SCRIPT = [
    "restock 2026-03-01 EAST A-100 2",
    "restock 2026-03-01 WEST C-300 1",
    "restock 2026-03-01 NORTH D-400 7",
    "discontinue 2026-03-01 D-400",
    "order 2026-03-02 O-2 acme C-300:3 B-200:2 A-100:1",
    "order 2026-03-02 O-10 bob A-100:4",
    "order 2026-03-02 O-3 carol B-200:1",
    "order 2026-03-03 O-4 dave D-400:9",
    "cancel 2026-03-03 O-3",
    "order 2026-03-03 O-5 erin D-400:1",
]


def test_save_writes_version_2():
    assert save(State.new()) == "fulfillment 2\n"
    state = after(SAVED_SCRIPT)
    assert save(state) == SAVED


def test_load_round_trips_version_2():
    state = after(SAVED_SCRIPT + [
        "order 2026-03-04 O-6 frank A-100:25",
        "restock 2026-03-05 NORTH A-100 13",
    ])
    text = save(state)
    loaded = load(text)
    assert loaded == state
    assert save(loaded) == text
    assert loaded.invoices[-1].lines == [
        InvoiceLine(sku="A-100", qty=10, price=1250, amount=12500, discount=625, tax=2375)]
    assert loaded.backlog("A-100") == [bo("O-6", "2026-03-04", "A-100", 15)]
    windows = load(text.replace("\n", "\r\n").replace("\nshipment S-0001", "\n\n  \nshipment   S-0001"))
    assert windows == state


def test_load_sorts_backorders_and_takes_the_order_date():
    text = V2_HEAD + """order O-9 2026-03-04 acme backordered A-100:5,B-200:1
order O-10 2026-03-04 bob backordered A-100:2
order O-5 2026-03-01 carol partial A-100:9
shipment S-0001 O-5 EAST 2026-03-01 A-100:4
invoice INV-0001 O-5 2026-03-01 500 A-100:4

backorder O-9 B-200 1
backorder O-9 A-100 5
backorder O-10 A-100 2
backorder O-5 A-100 5
"""
    state = load(text)
    assert state.backorders == [
        bo("O-5", "2026-03-01", "A-100", 5),
        bo("O-10", "2026-03-04", "A-100", 2),
        bo("O-9", "2026-03-04", "A-100", 5),
        bo("O-9", "2026-03-04", "B-200", 1),
    ]
    assert log(["restock 2026-03-05 WEST A-100 6"], state) == [
        "2026-03-05 restocked 6 x A-100 at WEST",
        "2026-03-05 order O-5 filled 5 x A-100 from backorder, 0 left",
        "2026-03-05 shipment S-0002 for O-5 from WEST: 5 units",
        "2026-03-05 invoice INV-0002 for O-5: 70.00",
        "2026-03-05 order O-10 filled 1 x A-100 from backorder, 1 left",
        "2026-03-05 shipment S-0003 for O-10 from WEST: 1 units",
        "2026-03-05 invoice INV-0003 for O-10: 20.00",
    ]
    filled = after(["restock 2026-03-05 WEST A-100 6"], state)
    assert statuses(filled) == {
        "O-9": OrderStatus.BACKORDERED,
        "O-10": OrderStatus.PARTIALLY_SHIPPED,
        "O-5": OrderStatus.SHIPPED,
    }


V1 = """fulfillment 1
product A-100 1250 std active Blue widget
product C-300 4000 zero discontinued Big crate
warehouse EAST 1
warehouse WEST 2
stock WEST A-100 7
order O-1 2026-03-02 acme shipped A-100:25
order O-2 2026-03-02 bob rejected C-300:2
shipment S-0001 O-1 EAST 2026-03-02 A-100:25
invoice INV-0001 O-1 2026-03-02 0 A-100:25
"""


def test_load_prices_invoices_after_the_orders_earlier_ones():
    text = V2_HEAD + """\
order O-1 2026-03-02 acme shipped B-200:11
order O-2 2026-03-02 bob partial B-200:10,A-100:3
shipment S-0001 O-2 EAST 2026-03-02 B-200:1
shipment S-0002 O-1 EAST 2026-03-02 B-200:1
shipment S-0003 O-2 WEST 2026-03-03 B-200:9
shipment S-0004 O-1 WEST 2026-03-03 B-200:10
invoice INV-0001 O-2 2026-03-02 500 B-200:1
invoice INV-0002 O-1 2026-03-02 500 B-200:1
invoice INV-0003 O-2 2026-03-03 0 B-200:9
invoice INV-0004 O-1 2026-03-03 0 B-200:10
backorder O-2 A-100 3
"""
    state = load(text)
    assert [(i.number, [(l.qty, l.amount, l.discount, l.tax) for l in i.lines]) for i in state.invoices] == [
        ("INV-0001", [(1, 399, 0, 20)]),
        ("INV-0002", [(1, 399, 0, 20)]),
        ("INV-0003", [(9, 3591, 0, 180)]),
        ("INV-0004", [(10, 3990, 0, 199)]),
    ]
    assert save(state) == text
    assert order_report(state)[0] == "O-1 2026-03-02 acme: shipped, 11 of 11 units, value 46.08, invoiced 51.08"


def test_version_1_files_still_load():
    state = load(V1)
    assert statuses(state) == {"O-1": OrderStatus.SHIPPED, "O-2": OrderStatus.REJECTED}
    assert state.backorders == []
    assert state.inventory.on_hand("WEST", "A-100") == 7
    assert state.products["C-300"].discontinued
    assert state.invoices[0].lines == [
        InvoiceLine(sku="A-100", qty=25, price=1250, amount=31250, discount=1563, tax=5937)]
    assert state.invoices[0].total() == 35624
    assert save(state) == V1.replace("fulfillment 1", "fulfillment 2")
    assert load(V1.replace("\n", "\r\n")) == state
    assert log(["order 2026-03-03 O-3 carol A-100:9"], state) == [
        "2026-03-03 order O-3 placed by carol: 9 units",
        "2026-03-03 order O-3 backordered 2 x A-100",
        "2026-03-03 shipment S-0002 for O-3 from WEST: 7 units",
        "2026-03-03 invoice INV-0002 for O-3: 110.00",
    ]


def test_version_1_rejects_version_2_records():
    head = "fulfillment 1\nproduct A-100 1250 std active Blue widget\n"
    for word in ["partial", "backordered", "cancelled"]:
        assert load_error(head + f"order O-1 2026-03-02 acme {word} A-100:3\n") == f"line 3: invalid status `{word}`"
    v1_order = head + "order O-1 2026-03-02 acme shipped A-100:3\n"
    assert load_error(v1_order + "backorder O-1 A-100 1\n") == "line 4: `backorder` records need version 2"
    assert load_error(v1_order + "\nbackorder x\n") == "line 5: `backorder` records need version 2"
    credit = "invoice INV-0001 O-1 2026-03-02 -500 A-100:3\n"
    assert load_error(v1_order + credit) == "line 4: invalid shipping `-500`"
    assert load_error("fulfillment 3\n") == "line 1: unsupported version `3`"
    assert load_error("\n\nfulfillment 2.0\n") == "line 3: unsupported version `2.0`"
    assert load_error("") == "line 1: missing header"
    assert load_error("\n \nfulfillment\n") == "line 3: missing header"
    assert load_error("product A-100 1250 std active Blue widget\n") == "line 1: missing header"


def test_backorder_record_errors():
    head = V2_HEAD + "order O-1 2026-03-02 acme backordered A-100:3\n"
    cases = [
        ("backorder O-1 A-100", "`backorder` takes 3 fields, got 2"),
        ("backorder O-1 A-100 1 2", "`backorder` takes 3 fields, got 4"),
        ("backorder o-1 a-100 0", "invalid order id `o-1`"),
        ("backorder O-7 a-100 0", "invalid SKU `a-100`"),
        ("backorder O-7 A-100 0", "invalid quantity `0`"),
        ("backorder O-7 A-100 10001", "invalid quantity `10001`"),
        ("backorder O-7 A-100 1", "unknown order `O-7`"),
        ("backorder O-1 B-200 1", "order `O-1` has no line for `B-200`"),
        ("backorder O-1 Z-999 1", "order `O-1` has no line for `Z-999`"),
    ]
    for record, message in cases:
        assert load_error(head + record + "\n") == f"line 7: {message}"
    twice = head + "backorder O-1 A-100 1\nbackorder O-1 A-100 2\n"
    assert load_error(twice) == "line 8: duplicate backorder of `A-100` for `O-1`"
    early = V2_HEAD + "backorder O-1 A-100 1\norder O-1 2026-03-02 acme backordered A-100:3\n"
    assert load_error(early) == "line 6: unknown order `O-1`"


def test_old_load_errors():
    head = V2_HEAD
    cases = [
        ("product C-300 4000 zero active", "`product` takes at least 5 fields, got 4"),
        ("product C-300 40.00 zero active Big crate", "invalid price `40.00`"),
        ("product C-300 0 zero active Big crate", "invalid price `0`"),
        ("product C-300 4000 vat active Big crate", "invalid tax class `vat`"),
        ("product C-300 4000 zero gone Big crate", "invalid product state `gone`"),
        ("product A-100 4000 zero active Big crate", "duplicate product `A-100`"),
        ("warehouse EAST", "`warehouse` takes 2 fields, got 1"),
        ("warehouse NORTH 2", "duplicate priority 2"),
        ("warehouse WEST 3", "duplicate warehouse `WEST`"),
        ("widget A-100", "unknown record `widget`"),
        ("stock SOUTH A-100 0", "invalid quantity `0`"),
        ("stock SOUTH Z-999 4", "unknown warehouse `SOUTH`"),
        ("stock EAST Z-999 4", "unknown product `Z-999`"),
        ("order O-1 2026-03-02 acme shipped A-100:1,A-100:2", "invalid items `A-100:1,A-100:2`"),
        ("order O-1 2026-03-02 acme sent A-100:1", "invalid status `sent`"),
        ("order O-1 2026-03-02 acme shipped A-100:1,Z-999:2", "unknown product `Z-999`"),
        ("shipment S-0002 O-1 EAST 2026-03-02 A-100:1", "expected shipment `S-0001`, got `S-0002`"),
        ("shipment S-0001 O-1 EAST 2026-03-02 A-100:1", "unknown order `O-1`"),
        ("invoice INV-0001 O-1 2026-03-02 5.00 A-100:1", "invalid shipping `5.00`"),
        ("invoice INV-0002 O-1 2026-03-02 0 A-100:1", "expected invoice `INV-0001`, got `INV-0002`"),
    ]
    for record, message in cases:
        assert load_error(head + "\n" + record + "\n") == f"line 7: {message}"
    stocked = head + "stock EAST A-100 4\nstock EAST A-100 5\n"
    assert load_error(stocked) == "line 7: duplicate stock of `A-100` at `EAST`"


def test_order_report_shows_backordered_units():
    state = after(SAVED_SCRIPT)
    assert order_report(state) == [
        "O-2 2026-03-02 acme: partially shipped, 2 of 6 units, 4 backordered, value 143.38, invoiced 65.00",
        "O-10 2026-03-02 bob: partially shipped, 1 of 4 units, 3 backordered, value 60.00, invoiced 20.00",
        "O-3 2026-03-02 carol: cancelled, 0 of 1 units, value 4.19, invoiced 0.00",
        "O-4 2026-03-03 dave: rejected, 0 of 9 units, value 2.70, invoiced 0.00",
        "O-5 2026-03-03 erin: shipped, 1 of 1 units, value 0.30, invoiced 5.30",
    ]


def test_activity_report_counts_backorders():
    session = resume(base(), SAVED_SCRIPT + ["cancel 2026-03-04 O-10", "restock 2026-03-04 EAST B-200 3"])
    assert activity_report(session.events) == [
        "orders placed: 4",
        "orders rejected: 1",
        "shipments: 5, units shipped: 6",
        "invoices: 4, invoiced: 98.68",
        "units restocked: 13",
        "units backordered: 8",
        "units filled from backorder: 2",
        "orders cancelled: 2, units released: 4",
    ]
    assert activity_report([]) == [
        "orders placed: 0",
        "orders rejected: 0",
        "shipments: 0, units shipped: 0",
        "invoices: 0, invoiced: 0.00",
        "units restocked: 0",
        "units backordered: 0",
        "units filled from backorder: 0",
        "orders cancelled: 0, units released: 0",
    ]


def test_backorder_report():
    assert backorder_report(base()) == ["no backorders"]
    assert backorder_report(after(SAVED_SCRIPT)) == [
        "A-100 Blue widget: 3 units backordered",
        "  O-10 2026-03-02 bob: 3",
        "B-200 Bolt pack: 2 units backordered",
        "  O-2 2026-03-02 acme: 2",
        "C-300 Big crate: 2 units backordered",
        "  O-2 2026-03-02 acme: 2",
    ]
    state = after(["order 2026-03-02 O-9 acme A-100:3", "order 2026-03-02 O-10 bob A-100:2",
                   "restock 2026-03-03 EAST A-100 1"])
    assert backorder_report(state) == [
        "A-100 Blue widget: 4 units backordered",
        "  O-10 2026-03-02 bob: 1",
        "  O-9 2026-03-02 acme: 3",
    ]


def test_stock_report_is_unchanged():
    state = after([
        "restock 2026-03-01 WEST B-200 4",
        "restock 2026-03-01 WEST A-100 2",
        "order 2026-03-02 O-1 acme A-100:3",
    ])
    assert stock_report(state) == [
        "EAST (priority 1)",
        "  empty",
        "WEST (priority 2)",
        "  B-200: 4",
        "NORTH (priority 3)",
        "  empty",
    ]


def test_a_restock_without_backorders_just_adds_stock():
    state = after(["order 2026-03-02 O-1 acme B-200:2"])
    assert log(["restock 2026-03-03 NORTH A-100 4"], state) == ["2026-03-03 restocked 4 x A-100 at NORTH"]
    assert after(["restock 2026-03-03 NORTH A-100 4"], state).inventory.on_hand("NORTH", "A-100") == 4


def test_run_reports_failing_lines():
    lines = [
        "# a comment",
        "order 2026-03-02 O-1 acme C-300:2",
        "",
        "   # another",
        "discontinue 2026-03-03 C-300",
    ]
    assert run_error(lines) == "line 5: product `C-300` has 2 backordered units"
    assert run_error(["cancel 2026-03-02 O-1"]) == "line 1: unknown order `O-1`"
    assert run_error(["order 2026-03-02 O-1 acme A-100:1", "cancel 2026-03-02 O-1 x"]) == \
        "line 2: `cancel` takes 2 arguments, got 3"
    session = run(SETUP + ["order 2026-03-02 O-1 acme A-100:1", "cancel 2026-03-02 O-1"])
    assert session.state.orders["O-1"].status == OrderStatus.CANCELLED
    assert len(session.events) == 7 + 3


def _check_invariants(state, events, restocked):
    stock = 0
    for code in state.inventory.codes():
        for sku in state.inventory.skus_at(code):
            stock += state.inventory.on_hand(code, sku)
    shipped_total = sum(s.units() for s in state.shipments)
    assert restocked - shipped_total == stock
    for sku in ["A-100", "B-200", "C-300"]:
        if state.backlog(sku):
            assert state.inventory.total(sku) == 0
    keys = [(b.date.key(), b.order, b.sku) for b in state.backorders]
    assert keys == sorted(keys)
    assert all(b.qty > 0 for b in state.backorders)
    released = {}
    for e in events:
        if isinstance(e, OrderCancelled):
            released[e.order] = e.released
    for order in state.orders.values():
        shipped = state.shipped_units(order.id)
        waiting = state.backordered_units(order.id)
        assert shipped == sum(line.qty for i in state.invoices_of(order.id) for line in i.lines)
        if order.status == OrderStatus.CANCELLED:
            assert waiting == 0
            assert shipped + released[order.id] == order.units()
        else:
            assert shipped + waiting == order.units()
        if order.status == OrderStatus.SHIPPED:
            assert waiting == 0
        if order.status == OrderStatus.BACKORDERED:
            assert shipped == 0
        if order.status == OrderStatus.PARTIALLY_SHIPPED:
            assert shipped > 0 and waiting > 0
        invoices = state.invoices_of(order.id)
        if invoices:
            net = sum(i.subtotal() - i.discount() for i in invoices)
            later = [i.shipping for i in invoices[1:]]
            assert all(shipping <= 0 for shipping in later)
            assert sum(later) == (-invoices[0].shipping if net >= 10000 else 0)
        for line in order.lines:
            billed = [l for i in state.invoices_of(order.id) for l in i.lines if l.sku == line.sku]
            units = sum(l.qty for l in billed)
            if units:
                whole = price_line(state.products[line.sku], units, line.qty, 0)
                assert sum(l.discount for l in billed) == whole.discount
                assert sum(l.tax for l in billed) == whole.tax
    assert load(save(state)) == state


def test_random_scripts_conserve_units():
    rng = random.Random(7)
    skus = ["A-100", "B-200", "C-300"]
    codes = ["EAST", "WEST", "NORTH"]
    for case in range(100):
        state = base()
        events = []
        restocked = 0
        orders = []
        for step in range(20):
            date = f"2026-03-{1 + step // 4:02d}"
            kind = rng.randrange(10)
            if kind < 4:
                qty = rng.randrange(1, 16)
                line = f"restock {date} {rng.choice(codes)} {rng.choice(skus)} {qty}"
            elif kind < 9:
                picked = rng.sample(skus, rng.randrange(1, 4))
                items = " ".join(f"{sku}:{rng.choice([rng.randrange(1, 13), rng.randrange(20, 31)])}" for sku in picked)
                order = f"O-{rng.randrange(1, 40)}"
                if order in orders:
                    continue
                orders.append(order)
                line = f"order {date} {order} c{case} {items}"
            else:
                if not orders:
                    continue
                line = f"cancel {date} {rng.choice(orders)}"
            try:
                state, caused = apply_line(state, line)
            except FulfillmentError as e:
                assert e.kind == "not_cancellable"
                continue
            events += caused
            if line.startswith("restock"):
                restocked += int(line.split()[-1])
        _check_invariants(state, events, restocked)
