import json
import os
import urllib.request

from solution import FetchError, Item, fetch_all

BASE_URL = os.environ["BENCH_MOCK_URL"]


def stats_for(group):
    with urllib.request.urlopen(f"{BASE_URL}/__stats") as resp:
        stats = json.loads(resp.read())
    return stats.get(group, {"requests": 0, "max_in_flight": 0})


def item(id):
    return Item(id=id, name=f"item-{id}", price_cents=id * 100 + 99)


def test_results_keep_the_order_of_the_ids():
    ids = [3, 1, 6, 2, 5, 4]
    got = fetch_all(base_url=BASE_URL, ids=ids, max_parallel=3)
    assert got == [item(i) for i in ids]
    stats = stats_for("order")
    assert stats["requests"] == 6
    assert stats["max_in_flight"] <= 3


def test_max_parallel_1_runs_one_request_at_a_time():
    ids = [14, 12, 11, 13]
    got = fetch_all(base_url=BASE_URL, ids=ids, max_parallel=1)
    assert got == [item(i) for i in ids]
    stats = stats_for("one-at-a-time")
    assert stats["requests"] == 4
    assert stats["max_in_flight"] == 1


def test_the_limit_holds_for_many_ids():
    ids = list(range(31, 43))
    got = fetch_all(base_url=BASE_URL, ids=ids, max_parallel=4)
    assert got == [item(i) for i in ids]
    stats = stats_for("wide")
    assert stats["requests"] == 12
    assert stats["max_in_flight"] <= 4


def test_a_limit_above_the_number_of_ids():
    got = fetch_all(base_url=BASE_URL, ids=[52, 51], max_parallel=10)
    assert got == [item(52), item(51)]
    assert stats_for("few")["requests"] == 2


def test_no_ids_no_requests():
    assert fetch_all(base_url=BASE_URL, ids=[], max_parallel=2) == []


def test_each_id_fails_on_its_own():
    got = fetch_all(base_url=BASE_URL, ids=[21, 22, 23, 24, 25], max_parallel=2)
    assert len(got) == 5
    assert got[:4] == [item(21), FetchError("not_found", 22), FetchError("status", 23, code=500), item(24)]
    assert isinstance(got[4], FetchError) and (got[4].kind, got[4].id) == ("bad_json", 25)
    assert stats_for("errors")["requests"] == 5
