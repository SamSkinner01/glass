import random

from solution import PivotRow, Row, dollars, pivot, to_csv


def sample():
    return [
        Row(date="2026-03-02", category="food", cents=1250),
        Row(date="2026-03-01", category="rent", cents=90000),
        Row(date="2026-03-02", category="fun", cents=2000),
        Row(date="2026-03-01", category="food", cents=830),
        Row(date="2026-03-02", category="food", cents=-250),
        Row(date="2026-02-28", category="travel", cents=15000),
    ]


def rows_from_seed(seed, count):
    rng = random.Random(seed)
    dates = ["2026-01-03", "2025-12-31", "2026-01-01", "2026-01-02"]
    cats = ["food", "rent", "fun", "Food", ""]
    return [Row(date=rng.choice(dates), category=rng.choice(cats), cents=rng.randrange(-50_000, 50_001)) for _ in range(count)]


def test_one_line_per_date_then_totals():
    assert pivot(sample(), categories=["food", "rent"]) == [
        PivotRow(label="2026-02-28", amounts=[0, 0, 15000], total=15000),
        PivotRow(label="2026-03-01", amounts=[830, 90000, 0], total=90830),
        PivotRow(label="2026-03-02", amounts=[1000, 0, 2000], total=3000),
        PivotRow(label="TOTAL", amounts=[1830, 90000, 17000], total=108830),
    ]


def test_with_no_categories_everything_is_other():
    assert pivot(sample(), categories=[]) == [
        PivotRow(label="2026-02-28", amounts=[15000], total=15000),
        PivotRow(label="2026-03-01", amounts=[90830], total=90830),
        PivotRow(label="2026-03-02", amounts=[3000], total=3000),
        PivotRow(label="TOTAL", amounts=[108830], total=108830),
    ]


def test_empty_input_still_has_a_total_line():
    assert pivot([], categories=["a", "b"]) == [PivotRow(label="TOTAL", amounts=[0, 0, 0], total=0)]


def test_category_names_match_exactly():
    rows = [Row(date="2026-01-01", category="Food", cents=5)]
    assert pivot(rows, categories=["food"]) == [
        PivotRow(label="2026-01-01", amounts=[0, 5], total=5),
        PivotRow(label="TOTAL", amounts=[0, 5], total=5),
    ]


def test_dollars():
    assert dollars(0) == "0.00"
    assert dollars(5) == "0.05"
    assert dollars(-5) == "-0.05"
    assert dollars(99) == "0.99"
    assert dollars(1234) == "12.34"
    assert dollars(-100) == "-1.00"
    assert dollars(100000) == "1000.00"
    assert dollars(-1234567) == "-12345.67"


def test_csv_output():
    categories = ["food", "rent"]
    expected = [
        "date,food,rent,other,total",
        "2026-02-28,0.00,0.00,150.00,150.00",
        "2026-03-01,8.30,900.00,0.00,908.30",
        "2026-03-02,10.00,0.00,20.00,30.00",
        "TOTAL,18.30,900.00,170.00,1088.30",
    ]
    assert to_csv(pivot(sample(), categories=categories), categories=categories) == "\n".join(expected)
    assert to_csv(pivot([], categories=[]), categories=[]) == "date,other,total\nTOTAL,0.00,0.00"


def test_lines_add_up():
    rng = random.Random(30)
    for seed, count in [(0, 0), (1, 1), (999_999, 39)] + [(rng.randrange(1_000_000), rng.randrange(40)) for _ in range(97)]:
        rows = rows_from_seed(seed, count)
        table = pivot(rows, categories=["rent", "food"])
        last, dates = table[-1], table[:-1]
        assert last.label == "TOTAL"
        assert last.total == sum(r.cents for r in rows)
        assert [p.label for p in dates] == sorted({r.date for r in rows})
        for row in table:
            assert len(row.amounts) == 3
            assert row.total == sum(row.amounts)
        for i in range(3):
            assert last.amounts[i] == sum(p.amounts[i] for p in dates)
        assert last.amounts[0] == sum(r.cents for r in rows if r.category == "rent")
