import random

from allocate import Pick, allocate
from audit_log import Adjusted, Discarded, Moved, Received, Shipped, format_entry
from commands import Adjust, Discard, JournalLine, Receive, Ship, Transfer
from dates import Date, parse_date
from engine import apply
from parse import parse_line
from products import parse_catalog
from reports import activity_report, reorder_report, stock_report
from session import run
from stock import Lot, Stock, StockError, explain


def catalog():
    return parse_catalog(["A-100 | Paracetamol 500mg | 20", "B-200 | Bandages | 5", "C-300 | Saline 1L | 0"])


def day(text):
    d = parse_date(text)
    assert d is not None, f"a valid test date: {text}"
    return d


def stock_after(lines):
    return run(catalog(), lines).stock


def apply_line(stock, text):
    return apply(stock, catalog(), parse_line(text))


def entries_of(stock, text):
    _, entries = apply_line(stock, text)
    return entries


def stock_of(stock, text):
    after, _ = apply_line(stock, text)
    return after


def lot(id, expiry, qty):
    return Lot(id=id, expiry=day(expiry), qty=qty)


def quantity_error(text):
    return f"quantity must be a whole number from 1 to 100000, got `{text}`"


def parse_error(text):
    try:
        parse_line(text)
    except ValueError as e:
        return str(e)
    return "no error"


def err(kind, sku, have=None, want=None, location=None, lot=None, expiry=None):
    return (kind, sku, have, want, location, lot, expiry)


def error_tuple(e):
    return (e.kind, e.sku, e.have, e.want, e.location, e.lot, e.expiry)


def error_of(stock, text):
    try:
        apply_line(stock, text)
    except StockError as e:
        return error_tuple(e)
    return None


def allocate_error(stock, sku, qty, today):
    try:
        allocate(stock, sku, qty, today)
    except StockError as e:
        return error_tuple(e)
    return None


def run_error(lines):
    try:
        run(catalog(), lines)
    except ValueError as e:
        return str(e)
    return "no error"


def catalog_error(lines):
    try:
        parse_catalog(lines)
    except ValueError as e:
        return str(e)
    return "no error"


def test_dates_are_strict():
    assert parse_date("2026-03-01") == Date(year=2026, month=3, day=1)
    assert parse_date("2024-02-29") == Date(year=2024, month=2, day=29)
    for bad in ["2026-02-29", "2100-01-01", "1999-12-31", "2026-3-01", "2026-04-31", "2026/03/01", "", "2026-00-10"]:
        assert parse_date(bad) is None
    assert Date(year=2026, month=3, day=1).iso() == "2026-03-01"
    assert day("2026-03-01").is_before(day("2026-03-02"))
    assert not day("2026-03-02").is_before(day("2026-03-02"))
    assert day("2025-12-31").key() == 20251231


def test_the_catalog_is_unchanged():
    c = catalog()
    assert c.has("B-200")
    assert not c.has("Z-999")
    assert c.name_of("A-100") == "Paracetamol 500mg"
    assert catalog_error(["A-100 | Pills"]) == "catalog line 1: expected `SKU | name | reorder level`"
    assert catalog_error(["", "a-1 | Pills | 3"]) == "catalog line 2: invalid SKU `a-1`"
    assert catalog_error(["A-1 | Pills | 3", "A-1 | More | 4"]) == "catalog line 2: duplicate SKU `A-1`"
    assert catalog_error(["A-1 |  | 3"]) == "catalog line 1: missing name"
    assert catalog_error(["A-1 | Pills | -3"]) == "catalog line 1: invalid reorder level `-3`"


def test_existing_commands_still_parse():
    assert parse_line("2026-03-02 ship A-100 20") == JournalLine(date=day("2026-03-02"), command=Ship(sku="A-100", qty=20))
    moved = Transfer(sku="A-100", source="MAIN", target="B2", qty=10)
    assert parse_line("  2026-03-03   transfer  A-100 MAIN B2 10 ") == JournalLine(date=day("2026-03-03"), command=moved)
    assert parse_line("2026-03-03 ship ZZ-9 100000") == JournalLine(
        date=day("2026-03-03"), command=Ship(sku="ZZ-9", qty=100000))


