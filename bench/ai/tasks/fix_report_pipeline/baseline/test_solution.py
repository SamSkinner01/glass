import random
import textwrap

from clean import Cleaned, Columns, Sale, clean, find_columns, parse_amount, parse_units, valid_date
from csv_reader import CsvError, Record, parse_csv, parse_line
from filters import SortBy, only_regions, sort_by, sort_groups
from main import Options, build_report, parse_args
from pages import page_count, paginate
from regions import display_region, region_key
from report import render
from stats import Group, average_cents, overall, summarize


def block(text):
    return textwrap.dedent(text).strip("\n")


def sale(line, region, units=1, cents=100):
    return Sale(line=line, date="2026-03-01", region=region, units=units, cents=cents)


def group(region, orders, total, average):
    return Group(region=region, orders=orders, units=orders, total_cents=total, average_cents=average)


def options(page_size):
    return Options(page_size=page_size, sort=SortBy.TOTAL, only=[])


def line_error(line):
    try:
        value = parse_line(line)
    except ValueError as e:
        return str(e)
    raise AssertionError(f"parse_line({line!r}) returned {value!r} instead of raising")


def csv_error(text):
    try:
        value = parse_csv(text)
    except CsvError as e:
        return (e.line, e.reason)
    raise AssertionError(f"parse_csv({text!r}) returned {value!r} instead of raising")


def error_of(fn, *args):
    try:
        value = fn(*args)
    except ValueError as e:
        return str(e)
    raise AssertionError(f"{fn.__name__}{args!r} returned {value!r} instead of raising")


def sales_csv():
    return block("""
        date,region,product,units,amount
        2026-03-01,North,"Widget, large",3,"$1,200.00"
        2026-03-01,south,Gadget,1,19.99
        2026-03-02, North  East ,"Cable ""USB-C"" 2m",10,45.5
        2026-03-02,north east,Monitor 27" 4K,1,329.99
        2026-03-03,West,Desk,1,0
        2026-03-03,West,Chair,2,149.00
        2026-03-04,NORTH,Lamp,1,10.01
        2026-03-04,East,Gadget,,19.99
        bad,East,Gadget,1,19.99

        2026-03-05,South,Widget,4,40.00
        2026-03-06,Central and Northern Isles,Widget,1,5.00
    """)


def mixed_sales():
    return [
        sale(2, "North", units=3, cents=120000),
        sale(3, "south", units=1, cents=1999),
        sale(4, "North  East", units=10, cents=4550),
        sale(5, "north east", units=1, cents=32999),
        sale(7, "NORTH", units=1, cents=1001),
        sale(8, "South", units=4, cents=4000),
    ]


def test_quoted_fields():
    assert parse_line('a,"b,c",d') == ["a", "b,c", "d"]
    assert parse_line('"say ""hi""",x') == ['say "hi"', "x"]
    assert parse_line('"",""""') == ["", '"']
    assert parse_line('"x, y"') == ["x, y"]
    assert parse_line("a,,") == ["a", "", ""]
    assert parse_line(" a , b ") == [" a ", " b "]
    assert parse_line("") == [""]


def test_a_quote_inside_an_unquoted_field_is_an_ordinary_character():
    assert parse_line('Monitor 27" 4K,1') == ['Monitor 27" 4K', "1"]
    assert parse_line('27" x 18",2') == ['27" x 18"', "2"]
    assert parse_line('a"b"c') == ['a"b"c']
    assert parse_line('x,5"') == ["x", '5"']


def test_malformed_lines():
    assert line_error('"abc') == "unclosed quote"
    assert line_error('a,"b,c') == "unclosed quote"
    assert line_error('"a""') == "unclosed quote"
    assert line_error('"ab"c,d') == "text after closing quote"
    assert line_error('"ab" ,d') == "text after closing quote"


def test_parse_csv_numbers_every_line_and_skips_blank_ones():
    records = [
        Record(line=1, fields=["h1", "h2"]),
        Record(line=4, fields=["a", "b"]),
        Record(line=5, fields=["c", "d"]),
    ]
    assert parse_csv('h1,h2\n\n  \na,"b"\nc,d') == records
    assert parse_csv("a,b\r\nc,d\r\n") == [Record(line=1, fields=["a", "b"]), Record(line=2, fields=["c", "d"])]
    assert csv_error('h\n\n"x\nok') == (3, "unclosed quote")
    assert parse_csv("") == []


