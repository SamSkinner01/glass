import random

from main import CliError, run

LOG = "error: disk full\nwarning: cpu hot\nERROR: fan stopped\ninfo: all good\nerror: retrying\n"


def fails(args, text):
    try:
        value = run(args, text)
    except CliError:
        return True
    raise AssertionError(f"run({args!r}, ...) returned {value!r} instead of raising CliError")


def test_matching_lines_in_order():
    assert run(["error"], LOG) == "error: disk full\nerror: retrying"


def test_ignore_case():
    assert run(["--ignore-case", "error"], LOG) == "error: disk full\nERROR: fan stopped\nerror: retrying"


def test_line_numbers_with_flags_after_the_pattern():
    assert run(["error", "--line-number"], LOG) == "1:error: disk full\n5:error: retrying"


def test_invert_match():
    assert run(["--invert-match", "--ignore-case", "error"], LOG) == "warning: cpu hot\ninfo: all good"
    assert run(["--line-number", "--invert-match", "r"], LOG) == "3:ERROR: fan stopped\n4:info: all good"


def test_count_wins_over_line_numbers():
    assert run(["--count", "--ignore-case", "error"], LOG) == "3"
    assert run(["--count", "--line-number", "zzz"], LOG) == "0"


def test_nothing_selected_prints_nothing():
    assert run(["zzz"], LOG) == ""
    assert run(["x"], "") == ""
    assert run(["--invert-match", "x"], "") == ""
    assert run(["--count", "x"], "") == "0"


def test_a_final_newline_doesnt_make_an_extra_line():
    assert run(["--count", ""], "a\nb\n") == "2"
    assert run(["--count", ""], "a\nb") == "2"
    assert run(["--count", ""], "a\n\nb") == "3"
    assert run(["--line-number", ""], "a\n\nb\n") == "1:a\n2:\n3:b"


def test_regular_expressions():
    assert run([r"^\d+$"], "12\nab\n3x\n007\n") == "12\n007"
    assert run([r"^[A-Z]{2}-\d"], "AB-1\nab-2\nXYZ-3\nCD-x\nEF-9z\n") == "AB-1\nEF-9z"
    assert run(["fo+|ba[rz]"], "f\nfoo\nbar\nbaq\nbaz\n") == "foo\nbar\nbaz"
    assert run([r"\bcat\b"], "cat\nconcat\nthe cat sat\ncats\n") == "cat\nthe cat sat"


def test_usage_errors():
    assert fails([], "x")
    assert fails(["a", "b"], "x")
    assert fails(["--colour", "a"], "x")
    assert fails(["-i", "a"], "x")


def test_invalid_patterns_are_errors():
    assert fails(["("], "x")
    assert fails(["[z-a]"], "x")
    assert fails(["*abc"], "x")


POOL = "aAb \t\n\r\x00é😀"


def test_every_line_is_selected_either_way_and_the_empty_pattern_selects_all():
    rng = random.Random(10)
    cases = ["", "\n", "a", "a\n", "\n\n"]
    cases += ["".join(rng.choice(POOL) for _ in range(rng.randrange(k + 1))) for k in range(95)]
    for text in cases:
        pieces = text.split("\n")
        lines = len(pieces) - 1 if pieces[-1] == "" else len(pieces)
        matched = int(run(["--count", "a"], text))
        inverted = int(run(["--count", "--invert-match", "a"], text))
        assert matched + inverted == lines
        assert run(["--count", ""], text) == str(lines)
