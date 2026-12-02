import random

from solution import RegionTotal, Sale, totals_by_region


def sales_from_seed(seed, count):
    rng = random.Random(seed)
    regions = ["north", "south", "east", "west", ""]
    return [
        Sale(region=rng.choice(regions), product=f"p{rng.randrange(3)}", cents=rng.randrange(-1000, 1001))
        for _ in range(count)
    ]


def test_groups_sums_and_sorts():
    sales = [
        Sale(region="north", product="tea", cents=1250),
        Sale(region="south", product="coffee", cents=800),
        Sale(region="north", product="cake", cents=300),
        Sale(region="east", product="tea", cents=1550),
        Sale(region="south", product="tea", cents=-200),
        Sale(region="west", product="cake", cents=1550),
    ]
    assert totals_by_region(sales) == [
        RegionTotal(region="east", total_cents=1550, sales=1),
        RegionTotal(region="north", total_cents=1550, sales=2),
        RegionTotal(region="west", total_cents=1550, sales=1),
        RegionTotal(region="south", total_cents=600, sales=2),
    ]


def test_refunds_count_and_totals_can_be_zero_or_negative():
    sales = [
        Sale(region="b", product="x", cents=100),
        Sale(region="central", product="x", cents=-500),
        Sale(region="b", product="y", cents=-100),
        Sale(region="a", product="z", cents=0),
    ]
    assert totals_by_region(sales) == [
        RegionTotal(region="a", total_cents=0, sales=1),
        RegionTotal(region="b", total_cents=0, sales=2),
        RegionTotal(region="central", total_cents=-500, sales=1),
    ]


def test_empty_input_and_the_empty_region():
    assert totals_by_region([]) == []
    assert totals_by_region([Sale(region="", product="", cents=7)]) == [RegionTotal(region="", total_cents=7, sales=1)]


def test_totals_add_up_and_come_out_sorted():
    rng = random.Random(10)
    cases = [(0, 0), (1, 1), (999_999, 59)] + [(rng.randrange(1_000_000), rng.randrange(60)) for _ in range(97)]
    for seed, count in cases:
        sales = sales_from_seed(seed, count)
        got = totals_by_region(sales)
        assert sum(t.total_cents for t in got) == sum(s.cents for s in sales)
        assert sum(t.sales for t in got) == len(sales)
        assert got == sorted(got, key=lambda t: (-t.total_cents, t.region))
        assert len({t.region for t in got}) == len(got)