def test_existing_parse_errors():
    assert parse_error("") == "empty line"
    assert parse_error("   ") == "empty line"
    assert parse_error("2026-13-01 ship A-100 1") == "invalid date `2026-13-01`"
    assert parse_error("ship A-100 1") == "invalid date `ship`"
    assert parse_error("2026-03-01") == "missing command"
    assert parse_error("2026-03-01 sell A-100 1") == "unknown command `sell`"
    assert parse_error("2026-03-01 ship A-100") == "`ship` takes 2 arguments, got 1"
    assert parse_error("2026-03-01 transfer A-100 MAIN B2") == "`transfer` takes 4 arguments, got 3"
    assert parse_error("2026-03-01 ship a-100 1") == "invalid SKU `a-100`"
    assert parse_error("2026-03-01 transfer A-100 main B2 1") == "invalid location `main`"
    assert parse_error("2026-03-01 transfer A-100 MAIN B2 x") == quantity_error("x")
    for bad in ["0", "100001", "1.5", "-2", "+3"]:
        assert parse_error(f"2026-03-01 ship A-100 {bad}") == quantity_error(bad)
    assert parse_error("2026-03-01 transfer A-100 MAIN MAIN 1") == "`transfer` needs two different locations"
    assert parse_error("2026-03-01 transfer A-100 MAIN MAIN 0") == quantity_error("0")


def test_parse_receive_with_a_lot():
    receive = Receive(sku="A-100", location="MAIN", qty=50, lot="L-1", expiry=day("2026-09-30"))
    expected = JournalLine(date=day("2026-03-01"), command=receive)
    assert parse_line("2026-03-01 receive A-100 MAIN 50 L-1 2026-09-30") == expected
    assert parse_line(" 2026-03-01  receive A-100  MAIN 50   L-1 2026-09-30  ") == expected
    long_receive = Receive(sku="A-100", location="MAIN", qty=1, lot="ABCDEFGHIJ12", expiry=day("2026-01-31"))
    assert parse_line("2026-03-01 receive A-100 MAIN 1 ABCDEFGHIJ12 2026-01-31") == JournalLine(
        date=day("2026-03-01"), command=long_receive)


def test_receive_parse_errors():
    d = "2026-03-01 receive"
    assert parse_error(f"{d} A-100 MAIN 50") == "`receive` takes 5 arguments, got 3"
    assert parse_error(f"{d} A-100 MAIN 50 L1 2026-09-30 X") == "`receive` takes 5 arguments, got 6"
    assert parse_error(f"{d} a MAIN 50 l1 bad") == "invalid SKU `a`"
    assert parse_error(f"{d} A-100 main 50 l1 bad") == "invalid location `main`"
    assert parse_error(f"{d} A-100 MAIN 0 l1 bad") == quantity_error("0")
    assert parse_error(f"{d} A-100 MAIN 50 l1 bad") == "invalid lot `l1`"
    assert parse_error(f"{d} A-100 MAIN 50 L_1 2026-09-30") == "invalid lot `L_1`"
    assert parse_error(f"{d} A-100 MAIN 50 ABCDEFGHIJ123 2026-09-30") == "invalid lot `ABCDEFGHIJ123`"
    assert parse_error(f"{d} A-100 MAIN 50 L1 2026-02-30") == "invalid expiry date `2026-02-30`"
    assert parse_error(f"{d} A-100 MAIN 50 L1 30-09-2026") == "invalid expiry date `30-09-2026`"


def test_parse_adjust_and_discard():
    minus = Adjust(sku="A-100", location="MAIN", lot="L1", delta=-3)
    assert parse_line("2026-03-02 adjust A-100 MAIN L1 -3") == JournalLine(date=day("2026-03-02"), command=minus)
    plus = Adjust(sku="A-100", location="MAIN", lot="L1", delta=4)
    assert parse_line("2026-03-02 adjust A-100 MAIN L1 +4") == JournalLine(date=day("2026-03-02"), command=plus)
    assert parse_error("2026-03-02 adjust A-100 MAIN -3") == "`adjust` takes 4 arguments, got 3"
    assert parse_error("2026-03-02 adjust A-100 MAIN l1 -3") == "invalid lot `l1`"
    assert parse_error("2026-03-02 adjust A-100 MAIN L1 0") == (
        "adjustment must be a non-zero whole number from -100000 to 100000, got `0`")
    discard = Discard(sku="A-100", location="MAIN")
    assert parse_line("2026-03-05 discard A-100 MAIN") == JournalLine(date=day("2026-03-05"), command=discard)
    assert parse_error("2026-03-05 discard A-100") == "`discard` takes 2 arguments, got 1"
    assert parse_error("2026-03-05 discard A-100 MAIN X") == "`discard` takes 2 arguments, got 3"
    assert parse_error("2026-03-05 discard A-100 main") == "invalid location `main`"


