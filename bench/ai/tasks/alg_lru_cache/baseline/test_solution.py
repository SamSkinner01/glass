import random

from solution import LruCache


def test_evicts_the_least_recently_used_key():
    cache = LruCache(2)
    cache.put("a", value=1)
    cache.put("b", value=2)
    assert cache.keys() == ["b", "a"]
    assert cache.get("a") == 1
    assert cache.keys() == ["a", "b"]
    cache.put("c", value=3)
    assert cache.keys() == ["c", "a"]
    assert cache.peek("b") is None
    assert cache.len() == 2


def test_put_on_an_existing_key_updates_it_and_makes_it_most_recent():
    cache = LruCache(2)
    cache.put("a", value=1)
    cache.put("c", value=3)
    cache.put("a", value=10)
    assert cache.keys() == ["a", "c"]
    assert cache.peek("a") == 10
    assert cache.len() == 2
    cache.put("d", value=4)
    assert cache.keys() == ["d", "a"]


def test_peek_and_misses_dont_change_the_order():
    cache = LruCache(3)
    cache.put("a", value=1)
    cache.put("b", value=2)
    cache.put("c", value=3)
    assert cache.peek("a") == 1
    assert cache.get("zzz") is None
    assert cache.keys() == ["c", "b", "a"]
    cache.put("d", value=4)
    assert cache.keys() == ["d", "c", "b"]
    assert cache.peek("a") is None


def test_capacity_one():
    cache = LruCache(1)
    cache.put("x", value=1)
    cache.put("y", value=2)
    assert cache.get("x") is None
    assert cache.get("y") == 2
    assert cache.keys() == ["y"]


def test_a_new_cache_is_empty():
    cache = LruCache(5)
    assert cache.len() == 0
    assert cache.keys() == []
    assert cache.peek("a") is None


def test_behaves_like_a_simple_model():
    rng = random.Random(80)
    for case in range(100):
        capacity = [1, 4][case] if case < 2 else rng.randrange(1, 5)
        ops = [(rng.randrange(-10, 10), rng.random() < 0.5, rng.randrange(-1000, 1000)) for _ in range(rng.randrange(case + 1))]
        cache = LruCache(capacity)
        model = []  # (key, value), most recent first
        for k, is_put, value in ops:
            key = f"k{k % 7}"
            if is_put:
                cache.put(key, value=value)
                model = ([(key, value)] + [e for e in model if e[0] != key])[:capacity]
                assert cache.peek(key) == value
            else:
                hit = next((e for e in model if e[0] == key), None)
                assert cache.get(key) == (hit[1] if hit else None)
                if hit:
                    model = [hit] + [e for e in model if e[0] != key]
            assert cache.len() <= capacity
            assert cache.len() == len(model)
            assert cache.keys() == [e[0] for e in model]
