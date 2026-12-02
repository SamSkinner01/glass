import os
import random
import tempfile

from solution import CategoryTotal, ReportError, category_totals

HEADER = "date,category,amount_cents"


def totals_of(text):
    with tempfile.TemporaryDirectory() as d:
        path = os.path.join(d, "expenses.csv")
        with open(path, "w", encoding="utf-8", newline="") as f:
            f.write(text)
        return category_totals(path)


def error_of(text):
    try:
        value = totals_of(text)
    except ReportError as e:
        return (e.kind, e.line)
    raise AssertionError(f"category_totals returned {value!r} instead of raising")


def test_totals_in_first_seen_order():
    text = "\n".join([
        HEADER,
        "2026-01-03,food,1250",
        "2026-01-03,rent,90000",
        "2026-01-04,food,-250",
        "2026-01-05,books,1999",
        "2026-01-07,food,800",
    ]) + "\n"
    assert totals_of(text) == [
        CategoryTotal(category="food", total_cents=1800, rows=3),
        CategoryTotal(category="rent", total_cents=90000, rows=1),
        CategoryTotal(category="books", total_cents=1999, rows=1),
    ]


def test_crlf_blank_lines_and_no_final_newline():
    text = "\r\n".join([HEADER, "2026-02-01,fuel,4000", "", "   ", "2026-02-02,fuel,+500", "2026-02-03,tolls,350"])
    assert totals_of(text) == [
        CategoryTotal(category="fuel", total_cents=4500, rows=2),
        CategoryTotal(category="tolls", total_cents=350, rows=1),
    ]


def test_header_only():
    assert totals_of(HEADER) == []
    assert totals_of(HEADER + "\n\n\n") == []


def test_categories_are_case_sensitive():
    text = HEADER + "\n2026-03-01,Food,100\n2026-03-01,food,200\n2026-03-02,Food,300\n"
    assert totals_of(text) == [
        CategoryTotal(category="Food", total_cents=400, rows=2),
        CategoryTotal(category="food", total_cents=200, rows=1),
    ]


def test_missing_file():
    with tempfile.TemporaryDirectory() as d:
        path = os.path.join(d, "nope.csv")
        try:
            category_totals(path)
        except ReportError as e:
            assert (e.kind, e.path) == ("missing", path)
            return
    raise AssertionError("category_totals of a missing file didn't raise")


def test_bad_header():
    assert error_of("") == ("bad_header", None)
    assert error_of("date,category,amount\n2026-01-01,food,1\n") == ("bad_header", None)
    assert error_of("Date,Category,Amount_cents\n") == ("bad_header", None)
    assert error_of("\n" + HEADER + "\n") == ("bad_header", None)


def test_bad_rows_report_the_file_line():
    assert error_of(HEADER + "\n2026-01-01,food,100\n\n2026-01-02,food\n") == ("bad_row", 4)
    assert error_of(HEADER + "\n2026-01-02,food,1,2\n") == ("bad_row", 2)
    assert error_of(HEADER + "\n2026-01-02,food,12.50\n") == ("bad_row", 2)
    assert error_of(HEADER + "\n2026-01-02,food,abc\n") == ("bad_row", 2)
    assert error_of(HEADER + "\n2026-01-02,food,\n") == ("bad_row", 2)
    assert error_of(HEADER + "\n2026-01-02,food, 100\n") == ("bad_row", 2)
    assert error_of(HEADER + "\n2026-01-02,food,-\n") == ("bad_row", 2)


def test_the_first_bad_row_wins():
    text = HEADER + "\n2026-01-01,a,1\n2026-01-02,b,x\n2026-01-03,c\n"
    assert error_of(text) == ("bad_row", 3)


def test_totals_add_up():
    rng = random.Random(4)
    cases = [(0, 0, 0), (-100000, 99999, -1)]
    cases += [tuple(rng.randrange(-100000, 100000) for _ in range(3)) for _ in range(98)]
    for a, b, c in cases:
        text = f"{HEADER}\n2026-01-01,x,{a}\n2026-01-02,y,{b}\n2026-01-03,x,{c}\n"
        assert totals_of(text) == [
            CategoryTotal(category="x", total_cents=a + c, rows=2),
            CategoryTotal(category="y", total_cents=b, rows=1),
        ]
