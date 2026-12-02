import json
import os
import urllib.request

from solution import CrawlError, CrawlResult, Visited, crawl

BASE_URL = os.environ["BENCH_MOCK_URL"]


def stats_for(site):
    with urllib.request.urlopen(f"{BASE_URL}/__stats") as resp:
        stats = json.loads(resp.read())
    return stats.get(site, {"requests": 0, "max_in_flight": 0})


def error_of(site, start, max_parallel):
    try:
        value = crawl(BASE_URL, site, start, max_parallel)
    except CrawlError as e:
        return e
    raise AssertionError(f"crawl(..., {site!r}) returned {value!r} instead of raising")


def test_crawls_level_by_level_each_level_sorted_by_id():
    got = crawl(base_url=BASE_URL, site="tree", start="home", max_parallel=2)
    assert got == CrawlResult(
        pages=[
            Visited("home", "Home", 0),
            Visited("about", "About us", 1),
            Visited("blog", "Blog", 1),
            Visited("post-1", "First post", 2),
            Visited("post-2", "Second post", 2),
            Visited("team", "The team", 2),
        ],
        broken=["missing"],
    )
    stats = stats_for("tree")
    assert stats["requests"] == 7
    assert stats["max_in_flight"] <= 2


def test_a_single_page():
    got = crawl(base_url=BASE_URL, site="solo", start="only", max_parallel=3)
    assert got == CrawlResult(pages=[Visited("only", "Only page", 0)], broken=[])


def test_a_missing_start_page_is_broken_not_an_error():
    got = crawl(base_url=BASE_URL, site="ghost", start="nowhere", max_parallel=3)
    assert got == CrawlResult(pages=[], broken=["nowhere"])
    assert stats_for("ghost")["requests"] == 1


def test_a_wide_level_respects_max_parallel_and_fetches_each_page_once():
    got = crawl(base_url=BASE_URL, site="wide", start="hub", max_parallel=3)
    expected = [Visited("hub", "Hub", 0)] + [Visited(f"leaf-{i:02d}", f"Leaf {i:02d}", 1) for i in range(1, 13)]
    assert got == CrawlResult(pages=expected, broken=["gone"])
    stats = stats_for("wide")
    assert stats["requests"] == 14
    assert stats["max_in_flight"] <= 3


def test_a_cycle_ends_the_crawl():
    got = crawl(base_url=BASE_URL, site="deep", start="a", max_parallel=4)
    expected = [Visited("a", "A", 0), Visited("b", "B", 1), Visited("c", "C", 2), Visited("d", "D", 3)]
    assert got == CrawlResult(pages=expected, broken=[])
    assert stats_for("deep")["requests"] == 4


def test_duplicate_links_are_fetched_once():
    got = crawl(base_url=BASE_URL, site="dupes", start="x", max_parallel=1)
    assert got == CrawlResult(pages=[Visited("x", "X", 0), Visited("y", "Y", 1), Visited("z", "Z", 1)], broken=[])
    stats = stats_for("dupes")
    assert stats["requests"] == 3
    assert stats["max_in_flight"] == 1


def test_the_failing_page_with_the_smallest_id_is_reported():
    e = error_of("flaky", "home", 3)
    assert (e.kind, e.id, e.code) == ("status", "b", 500)


def test_a_malformed_page_is_bad_json():
    e = error_of("badjson", "home", 2)
    assert (e.kind, e.id) == ("bad_json", "home")
    e = error_of("badjson2", "home", 2)
    assert (e.kind, e.id) == ("bad_json", "next")