def test_find_columns():
    header = ["Date", " REGION ", "product", "Units", "amount"]
    assert find_columns(header) == Columns(date=0, region=1, units=3, amount=4, fields=5)
    shuffled = ["amount", "units", "region", "date", "region"]
    assert find_columns(shuffled) == Columns(date=3, region=2, units=1, amount=0, fields=5)
    assert error_of(find_columns, ["date", "units"]) == "missing column `region`"
    assert error_of(find_columns, ["region", "date", "units"]) == "missing column `amount`"
    assert error_of(find_columns, []) == "missing column `date`"


def test_dates_units_and_amounts():
    assert valid_date("2026-03-01")
    assert valid_date("2026-02-31")
    for bad in ["2026-13-01", "2026-03-00", "2026-03-32", "2026-3-01", "20260301", "2026-03-01x", ""]:
        assert not valid_date(bad)
    assert parse_units("1") == 1
    assert parse_units("007") == 7
    assert parse_units("100000") == 100000
    for bad in ["0", "100001", "", "+3", "2.0", "-1", "1 000"]:
        assert parse_units(bad) is None
    assert parse_amount("19.99") == 1999
    assert parse_amount("$1,200.00") == 120000
    assert parse_amount("45.5") == 4550
    assert parse_amount("7") == 700
    assert parse_amount("$0.01") == 1
    assert parse_amount("1,2,3") == 12300
    assert parse_amount("999999999.99") == 99999999999
    for bad in ["0", "0.00", "-5", "1.234", "12.", ".5", "$", "", "1000000000", "1.2.3", "$-1"]:
        assert parse_amount(bad) is None


def test_invalid_rows_are_skipped():
    columns = Columns(date=0, region=1, units=2, amount=3, fields=4)
    rows = [
        Record(line=2, fields=["2026-03-01", " North ", "3", "$1,200.00"]),
        Record(line=3, fields=["2026-03-01", "North", "3"]),
        Record(line=4, fields=["2026-03-32", "North", "3", "1.00"]),
        Record(line=5, fields=["2026-03-01", "  ", "3", "1.00"]),
        Record(line=6, fields=["2026-03-01", "West", "0", "1.00"]),
        Record(line=7, fields=["2026-03-01", "West", "1", "0.00"]),
        Record(line=9, fields=[" 2026-03-02 ", "north  EAST", " 10 ", " 45.5 "]),
    ]
    expected = Cleaned(
        sales=[
            Sale(line=2, date="2026-03-01", region="North", units=3, cents=120000),
            Sale(line=9, date="2026-03-02", region="north  EAST", units=10, cents=4550),
        ],
        skipped=[3, 4, 5, 6, 7],
    )
    assert clean(rows, columns) == expected


def test_region_keys():
    assert region_key(" North   EAST ") == "north east"
    assert region_key("west") == "west"
    assert region_key("\tSouth\tWest") == "south west"
    assert display_region("north east") == "North East"
    assert display_region("west") == "West"


def test_only_regions_compares_region_keys():
    sales = [
        sale(1, "North  East"),
        sale(2, "north east"),
        sale(3, "West"),
        sale(4, "NORTH EAST"),
        sale(5, "North"),
    ]

    def lines(kept):
        return [s.line for s in kept]

    assert lines(only_regions(sales, ["north east"])) == [1, 2, 4]
    assert lines(only_regions(sales, ["North   East", "west"])) == [1, 2, 3, 4]
    assert lines(only_regions(sales, [" WEST "])) == [3]
    assert only_regions(sales, ["south"]) == []
    assert only_regions(sales, []) == sales


def test_averages_round_half_up():
    assert average_cents(total=2001, count=2) == 1001
    assert average_cents(total=1999, count=2) == 1000
    assert average_cents(total=1000, count=3) == 333
    assert average_cents(total=2000, count=3) == 667
    assert average_cents(total=10, count=4) == 3
    assert average_cents(total=9, count=4) == 2
    assert average_cents(total=7, count=4) == 2
    assert average_cents(total=0, count=5) == 0
    assert average_cents(total=0, count=0) == 0
    assert average_cents(total=123, count=0) == 0


