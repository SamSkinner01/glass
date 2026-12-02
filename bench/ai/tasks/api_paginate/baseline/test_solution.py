import os

from solution import CatalogError, CatalogSummary, summarize_catalog

BASE_URL = os.environ["BENCH_MOCK_URL"]


def error_of(catalog):
    try:
        value = summarize_catalog(BASE_URL, catalog)
    except CatalogError as e:
        return e
    raise AssertionError(f"summarize_catalog(..., {catalog!r}) returned {value!r} instead of raising")


def test_reads_every_page_and_keeps_in_stock_priced_items():
    got = summarize_catalog(base_url=BASE_URL, catalog="home")
    assert got == CatalogSummary(count=3, total_cents=15798, skus=["LMP-1", "MUG-3", "RUG-7"], on_sale=2)


def test_a_missing_next_page_ends_the_catalog():
    got = summarize_catalog(base_url=BASE_URL, catalog="single")
    assert got == CatalogSummary(count=1, total_cents=500, skus=["ONE"], on_sale=1)


def test_an_empty_catalog():
    got = summarize_catalog(base_url=BASE_URL, catalog="empty")
    assert got == CatalogSummary(count=0, total_cents=0, skus=[], on_sale=0)


def test_next_page_may_skip_pages():
    got = summarize_catalog(base_url=BASE_URL, catalog="sparse")
    assert got == CatalogSummary(count=2, total_cents=1000, skus=["S-1", "S-3"], on_sale=0)


def test_page_50_is_the_last_page_allowed():
    got = summarize_catalog(base_url=BASE_URL, catalog="upto50")
    assert got == CatalogSummary(count=2, total_cents=350, skus=["U-1", "U-50"], on_sale=1)
    e = error_of("endless")
    assert (e.kind, e.page) == ("bad_paging", 1)


def test_next_page_must_increase():
    e = error_of("loop")
    assert (e.kind, e.page) == ("bad_paging", 2)
    e = error_of("stuck")
    assert (e.kind, e.page) == ("bad_paging", 1)


def test_http_errors_name_the_page():
    e = error_of("broken")
    assert (e.kind, e.code, e.page) == ("status", 503, 2)
    e = error_of("no-such-catalog")
    assert (e.kind, e.code, e.page) == ("status", 404, 1)


def test_malformed_pages_are_bad_json_for_that_page():
    e = error_of("garbled")
    assert (e.kind, e.page) == ("bad_json", 2)
    e = error_of("misshapen")
    assert (e.kind, e.page) == ("bad_json", 1)