def test_receiving_keeps_lots_apart():
    stock = stock_after([
        "2026-03-01 receive A-100 MAIN 30 L2 2026-06-01",
        "2026-03-01 receive A-100 MAIN 20 L1 2026-05-01",
        "2026-03-02 receive A-100 MAIN 5 L2 2026-06-01",
        "2026-03-02 receive A-100 B2 7 L3 2026-05-01",
    ])
    assert stock.lots("A-100", "MAIN") == [lot("L1", "2026-05-01", 20), lot("L2", "2026-06-01", 35)]
    assert stock.lots("A-100", "B2") == [lot("L3", "2026-05-01", 7)]
    assert stock.lots("A-100", "X1") == []
    assert stock.lots("B-200", "MAIN") == []
    assert stock.on_hand("A-100", "MAIN") == 55
    assert stock.total("A-100") == 62
    assert stock.locations("A-100") == ["B2", "MAIN"]
    entries = entries_of(Stock.empty(), "2026-03-01 receive A-100 MAIN 30 L2 2026-06-01")
    received = Received(date=day("2026-03-01"), sku="A-100", location="MAIN", lot="L2", expiry=day("2026-06-01"),
                        qty=30)
    assert entries == [received]
    ties = stock_after([
        "2026-03-01 receive A-100 MAIN 1 L9 2026-05-01",
        "2026-03-01 receive A-100 MAIN 2 L10 2026-05-01",
        "2026-03-01 receive A-100 MAIN 3 K1 2026-05-02",
    ])
    assert ties.lots("A-100", "MAIN") == [
        lot("L10", "2026-05-01", 2),
        lot("L9", "2026-05-01", 1),
        lot("K1", "2026-05-02", 3),
    ]


def test_a_lot_keeps_one_expiry_date():
    stock = stock_after(["2026-03-01 receive A-100 MAIN 10 L1 2026-05-01"])
    assert error_of(stock, "2026-03-02 receive A-100 B2 5 L1 2026-06-01") == err(
        "lot_mismatch", "A-100", lot="L1", expiry=day("2026-05-01"))
    same = stock_of(stock, "2026-03-02 receive A-100 B2 5 L1 2026-05-01")
    assert same.lots("A-100", "B2") == [lot("L1", "2026-05-01", 5)]
    other_sku = stock_of(stock, "2026-03-02 receive B-200 MAIN 5 L1 2026-07-01")
    assert other_sku.lots("B-200", "MAIN") == [lot("L1", "2026-07-01", 5)]
    gone = stock_of(stock, "2026-03-02 ship A-100 10")
    again = stock_of(gone, "2026-03-03 receive A-100 MAIN 4 L1 2026-08-01")
    assert again.lots("A-100", "MAIN") == [lot("L1", "2026-08-01", 4)]
    assert error_of(stock, "2026-03-02 receive Z-999 MAIN 1 L1 2026-01-01") == err("unknown_product", "Z-999")


