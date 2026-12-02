import random

from solution import Interval, merge


def iv(start, end):
    return Interval(start=start, end=end)


def covers(intervals, x):
    return any(i.start <= x <= i.end for i in intervals)


def intervals_from_seed(seed, count):
    rng = random.Random(seed)
    out = []
    for _ in range(count):
        start = rng.randrange(-50, 51)
        out.append(iv(start, start + rng.randrange(11)))
    return out


def is_minimal_and_sorted(intervals):
    return all(intervals[i].start > intervals[i - 1].end + 1 for i in range(1, len(intervals)))


def test_overlapping_intervals_merge():
    got = merge([iv(8, 10), iv(1, 3), iv(2, 6), iv(15, 18)])
    assert got == [iv(1, 6), iv(8, 10), iv(15, 18)]


def test_shared_and_adjacent_endpoints_merge_gaps_dont():
    assert merge([iv(1, 3), iv(3, 5)]) == [iv(1, 5)]
    assert merge([iv(1, 2), iv(3, 4)]) == [iv(1, 4)]
    assert merge([iv(1, 2), iv(4, 5)]) == [iv(1, 2), iv(4, 5)]


def test_containment_negatives_and_single_points():
    assert merge([iv(5, 5), iv(1, 10), iv(-3, -1)]) == [iv(-3, -1), iv(1, 10)]
    got = merge([iv(-5, -3), iv(-10, -6), iv(7, 7), iv(6, 6), iv(9, 9)])
    assert got == [iv(-10, -3), iv(6, 7), iv(9, 9)]


def test_empty_and_single_inputs():
    assert merge([]) == []
    assert merge([iv(0, 0)]) == [iv(0, 0)]


def test_large_values():
    got = merge([iv(999_999_999, 1_000_000_000), iv(-1_000_000_000, 999_999_998)])
    assert got == [iv(-1_000_000_000, 1_000_000_000)]


def test_same_points_minimal_sorted():
    rng = random.Random(50)
    for seed, count in [(0, 0), (1, 1), (999_999, 24)] + [(rng.randrange(1_000_000), rng.randrange(25)) for _ in range(97)]:
        intervals = intervals_from_seed(seed, count)
        got = merge(intervals)
        assert is_minimal_and_sorted(got)
        for x in range(-60, 71):
            assert covers(got, x) == covers(intervals, x)
        assert merge(got) == got
        assert merge(list(reversed(intervals))) == got


def test_three_bounded_intervals():
    rng = random.Random(51)
    cases = [(-20, 0, -20, 0, -20, 0), (19, 5, 19, 5, 19, 5), (0, 0, 0, 0, 0, 0)]
    cases += [tuple(rng.randrange(lo, hi) for lo, hi in [(-20, 20), (0, 6)] * 3) for _ in range(97)]
    for a, la, b, lb, c, lc in cases:
        intervals = [iv(a, a + la), iv(b, b + lb), iv(c, c + lc)]
        got = merge(intervals)
        assert 1 <= len(got) <= 3
        assert is_minimal_and_sorted(got)
        for x in range(-25, 31):
            assert covers(got, x) == covers(intervals, x)
