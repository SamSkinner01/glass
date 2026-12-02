import random

from solution import DurationError, parse_duration


def error_of(text):
    try:
        value = parse_duration(text)
    except DurationError as e:
        return (e.kind, e.position, e.unit)
    raise AssertionError(f"parse_duration({text!r}) returned {value!r} instead of raising")


def test_single_units():
    assert parse_duration("90s") == 90
    assert parse_duration("5m") == 300
    assert parse_duration("2h") == 7200
    assert parse_duration("1d") == 86400


def test_parts_written_together_or_apart():
    assert parse_duration("1h30m") == 5400
    assert parse_duration("1h 30m") == 5400
    assert parse_duration("2d 4h 0m 5s") == 187205
    assert parse_duration("  1d\t2s  ") == 86402


def test_leading_zeros_and_zero_values():
    assert parse_duration("007s") == 7
    assert parse_duration("0s") == 0
    assert parse_duration("0d0h0m0s") == 0


def test_empty_input():
    assert error_of("") == ("empty", None, None)
    assert error_of("   ") == ("empty", None, None)


def test_invalid_characters_report_the_character_position():
    assert error_of("h") == ("invalid", 0, None)
    assert error_of("1h30x") == ("invalid", 4, None)
    assert error_of("1h30") == ("invalid", 4, None)
    assert error_of("5 m") == ("invalid", 1, None)
    assert error_of(" 5") == ("invalid", 2, None)
    assert error_of("1h-30m") == ("invalid", 2, None)
    assert error_of("1.5h") == ("invalid", 1, None)
    assert error_of("1H") == ("invalid", 1, None)
    assert error_of("1h é") == ("invalid", 3, None)


def test_units_appear_once_largest_first():
    assert error_of("1h1h") == ("repeated", None, "h")
    assert error_of("1h30m1h") == ("repeated", None, "h")
    assert error_of("30m1h") == ("out_of_order", None, "h")
    assert error_of("1s 1d") == ("out_of_order", None, "d")


def test_the_first_problem_wins():
    assert error_of("5m5m!") == ("repeated", None, "m")
    assert error_of("1x 1h1h") == ("invalid", 1, None)


def test_seconds_round_trip():
    rng = random.Random(1)
    for n in [0, 1, 999_999] + [rng.randrange(0, 1_000_000) for _ in range(97)]:
        assert parse_duration(f"{n}s") == n


def test_every_unit_together():
    rng = random.Random(2)
    cases = [(0, 0, 0, 0), (999, 23, 59, 59)]
    cases += [(rng.randrange(1000), rng.randrange(24), rng.randrange(60), rng.randrange(60)) for _ in range(98)]
    for d, h, m, s in cases:
        expected = d * 86400 + h * 3600 + m * 60 + s
        assert parse_duration(f"{d}d{h}h{m}m{s}s") == expected
        assert parse_duration(f" {d}d {h}h  {m}m {s}s ") == expected