def test_summarize_groups_by_region_key():
    expected = [
        Group(region="North", orders=2, units=4, total_cents=121001, average_cents=60501),
        Group(region="South", orders=2, units=5, total_cents=5999, average_cents=3000),
        Group(region="North East", orders=2, units=11, total_cents=37549, average_cents=18775),
    ]
    assert summarize(mixed_sales()) == expected
    assert summarize([]) == []


def test_overall():
    assert overall(mixed_sales()) == Group(
        region="All regions", orders=6, units=20, total_cents=164549, average_cents=27425)
    assert overall([]) == Group(region="All regions", orders=0, units=0, total_cents=0, average_cents=0)


def test_sort_groups():
    north = group("North", orders=2, total=5000, average=2500)
    east = group("East", orders=3, total=5000, average=1667)
    west = group("West", orders=1, total=9000, average=9000)
    central = group("Central", orders=3, total=100, average=33)
    groups = [north, east, west, central]
    assert sort_groups(groups, SortBy.TOTAL) == [west, east, north, central]
    assert sort_groups(groups, SortBy.ORDERS) == [central, east, north, west]
    assert sort_groups(groups, SortBy.AVERAGE) == [west, north, east, central]
    assert sort_groups(groups, SortBy.REGION) == [central, east, north, west]
    assert sort_by("orders") == SortBy.ORDERS
    assert sort_by("Orders") is None


def test_page_counts():
    assert page_count(items=0, size=5) == 1
    assert page_count(items=1, size=5) == 1
    assert page_count(items=5, size=5) == 1
    assert page_count(items=6, size=5) == 2
    assert page_count(items=10, size=5) == 2
    assert page_count(items=11, size=5) == 3
    assert page_count(items=3, size=1) == 3
    assert page_count(items=100, size=100) == 1


def test_paginate():
    assert paginate([1, 2, 3, 4, 5, 6, 7], 3) == [[1, 2, 3], [4, 5, 6], [7]]
    assert paginate([1, 2, 3, 4], 2) == [[1, 2], [3, 4]]
    assert paginate([], 4) == [[]]


def test_render_a_single_page():
    groups = [
        Group(region="North", orders=2, units=4, total_cents=121001, average_cents=60501),
        Group(region="South West Coast", orders=10, units=120, total_cents=9999999, average_cents=1000000),
        Group(region="Central And Northern", orders=1, units=1, total_cents=500, average_cents=500),
    ]
    all_regions = Group(region="All regions", orders=13, units=125, total_cents=10121500, average_cents=778577)
    expected = block("""
        Sales by region                            page 1 of 1
        Region           Orders  Units        Total    Average
        ---------------- ------ ------ ------------ ----------
        North                 2      4     1,210.01     605.01
        South West Coast     10    120    99,999.99  10,000.00
        Central And Nor~      1      1         5.00       5.00
        ---------------- ------ ------ ------------ ----------
        All regions          13    125   101,215.00   7,785.77
        Skipped lines: 3, 9
    """)
    assert render(groups, all_regions, 5, [3, 9]) == expected


def test_render_pages_that_divide_evenly():
    groups = [
        group("Adams", orders=1, total=4000, average=4000),
        group("Baker", orders=1, total=3000, average=3000),
        group("Clark", orders=1, total=2000, average=2000),
        group("Davis", orders=1, total=1000, average=1000),
    ]
    all_regions = group("All regions", orders=4, total=10000, average=2500)
    expected = block("""
        Sales by region                            page 1 of 2
        Region           Orders  Units        Total    Average
        ---------------- ------ ------ ------------ ----------
        Adams                 1      1        40.00      40.00
        Baker                 1      1        30.00      30.00

        Sales by region                            page 2 of 2
        Region           Orders  Units        Total    Average
        ---------------- ------ ------ ------------ ----------
        Clark                 1      1        20.00      20.00
        Davis                 1      1        10.00      10.00
        ---------------- ------ ------ ------------ ----------
        All regions           4      4       100.00      25.00
    """)
    assert render(groups, all_regions, 2, []) == expected