def test_ship_takes_the_earliest_expiry_first():
    stock = stock_after([
        "2026-03-01 receive A-100 MAIN 10 L2 2026-06-01",
        "2026-03-01 receive A-100 MAIN 4 L1 2026-05-01",
        "2026-03-01 receive A-100 B2 3 L1 2026-05-01",
        "2026-03-01 receive A-100 B2 8 L0 2026-07-01",
    ])
    after, entries = apply_line(stock, "2026-03-10 ship A-100 15")
    d = day("2026-03-10")
    assert entries == [
        Shipped(date=d, sku="A-100", location="B2", lot="L1", qty=3),
        Shipped(date=d, sku="A-100", location="MAIN", lot="L1", qty=4),
        Shipped(date=d, sku="A-100", location="MAIN", lot="L2", qty=8),
    ]
    assert after.lots("A-100", "MAIN") == [lot("L2", "2026-06-01", 2)]
    assert after.lots("A-100", "B2") == [lot("L0", "2026-07-01", 8)]
    assert after.total("A-100") == 10
    ties = stock_after([
        "2026-03-01 receive A-100 MAIN 2 L9 2026-05-01",
        "2026-03-01 receive A-100 MAIN 2 L10 2026-05-01",
    ])
    t = day("2026-03-02")
    assert entries_of(ties, "2026-03-02 ship A-100 3") == [
        Shipped(date=t, sku="A-100", location="MAIN", lot="L10", qty=2),
        Shipped(date=t, sku="A-100", location="MAIN", lot="L9", qty=1),
    ]


def test_ship_never_takes_expired_lots():
    stock = stock_after([
        "2026-03-01 receive A-100 MAIN 5 L1 2026-03-09",
        "2026-03-01 receive A-100 MAIN 5 L2 2026-03-10",
        "2026-03-01 receive A-100 B2 5 L3 2026-04-01",
    ])
    after, entries = apply_line(stock, "2026-03-10 ship A-100 8")
    d = day("2026-03-10")
    assert entries == [
        Shipped(date=d, sku="A-100", location="MAIN", lot="L2", qty=5),
        Shipped(date=d, sku="A-100", location="B2", lot="L3", qty=3),
    ]
    assert after.lots("A-100", "MAIN") == [lot("L1", "2026-03-09", 5)]
    assert after.lots("A-100", "B2") == [lot("L3", "2026-04-01", 2)]
    e = day("2026-03-09")
    assert entries_of(stock, "2026-03-09 ship A-100 6") == [
        Shipped(date=e, sku="A-100", location="MAIN", lot="L1", qty=5),
        Shipped(date=e, sku="A-100", location="MAIN", lot="L2", qty=1),
    ]


def test_not_enough_unexpired_stock():
    stock = stock_after([
        "2026-03-01 receive A-100 MAIN 5 L1 2026-03-09",
        "2026-03-01 receive A-100 MAIN 5 L2 2026-03-10",
        "2026-03-01 receive A-100 B2 5 L3 2026-04-01",
    ])
    assert error_of(stock, "2026-03-10 ship A-100 11") == err("expired", "A-100", have=10, want=11)
    assert error_of(stock, "2026-03-10 ship A-100 16") == err("not_enough", "A-100", have=15, want=16)
    assert error_of(stock, "2026-04-02 ship A-100 10") == err("expired", "A-100", have=0, want=10)
    assert error_of(stock, "2026-03-10 ship C-300 1") == err("not_enough", "C-300", have=0, want=1)
    journal = [
        "2026-03-01 receive A-100 MAIN 5 L1 2026-03-09",
        "2026-03-01 receive A-100 MAIN 5 L2 2026-03-10",
        "",
        "2026-03-10 ship A-100 6",
    ]
    assert run_error(journal) == "line 4: not enough unexpired `A-100`: have 5, want 6"


def test_allocate_picks_lots():
    stock = stock_after([
        "2026-03-01 receive A-100 MAIN 5 L1 2026-03-09",
        "2026-03-01 receive A-100 MAIN 5 L2 2026-03-20",
        "2026-03-01 receive A-100 B2 5 L2 2026-03-20",
    ])
    assert allocate(stock, "A-100", 7, day("2026-03-10")) == [
        Pick(location="B2", lot="L2", qty=5),
        Pick(location="MAIN", lot="L2", qty=2),
    ]
    assert allocate(stock, "A-100", 6, day("2026-03-09")) == [
        Pick(location="MAIN", lot="L1", qty=5),
        Pick(location="B2", lot="L2", qty=1),
    ]
    assert allocate_error(stock, "A-100", 11, day("2026-03-10")) == err("expired", "A-100", have=10, want=11)
    assert allocate_error(stock, "A-100", 16, day("2026-03-10")) == err("not_enough", "A-100", have=15, want=16)


