import os
import random
import tempfile

from solution import LogError, merge_logs


class Dir:
    def __init__(self):
        self.tmp = tempfile.TemporaryDirectory()

    def path(self, name):
        return os.path.join(self.tmp.name, name)

    def write(self, name, text):
        with open(self.path(name), "w", encoding="utf-8", newline="") as f:
            f.write(text)
        return self.path(name)

    def read(self, name):
        with open(self.path(name), encoding="utf-8", newline="") as f:
            return f.read()


def error_of(inputs, output):
    try:
        value = merge_logs(inputs, output)
    except LogError as e:
        return (e.kind, e.path, e.line)
    raise AssertionError(f"merge_logs returned {value!r} instead of raising")


def test_two_files_interleaved():
    d = Dir()
    a = d.write("a.log", "2026-01-05T10:00:00Z INFO a1\n2026-01-05T10:00:02Z WARN a2\n2026-01-05T10:00:04Z ERROR a3\n")
    b = d.write("b.log", "2026-01-05T10:00:01Z INFO b1\n2026-01-05T10:00:03Z DEBUG b2\n")
    assert merge_logs([a, b], d.path("out.log")) == 5
    assert d.read("out.log") == (
        "2026-01-05T10:00:00Z INFO a1\n"
        "2026-01-05T10:00:01Z INFO b1\n"
        "2026-01-05T10:00:02Z WARN a2\n"
        "2026-01-05T10:00:03Z DEBUG b2\n"
        "2026-01-05T10:00:04Z ERROR a3\n"
    )


def test_ties_keep_input_order():
    d = Dir()
    a = d.write("a.log", "2026-01-05T10:00:00Z INFO a1\n2026-01-05T10:00:00Z INFO a2\n")
    b = d.write("b.log", "2026-01-05T09:59:59Z INFO b0\n2026-01-05T10:00:00Z INFO b1\n")
    c = d.write("c.log", "2026-01-05T10:00:00Z INFO c1\n")
    assert merge_logs([c, a, b], d.path("out.log")) == 5
    assert d.read("out.log") == (
        "2026-01-05T09:59:59Z INFO b0\n"
        "2026-01-05T10:00:00Z INFO c1\n"
        "2026-01-05T10:00:00Z INFO a1\n"
        "2026-01-05T10:00:00Z INFO a2\n"
        "2026-01-05T10:00:00Z INFO b1\n"
    )


def test_unsorted_input_files_are_sorted_too():
    d = Dir()
    a = d.write("a.log", "2026-01-05T10:00:09Z INFO late\n2026-01-05T10:00:01Z INFO early\n")
    assert merge_logs([a], d.path("out.log")) == 2
    assert d.read("out.log") == "2026-01-05T10:00:01Z INFO early\n2026-01-05T10:00:09Z INFO late\n"


def test_blank_lines_crlf_and_bare_levels():
    d = Dir()
    a = d.write("a.log", "\r\n2026-02-01T00:00:00Z WARN\r\n   \r\n2026-02-01T00:00:01Z INFO \r\n")
    b = d.write("b.log", "2026-02-01T00:00:02Z ERROR disk ünïcödé  spaces ")
    assert merge_logs([a, b], d.path("out.log")) == 3
    assert d.read("out.log") == (
        "2026-02-01T00:00:00Z WARN\n"
        "2026-02-01T00:00:01Z INFO \n"
        "2026-02-01T00:00:02Z ERROR disk ünïcödé  spaces \n"
    )


def test_no_lines():
    d = Dir()
    empty = d.write("empty.log", "")
    blank = d.write("blank.log", "\n \n\t\n")
    assert merge_logs([empty, blank], d.path("out.log")) == 0
    assert d.read("out.log") == ""
    assert merge_logs([], d.path("out2.log")) == 0
    assert d.read("out2.log") == ""


def test_the_output_is_replaced():
    d = Dir()
    d.write("out.log", "old content\nmore old content\n")
    a = d.write("a.log", "2026-01-01T00:00:00Z INFO new\n")
    assert merge_logs([a], d.path("out.log")) == 1
    assert d.read("out.log") == "2026-01-01T00:00:00Z INFO new\n"


def test_invalid_lines():
    bad = [
        "2026-1-05T10:00:00Z INFO x",
        "2026-01-05 10:00:00Z INFO x",
        "2026-01-05T10:00:00Z NOTICE x",
        "2026-01-05T10:00:00Z INFOx",
        "2026-01-05T10:00:00Z  INFO x",
        "2026-01-05T10:00:00 INFO x",
        "2026-01-05T10:0a:00Z INFO x",
        "2026-01-05T10:00:00Z",
        "2026-01-05T10:00:00Z info x",
        "x2026-01-05T10:00:00Z INFO x",
    ]
    d = Dir()
    for i, line in enumerate(bad):
        p = d.write(f"bad{i}.log", f"2026-01-05T09:00:00Z INFO ok\n\n{line}\n")
        assert error_of([p], d.path(f"out{i}.log")) == ("bad_line", p, 3)
        assert not os.path.exists(d.path(f"out{i}.log"))


def test_the_first_problem_wins():
    d = Dir()
    good = d.write("good.log", "2026-01-05T09:00:00Z INFO ok\n")
    bad = d.write("bad.log", "2026-01-05T09:00:00Z INFO ok\noops\nalso bad\n")
    missing = d.path("missing.log")
    assert error_of([good, bad, missing], d.path("out.log")) == ("bad_line", bad, 2)
    assert error_of([good, missing, bad], d.path("out.log")) == ("unreadable", missing, None)
    assert not os.path.exists(d.path("out.log"))


def test_an_existing_output_is_left_alone_on_error():
    d = Dir()
    d.write("out.log", "keep me\n")
    bad = d.write("bad.log", "nope\n")
    assert error_of([bad], d.path("out.log")) == ("bad_line", bad, 1)
    assert d.read("out.log") == "keep me\n"


def test_merged_output_is_sorted_and_complete():
    rng = random.Random(5)
    cases = [(0, 0, 0, 0), (59, 59, 59, 59)]
    cases += [tuple(rng.randrange(60) for _ in range(4)) for _ in range(98)]
    d = Dir()
    for a, b, c, e in cases:
        one = [f"2026-03-01T12:00:{a:02d}Z INFO one-1", f"2026-03-01T12:00:{b:02d}Z WARN one-2"]
        two = [f"2026-03-01T12:00:{c:02d}Z ERROR two-1", f"2026-03-01T12:00:{e:02d}Z DEBUG two-2"]
        p1 = d.write("one.log", "\n".join(one) + "\n")
        p2 = d.write("two.log", "\n".join(two))
        assert merge_logs([p1, p2], d.path("merged.log")) == 4
        expected = sorted(one + two, key=lambda line: line[:20])
        assert d.read("merged.log") == "".join(line + "\n" for line in expected)