def test_build_report_end_to_end():
    expected = block("""
        Sales by region                            page 1 of 2
        Region           Orders  Units        Total    Average
        ---------------- ------ ------ ------------ ----------
        North                 2      4     1,210.01     605.01
        North East            2     11       375.49     187.75
        West                  1      2       149.00     149.00

        Sales by region                            page 2 of 2
        Region           Orders  Units        Total    Average
        ---------------- ------ ------ ------------ ----------
        South                 2      5        59.99      30.00
        Central And Nor~      1      1         5.00       5.00
        ---------------- ------ ------ ------------ ----------
        All regions           8     23     1,799.49     224.94
        Skipped lines: 6, 9, 10
    """)
    assert build_report(sales_csv(), options(3)) == expected


def test_build_report_keeps_only_the_wanted_regions():
    wanted = Options(page_size=5, sort=SortBy.ORDERS, only=["north   east", " West "])
    expected = block("""
        Sales by region                            page 1 of 1
        Region           Orders  Units        Total    Average
        ---------------- ------ ------ ------------ ----------
        North East            2     11       375.49     187.75
        West                  1      2       149.00     149.00
        ---------------- ------ ------ ------------ ----------
        All regions           3     13       524.49     174.83
        Skipped lines: 6, 9, 10
    """)
    assert build_report(sales_csv(), wanted) == expected


def test_build_report_errors_and_empty_input():
    unclosed = 'date,region,units,amount\n2026-01-01,"North,1,5.00\n'
    assert error_of(build_report, unclosed, options(5)) == "line 2: unclosed quote"
    assert error_of(build_report, "\n  \n", options(5)) == "no header row"
    assert error_of(build_report, "date,region,units\n", options(5)) == "missing column `amount`"
    empty = block("""
        Sales by region                            page 1 of 1
        Region           Orders  Units        Total    Average
        ---------------- ------ ------ ------------ ----------
        ---------------- ------ ------ ------------ ----------
        All regions           0      0         0.00       0.00
    """)
    assert build_report("date,region,units,amount\n", options(5)) == empty


def test_parse_args():
    assert parse_args([]) == Options(page_size=5, sort=SortBy.TOTAL, only=[])
    args = ["--page-size", "3", "--sort", "region", "--only", "North", "--only", "west"]
    assert parse_args(args) == Options(page_size=3, sort=SortBy.REGION, only=["North", "west"])
    size = "`--page-size` needs a whole number from 1 to 100"
    for bad in [["--page-size", "0"], ["--page-size", "101"], ["--page-size", "x"], ["--page-size"]]:
        assert error_of(parse_args, bad) == size
    sort = "`--sort` must be total, orders, average or region"
    assert error_of(parse_args, ["--sort", "name"]) == sort
    assert error_of(parse_args, ["--sort"]) == sort
    assert error_of(parse_args, ["--only"]) == "`--only` needs a region"
    assert error_of(parse_args, ["-v"]) == "unknown option `-v`"


def test_pages_hold_every_item_once():
    rng = random.Random(5)
    cases = [(0, 1), (0, 29), (299, 1), (299, 29), (1, 1), (5, 5), (10, 5), (60, 30)]
    cases += [(rng.randrange(0, 300), rng.randrange(1, 30)) for _ in range(92)]
    for n, size in cases:
        items = list(range(n))
        pages = paginate(items, size)
        assert len(pages) == page_count(n, size)
        assert [x for p in pages for x in p] == items
        assert all(len(p) <= size for p in pages)
        assert n == 0 or all(p for p in pages)
        assert n == 0 or len(pages) * size < n + size


def test_averages_are_the_nearest_cent():
    rng = random.Random(9)
    cases = [(0, 1), (0, 9999), (99999999, 1), (99999999, 9999), (1, 2), (3, 2), (5, 10)]
    cases += [(rng.randrange(0, 100000000), rng.randrange(1, 10000)) for _ in range(93)]
    for total, count in cases:
        average = average_cents(total=total, count=count)
        assert 2 * total >= (2 * average - 1) * count
        assert 2 * total < (2 * average + 1) * count