def test_adjusting_a_lot():
    stock = stock_after([
        "2026-03-01 receive A-100 MAIN 10 L1 2026-05-01",
        "2026-03-01 receive A-100 MAIN 2 L0 2026-03-02",
    ])
    more, entries = apply_line(stock, "2026-03-05 adjust A-100 MAIN L1 +5")
    assert entries == [Adjusted(date=day("2026-03-05"), sku="A-100", location="MAIN", lot="L1", delta=5)]
    assert more.lots("A-100", "MAIN") == [lot("L0", "2026-03-02", 2), lot("L1", "2026-05-01", 15)]
    emptied = stock_of(stock, "2026-03-05 adjust A-100 MAIN L1 -10")
    assert emptied.lots("A-100", "MAIN") == [lot("L0", "2026-03-02", 2)]
    expired_lot = stock_of(emptied, "2026-03-05 adjust A-100 MAIN L0 -2")
    assert expired_lot.locations("A-100") == []
    assert expired_lot.total("A-100") == 0
    assert error_of(stock, "2026-03-05 adjust A-100 MAIN L1 -11") == err("not_enough", "A-100", have=10, want=11)
    assert error_of(stock, "2026-03-05 adjust A-100 MAIN L2 +1") == err(
        "unknown_lot", "A-100", location="MAIN", lot="L2")
    assert error_of(stock, "2026-03-05 adjust A-100 B2 L1 -1") == err("unknown_lot", "A-100", location="B2", lot="L1")


def test_transfer_moves_lots_earliest_expiry_first():
    stock = stock_after([
        "2026-03-01 receive A-100 MAIN 4 L1 2026-03-01",
        "2026-03-01 receive A-100 MAIN 6 L2 2026-05-01",
        "2026-03-01 receive A-100 MAIN 10 L3 2026-06-01",
        "2026-03-01 receive A-100 B2 1 L2 2026-05-01",
    ])
    after, entries = apply_line(stock, "2026-03-10 transfer A-100 MAIN B2 8")
    d = day("2026-03-10")
    assert entries == [
        Moved(date=d, sku="A-100", source="MAIN", target="B2", lot="L1", qty=4),
        Moved(date=d, sku="A-100", source="MAIN", target="B2", lot="L2", qty=4),
    ]
    assert after.lots("A-100", "MAIN") == [lot("L2", "2026-05-01", 2), lot("L3", "2026-06-01", 10)]
    assert after.lots("A-100", "B2") == [lot("L1", "2026-03-01", 4), lot("L2", "2026-05-01", 5)]
    assert after.total("A-100") == 21
    assert error_of(stock, "2026-03-10 transfer A-100 MAIN B2 21") == err("not_enough", "A-100", have=20, want=21)
    assert error_of(stock, "2026-03-10 transfer A-100 X1 B2 1") == err("not_enough", "A-100", have=0, want=1)


def test_discard_removes_expired_lots():
    stock = stock_after([
        "2026-03-01 receive A-100 MAIN 4 L1 2026-03-01",
        "2026-03-01 receive A-100 MAIN 2 L0 2026-03-05",
        "2026-03-01 receive A-100 MAIN 6 L2 2026-03-10",
        "2026-03-01 receive A-100 B2 3 L1 2026-03-01",
    ])
    after, entries = apply_line(stock, "2026-03-10 discard A-100 MAIN")
    d = day("2026-03-10")
    assert entries == [
        Discarded(date=d, sku="A-100", location="MAIN", lot="L1", qty=4),
        Discarded(date=d, sku="A-100", location="MAIN", lot="L0", qty=2),
    ]
    assert after.lots("A-100", "MAIN") == [lot("L2", "2026-03-10", 6)]
    assert after.lots("A-100", "B2") == [lot("L1", "2026-03-01", 3)]
    again, none = apply_line(after, "2026-03-10 discard A-100 MAIN")
    assert none == []
    assert again.total("A-100") == 9
    assert entries_of(stock, "2026-03-10 discard B-200 MAIN") == []
    assert error_of(stock, "2026-03-10 discard Z-999 MAIN") == err("unknown_product", "Z-999")


