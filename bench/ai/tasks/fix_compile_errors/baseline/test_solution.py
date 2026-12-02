import random

from inventory import Item, StockError, describe, format_cents, low_stock, report_lines, stock_value, take


def shelf():
    return [
        Item(sku="D-2", name="plate", quantity=10, price_cents=2500),
        Item(sku="A-1", name="bolt", quantity=120, price_cents=15),
        Item(sku="C-3", name="bracket", quantity=0, price_cents=399),
        Item(sku="B-7", name="hinge", quantity=4, price_cents=1205),
    ]


def error_of(items, sku, quantity):
    try:
        value = take(items, sku, quantity)
    except StockError as e:
        return (e.kind, e.sku, e.available, e.requested)
    raise AssertionError(f"take returned {value!r} instead of raising")


def test_stock_value():
    assert stock_value(shelf()) == 31620
    assert stock_value([]) == 0


def test_take_removes_units_from_one_item():
    items = shelf()
    assert take(items, "B-7", 3) == [
        Item(sku="D-2", name="plate", quantity=10, price_cents=2500),
        Item(sku="A-1", name="bolt", quantity=120, price_cents=15),
        Item(sku="C-3", name="bracket", quantity=0, price_cents=399),
        Item(sku="B-7", name="hinge", quantity=1, price_cents=1205),
    ]
    assert items == shelf()


def test_take_can_empty_an_item_which_stays_in_the_list():
    got = take(shelf(), "B-7", 4)
    assert len(got) == 4
    assert got[3] == Item(sku="B-7", name="hinge", quantity=0, price_cents=1205)
    assert take(shelf(), "C-3", 0) == shelf()


def test_take_reports_unknown_skus_and_missing_stock():
    assert error_of(shelf(), "Z-9", 1) == ("unknown_sku", "Z-9", None, None)
    assert error_of([], "A-1", 0) == ("unknown_sku", "A-1", None, None)
    assert error_of(shelf(), "B-7", 5) == ("insufficient", "B-7", 4, 5)
    assert error_of(shelf(), "C-3", 1) == ("insufficient", "C-3", 0, 1)


def test_low_stock_is_strictly_below_the_threshold_sorted():
    assert low_stock(shelf(), 10) == ["B-7", "C-3"]
    assert low_stock(shelf(), 0) == []
    assert low_stock(shelf(), 1) == ["C-3"]
    assert low_stock(shelf(), 1000) == ["A-1", "B-7", "C-3", "D-2"]


def test_describe():
    assert describe(StockError("unknown_sku", "Z-9")) == "unknown SKU Z-9"
    short = StockError("insufficient", "B-7", available=4, requested=5)
    assert describe(short) == "only 4 of B-7 left, 5 requested"


def test_format_cents():
    cases = [(0, "0.00"), (5, "0.05"), (99, "0.99"), (100, "1.00"), (1205, "12.05"),
             (123456, "1234.56"), (100000000, "1000000.00")]
    for cents, text in cases:
        assert format_cents(cents) == text


def test_report_lines():
    assert report_lines(shelf()) == [
        "D-2 plate x10 @ 25.00",
        "A-1 bolt x120 @ 0.15",
        "C-3 bracket x0 @ 3.99",
        "B-7 hinge x4 @ 12.05",
        "total 316.20",
    ]
    assert report_lines([]) == ["total 0.00"]


def test_taking_stock_lowers_the_value_by_what_was_taken():
    for q in range(20):
        if q <= 10:
            assert stock_value(take(shelf(), "D-2", q)) == 31620 - q * 2500
        else:
            assert error_of(shelf(), "D-2", q) == ("insufficient", "D-2", 10, q)


def test_formatted_cents_read_back_to_the_same_amount():
    rng = random.Random(10)
    cases = [0, 1, 99, 100, 9999999] + [rng.randrange(10000000) for _ in range(95)]
    for cents in cases:
        parts = format_cents(cents).split(".")
        assert len(parts) == 2
        assert parts[0] == str(cents // 100)
        assert len(parts[1]) == 2
        assert int(parts[0] + parts[1]) == cents
