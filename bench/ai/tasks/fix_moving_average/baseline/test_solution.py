import random

from stats import median, moving_average, percent_change


def close(got, want):
    return abs(got - want) <= 1e-9 * (1.0 + abs(want))


def all_close(got, want):
    return len(got) == len(want) and all(close(g, w) for g, w in zip(got, want))


def is_about(got, want):
    return got is not None and close(got, want)


def sample(n, seed):
    """`n` values between -50 and 50 that depend on `seed`, in no particular order."""
    return [(i * 37 + seed * 11) % 101 - 50 for i in range(n)]


def test_moving_average_the_reported_example():
    assert all_close(moving_average([1, 2, 3, 4], 2), [1.5, 2.5, 3.5])


def test_moving_average_short_lists_and_edge_windows():
    assert moving_average([], 1) == []
    assert moving_average([1, 2], 3) == []
    assert all_close(moving_average([1, 2], 2), [1.5])
    assert all_close(moving_average([2, 4, 9], 3), [5.0])
    assert all_close(moving_average([3, -1, 7], 1), [3.0, -1.0, 7.0])


def test_moving_average_means_are_not_rounded():
    assert all_close(moving_average([-1, -2, 4], 2), [-1.5, 1.0])
    assert all_close(moving_average([1, 1, 2, 2], 3), [4.0 / 3.0, 5.0 / 3.0])


def test_median_the_reported_example():
    assert is_about(median([5, 1, 3]), 3.0)


def test_median_odd_and_even_counts():
    assert median([]) is None
    assert is_about(median([7]), 7.0)
    assert is_about(median([10, -5]), 2.5)
    assert is_about(median([4, 1, 3, 2]), 2.5)
    assert is_about(median([2, 2, 1, 9, 2]), 2.0)
    assert is_about(median([9, 8, 7, 1, 2, 3]), 5.0)


def test_percent_change():
    assert is_about(percent_change(200, 250), 25.0)
    assert is_about(percent_change(200, 150), -25.0)
    assert is_about(percent_change(3, 4), 100.0 / 3.0)
    assert is_about(percent_change(-50, -25), -50.0)
    assert percent_change(0, 5) is None


def test_moving_average_matches_the_window_sums():
    rng = random.Random(8)
    cases = [(0, 1, 0), (1, 1, 0), (5, 9, 3), (29, 9, 999)]
    cases += [(rng.randrange(30), rng.randrange(1, 10), rng.randrange(1000)) for _ in range(96)]
    for n, w, seed in cases:
        values = sample(n, seed)
        got = moving_average(values, w)
        assert len(got) == max(0, n - w + 1)
        for i, mean in enumerate(got):
            assert close(mean, sum(values[i:i + w]) / w)


def test_median_does_not_depend_on_the_order():
    rng = random.Random(9)
    cases = [(1, 0), (2, 0), (29, 999)] + [(rng.randrange(1, 30), rng.randrange(1000)) for _ in range(97)]
    for n, seed in cases:
        values = sample(n, seed)
        m = median(values)
        assert m is not None
        assert is_about(median(sorted(values)), m)
        assert is_about(median(list(reversed(values))), m)
        assert min(values) <= m <= max(values)