def test_explain_every_error():
    assert explain(StockError("unknown_product", "A-100")) == "unknown product `A-100`"
    assert explain(StockError("not_enough", "A-100", have=5, want=8)) == "not enough `A-100`: have 5, want 8"
    assert explain(StockError("expired", "A-100", have=5, want=8)) == "not enough unexpired `A-100`: have 5, want 8"
    assert explain(StockError("unknown_lot", "A-100", location="MAIN", lot="L1")) == "no lot `L1` of `A-100` at MAIN"
    mismatch = StockError("lot_mismatch", "A-100", lot="L1", expiry=day("2026-05-01"))
    assert explain(mismatch) == "lot `L1` of `A-100` already expires 2026-05-01"


def test_audit_lines_name_lots():
    d = day("2026-03-02")
    received = Received(date=d, sku="A-100", location="MAIN", lot="L1", expiry=day("2026-09-30"), qty=50)
    assert format_entry(received) == "2026-03-02 received 50 x A-100 lot L1 at MAIN, expires 2026-09-30"
    shipped = Shipped(date=d, sku="A-100", location="MAIN", lot="L1", qty=20)
    assert format_entry(shipped) == "2026-03-02 shipped 20 x A-100 lot L1 from MAIN"
    down = Adjusted(date=d, sku="A-100", location="MAIN", lot="L1", delta=-3)
    assert format_entry(down) == "2026-03-02 adjusted A-100 lot L1 at MAIN by -3"
    up = Adjusted(date=d, sku="A-100", location="MAIN", lot="L1", delta=3)
    assert format_entry(up) == "2026-03-02 adjusted A-100 lot L1 at MAIN by +3"
    moved = Moved(date=d, sku="A-100", source="MAIN", target="B2", lot="L1", qty=10)
    assert format_entry(moved) == "2026-03-02 moved 10 x A-100 lot L1 from MAIN to B2"
    discarded = Discarded(date=d, sku="A-100", location="MAIN", lot="L1", qty=5)
    assert format_entry(discarded) == "2026-03-02 discarded 5 x A-100 lot L1 at MAIN"


def test_stock_report_groups_by_lot():
    stock = stock_after([
        "2026-03-01 receive A-100 MAIN 20 L2 2026-06-01",
        "2026-03-01 receive A-100 B2 10 L2 2026-06-01",
        "2026-03-01 receive A-100 MAIN 15 L1 2026-05-01",
        "2026-03-01 receive B-200 SHELF1 3 X9 2027-01-01",
        "2026-03-01 receive A-100 B2 1 A7 2026-06-01",
    ])
    assert stock_report(stock, catalog()) == [
        "A-100 Paracetamol 500mg: 46",
        "  lot L1, expires 2026-05-01: 15",
        "    MAIN: 15",
        "  lot A7, expires 2026-06-01: 1",
        "    B2: 1",
        "  lot L2, expires 2026-06-01: 30",
        "    B2: 10",
        "    MAIN: 20",
        "B-200 Bandages: 3",
        "  lot X9, expires 2027-01-01: 3",
        "    SHELF1: 3",
    ]
    assert stock_report(Stock.empty(), catalog()) == []


def test_reorder_report_counts_every_lot():
    stock = stock_after([
        "2026-03-01 receive A-100 MAIN 10 L1 2026-01-31",
        "2026-03-01 receive A-100 B2 5 L2 2026-09-30",
        "2026-03-01 receive B-200 MAIN 3 X1 2027-01-01",
    ])
    assert reorder_report(stock, catalog()) == [
        "A-100 Paracetamol 500mg: 15 on hand, reorder level 20",
        "B-200 Bandages: 3 on hand, reorder level 5",
    ]
    full = stock_of(stock, "2026-03-02 receive A-100 MAIN 5 L1 2026-01-31")
    assert reorder_report(full, catalog()) == ["B-200 Bandages: 3 on hand, reorder level 5"]


