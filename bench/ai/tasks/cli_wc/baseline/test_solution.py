import random

from main import CliError, run


def fails(args, text):
    try:
        value = run(args, text)
    except CliError:
        return True
    raise AssertionError(f"run({args!r}, ...) returned {value!r} instead of raising CliError")


def test_all_three_counts_by_default():
    assert run([], "hello world\nsecond line\n") == "2 4 24"


def test_flags_select_counts_which_keep_their_fixed_order():
    text = "hello world\nsecond line\n"
    assert run(["--lines"], text) == "2"
    assert run(["--chars", "--words"], text) == "4 24"
    assert run(["--words", "--lines", "--chars"], text) == "2 4 24"


def test_characters_not_bytes():
    assert run([], "héllo wörld") == "0 2 11"
    assert run(["--chars"], "😀\n") == "2"


def test_lines_are_newline_characters():
    assert run([], "") == "0 0 0"
    assert run([], "a\nb") == "1 2 3"
    assert run([], "\n\n\n") == "3 0 3"
    assert run(["--lines"], "no newline") == "0"


def test_words_are_runs_of_non_whitespace():
    assert run(["--words"], "  a \t b  \n\n c ") == "3"


def test_anything_else_is_an_error():
    assert fails(["--bytes"], "x")
    assert fails(["-l"], "x")
    assert fails(["file.txt"], "x")
    assert fails(["--lines", "extra"], "x")


POOL = "ab \t\n\r\x00é😀中"


def texts():
    rng = random.Random(9)
    yield ""
    yield "\n"
    for k in range(98):
        yield "".join(rng.choice(POOL) for _ in range(rng.randrange(k + 1)))


def test_chars_counts_every_character():
    for text in texts():
        assert run(["--chars"], text) == str(len(text))


def test_a_trailing_newline_adds_one_line():
    for text in texts():
        before = int(run(["--lines"], text))
        assert run(["--lines"], text + "\n") == str(before + 1)