def test_running_a_journal():
    journal = [
        "2026-03-01 receive A-100 MAIN 30 L1 2026-03-04",
        "2026-03-01 receive A-100 MAIN 20 L2 2026-06-01",
        "",
        "2026-03-02 receive B-200 B2 3 X1 2027-01-01",
        "2026-03-03 ship A-100 12",
        "2026-03-03 adjust A-100 MAIN L2 -3",
        "2026-03-04 transfer A-100 MAIN B2 10",
        "2026-03-05 discard A-100 MAIN",
        "2026-03-05 discard A-100 B2",
    ]
    session = run(catalog(), journal)
    assert [format_entry(e) for e in session.audit] == [
        "2026-03-01 received 30 x A-100 lot L1 at MAIN, expires 2026-03-04",
        "2026-03-01 received 20 x A-100 lot L2 at MAIN, expires 2026-06-01",
        "2026-03-02 received 3 x B-200 lot X1 at B2, expires 2027-01-01",
        "2026-03-03 shipped 12 x A-100 lot L1 from MAIN",
        "2026-03-03 adjusted A-100 lot L2 at MAIN by -3",
        "2026-03-04 moved 10 x A-100 lot L1 from MAIN to B2",
        "2026-03-05 discarded 8 x A-100 lot L1 at MAIN",
        "2026-03-05 discarded 10 x A-100 lot L1 at B2",
    ]
    assert session.stock.lots("A-100", "MAIN") == [lot("L2", "2026-06-01", 17)]
    assert session.stock.locations("A-100") == ["MAIN"]
    assert activity_report(session.audit) == [
        "A-100: received 50, shipped 12, adjusted -3, moved 10, discarded 18",
        "B-200: received 3, shipped 0, adjusted 0, moved 0, discarded 0",
    ]
    assert run_error([
        "2026-03-01 receive A-100 MAIN 1 L1 2026-05-01",
        "",
        "2026-03-01 receive A-100 MAIN 1 l1 2026-05-01",
    ]) == "line 3: invalid lot `l1`"
    assert run_error([
        "2026-03-02 receive A-100 MAIN 1 L1 2026-05-01",
        "2026-03-01 ship A-100 1",
    ]) == "line 2: date 2026-03-01 comes before 2026-03-02"
    assert run_error([
        "2026-03-01 receive A-100 MAIN 1 L1 2026-05-01",
        "2026-03-01 receive A-100 B2 1 L1 2026-05-02",
    ]) == "line 2: lot `L1` of `A-100` already expires 2026-05-01"
    assert run_error(["2026-03-01 adjust A-100 MAIN L1 +1"]) == "line 1: no lot `L1` of `A-100` at MAIN"
    assert run_error(["", "2026-03-01 receive Z-999 MAIN 1 L1 2026-05-01"]) == "line 2: unknown product `Z-999`"


def test_shipping_takes_exactly_what_was_asked():
    rng = random.Random(11)
    cases = [(1, 1, 1, 1), (49, 49, 49, 159), (1, 1, 1, 3), (5, 5, 5, 10), (5, 5, 5, 11), (5, 5, 5, 16)]
    cases += [(rng.randrange(1, 50), rng.randrange(1, 50), rng.randrange(1, 50), rng.randrange(1, 160))
              for _ in range(94)]
    for q1, q2, q3, want in cases:
        stock = stock_after([
            f"2026-03-01 receive A-100 MAIN {q1} L1 2026-03-01",
            f"2026-03-01 receive A-100 MAIN {q2} L2 2026-04-01",
            f"2026-03-01 receive A-100 B2 {q3} L3 2026-03-20",
        ])
        if want > q1 + q2 + q3:
            assert error_of(stock, f"2026-03-05 ship A-100 {want}") == err(
                "not_enough", "A-100", have=q1 + q2 + q3, want=want)
        elif want > q2 + q3:
            assert error_of(stock, f"2026-03-05 ship A-100 {want}") == err("expired", "A-100", have=q2 + q3, want=want)
        else:
            after, entries = apply_line(stock, f"2026-03-05 ship A-100 {want}")
            d = day("2026-03-05")
            expected = [Shipped(date=d, sku="A-100", location="B2", lot="L3", qty=min(want, q3))]
            if want > q3:
                expected.append(Shipped(date=d, sku="A-100", location="MAIN", lot="L2", qty=want - q3))
            assert entries == expected
            assert after.total("A-100") == q1 + q2 + q3 - want
            assert after.lots("A-100", "MAIN")[0] == lot("L1", "2026-03-01", q1)
