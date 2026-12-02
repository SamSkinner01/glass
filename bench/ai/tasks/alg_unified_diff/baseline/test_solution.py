import random

from linediff import Edit, PatchError, apply_patch, diff_lines, diffstat, unified


def K(line):
    return Edit("keep", line)


def D(line):
    return Edit("delete", line)


def I(line):
    return Edit("insert", line)


def diff(old_text, new_text, context=3):
    return unified(old_name="a", new_name="b", old_text=old_text, new_text=new_text, context=context)


def patched(text, patch):
    """Applies a patch for the file "b" to `text`."""
    return apply_patch({"b": text}, patch)["b"]


def error_in(files, patch):
    try:
        value = apply_patch(files, patch)
    except PatchError as e:
        return (e.kind, e.hunk, e.line)
    raise AssertionError(f"apply_patch returned {value!r} instead of raising")


def error_of(text, patch):
    return error_in({"b": text}, patch)


def stat_error(patch):
    try:
        value = diffstat(patch, 80)
    except PatchError as e:
        return (e.kind, e.hunk, e.line)
    raise AssertionError(f"diffstat returned {value!r} instead of raising")


NUMBERS = "".join(f"{i}\n" for i in range(1, 21))


def numbers_with(changed):
    return "".join((f"x{i}" if i in changed else f"{i}") + "\n" for i in range(1, 21))


HELLO_OLD = (
    "def greet(name):\n"
    '    print("hello", name)\n'
    "\n"
    "\n"
    "def main():\n"
    '    greet("ada")\n'
    '    greet("bob")\n'
    "    return 0\n"
    "\n"
    "\n"
    'if __name__ == "__main__":\n'
    "    main()\n"
)

HELLO_NEW = (
    "import sys\n"
    "\n"
    "\n"
    'def greet(name, punctuation="!"):\n'
    '    print("hello", name + punctuation)\n'
    "\n"
    "\n"
    "def main():\n"
    '    greet("ada")\n'
    "    return 0\n"
    "\n"
    "\n"
    'if __name__ == "__main__":\n'
    "    sys.exit(main())\n"
)

SHAPES = (
    "class Shape:\n"
    "    pass\n"
    "\n"
    "def area(s):\n"
    "    w = s.w\n"
    "    h = s.h\n"
    "    return w * h\n"
)


# diff_lines


def test_diff_lines_basics():
    assert diff_lines([], []) == []
    assert diff_lines(["a", "b"], ["a", "b"]) == [K("a"), K("b")]
    assert diff_lines([], ["a", "b"]) == [I("a"), I("b")]
    assert diff_lines(["a", "b"], []) == [D("a"), D("b")]
    assert diff_lines(["one", "two", "three"], ["one", "2", "three"]) == [K("one"), D("two"), I("2"), K("three")]
    assert diff_lines(["a", "b", "c", "d"], ["a", "x", "y", "d"]) == [K("a"), D("b"), D("c"), I("x"), I("y"), K("d")]


def test_diff_lines_deletes_before_inserting_on_ties():
    assert diff_lines(["a", "b"], ["b", "a"]) == [D("a"), K("b"), I("a")]
    assert diff_lines(["a", "b", "c"], ["a", "c", "b"]) == [K("a"), D("b"), K("c"), I("b")]
    assert diff_lines(["a", "b", "a", "b"], ["b", "a", "b", "a"]) == [D("a"), K("b"), K("a"), K("b"), I("a")]


def test_diff_lines_keeps_the_common_prefix_before_the_suffix():
    assert diff_lines(["a", "b", "a"], ["a"]) == [K("a"), D("b"), D("a")]
    assert diff_lines(["a", "a", "a"], ["a", "a"]) == [K("a"), K("a"), D("a")]
    assert diff_lines(["a"], ["a", "a"]) == [K("a"), I("a")]


def test_diff_lines_keeps_the_common_suffix():
    assert diff_lines(["x", "end"], ["end", "y", "end"]) == [D("x"), I("end"), I("y"), K("end")]
    assert diff_lines(["p", "q"], ["q", "p", "q"]) == [I("q"), K("p"), K("q")]
    assert diff_lines(list("aba"), list("baa")) == [D("a"), K("b"), I("a"), K("a")]
    assert diff_lines(list("ab"), list("babb")) == [I("b"), K("a"), I("b"), K("b")]


def test_diff_lines_prefers_fewer_changes():
    assert diff_lines(list("aba"), list("bcab")) == [I("b"), I("c"), K("a"), K("b"), D("a")]
    assert diff_lines(list("ab"), list("baaba")) == [I("b"), I("a"), K("a"), K("b"), I("a")]
    assert diff_lines(list("abab"), list("bba")) == [D("a"), I("b"), K("b"), K("a"), D("b")]
    assert diff_lines(list("abb"), list("baba")) == [I("b"), K("a"), K("b"), D("b"), I("a")]


def test_diff_lines_picks_the_first_script_in_kind_order():
    assert diff_lines(["a"], ["b", "a", "a", "b"]) == [I("b"), K("a"), I("a"), I("b")]
    assert diff_lines(["x", "a", "b", "y"], ["a", "b", "a", "b"]) == [
        D("x"), K("a"), K("b"), D("y"), I("a"), I("b"),
    ]
    assert diff_lines(list("abcabba"), list("cbabac")) == [
        D("a"), D("b"), K("c"), D("a"), K("b"), I("a"), K("b"), K("a"), I("c"),
    ]


def test_diff_lines_compares_lines_exactly():
    assert diff_lines(["x\r", "y"], ["x", "y"]) == [D("x\r"), I("x"), K("y")]
    assert diff_lines(["Title", "a "], ["title", "a "]) == [D("Title"), I("title"), K("a ")]
    assert diff_lines(["a\n", "b"], ["a\n", "b\n"]) == [K("a\n"), D("b"), I("b\n")]


# unified


def test_simple_diffs():
    assert diff("", "") == ""
    assert diff("a\nb\n", "a\nb\n") == ""
    assert diff("no final newline", "no final newline", context=0) == ""
    assert diff("a\r\nb\r\n", "a\r\nb\r\n") == ""
    old = "".join(f"{i}\n" for i in range(1, 11))
    new = old.replace("5\n", "five\n")
    expected = "--- old.txt\n+++ new.txt\n@@ -2,7 +2,7 @@\n 2\n 3\n 4\n-5\n+five\n 6\n 7\n 8\n"
    assert unified(old_name="old.txt", new_name="new.txt", old_text=old, new_text=new, context=3) == expected
    got = unified(old_name="a/my notes.txt", new_name="b/my notes.txt", old_text="x\n", new_text="y\n", context=3)
    assert got == "--- a/my notes.txt\n+++ b/my notes.txt\n@@ -1 +1 @@\n-x\n+y\n"


def test_counts_of_one_are_left_out():
    assert diff("a\n", "b\n") == "--- a\n+++ b\n@@ -1 +1 @@\n-a\n+b\n"
    assert diff("a\n", "a\nb\n") == "--- a\n+++ b\n@@ -1 +1,2 @@\n a\n+b\n"
    assert diff("1\n2\n3\n", "1\n3\n", context=0) == "--- a\n+++ b\n@@ -2 +1,0 @@\n-2\n"
    assert diff("1\n2\n3\n", "1\nB\n3\n", context=0) == "--- a\n+++ b\n@@ -2 +2 @@\n-2\n+B\n"


def test_an_empty_old_or_new_file():
    assert diff("", "a\nb\n") == "--- a\n+++ b\n@@ -0,0 +1,2 @@\n+a\n+b\n"
    assert diff("a\nb\n", "") == "--- a\n+++ b\n@@ -1,2 +0,0 @@\n-a\n-b\n"
    assert diff("", "x") == "--- a\n+++ b\n@@ -0,0 +1 @@\n+x\n\\ No newline at end of file\n"


def test_empty_ranges_start_at_the_line_before():
    old = "1\n2\n3\n4\n"
    assert diff(old, "1\n2\nnew\n3\n4\n", context=0) == "--- a\n+++ b\n@@ -2,0 +3 @@\n+new\n"
    assert diff(old, "new\n1\n2\n3\n4\n", context=0) == "--- a\n+++ b\n@@ -0,0 +1 @@\n+new\n"
    assert diff(old, "1\n2\n3\n4\nnew\nnewer\n", context=0) == "--- a\n+++ b\n@@ -4,0 +5,2 @@\n+new\n+newer\n"
    assert diff(old, "2\n3\n4\n", context=0) == "--- a\n+++ b\n@@ -1 +0,0 @@\n-1\n"
    assert diff(old, "1\n2\n4\n", context=0) == "--- a\n+++ b\n@@ -3 +2,0 @@\n-3\n"


def test_context_is_cut_at_the_ends_of_the_file():
    assert diff("1\n2\n3\n4\n", "1\ntwo\n3\n4\n") == "--- a\n+++ b\n@@ -1,4 +1,4 @@\n 1\n-2\n+two\n 3\n 4\n"
    assert diff("1\n2\n3\n4\n5\n", "one\n2\n3\n4\nfive\n", context=1) == (
        "--- a\n+++ b\n@@ -1,2 +1,2 @@\n-1\n+one\n 2\n@@ -4,2 +4,2 @@\n 4\n-5\n+five\n"
    )
    assert diff("1\n2\n", "1\n2\n3\n", context=10) == "--- a\n+++ b\n@@ -1,2 +1,3 @@\n 1\n 2\n+3\n"


def test_hunks_merge_when_their_contexts_touch():
    merged = (
        "--- a\n+++ b\n@@ -2,14 +2,14 @@\n 2\n 3\n 4\n-5\n+x5\n 6\n 7\n 8\n 9\n 10\n 11\n"
        "-12\n+x12\n 13\n 14\n 15\n"
    )
    assert diff(NUMBERS, numbers_with({5, 12})) == merged
    split = (
        "--- a\n+++ b\n@@ -2,7 +2,7 @@\n 2\n 3\n 4\n-5\n+x5\n 6\n 7\n 8\n"
        "@@ -10,7 +10,7 @@\n 10\n 11\n 12\n-13\n+x13\n 14\n 15\n 16\n"
    )
    assert diff(NUMBERS, numbers_with({5, 13})) == split


def test_merging_with_small_contexts():
    assert diff(NUMBERS, numbers_with({5, 8}), context=1) == (
        "--- a\n+++ b\n@@ -4,6 +4,6 @@\n 4\n-5\n+x5\n 6\n 7\n-8\n+x8\n 9\n"
    )
    assert diff(NUMBERS, numbers_with({5, 9}), context=1) == (
        "--- a\n+++ b\n@@ -4,3 +4,3 @@\n 4\n-5\n+x5\n 6\n@@ -8,3 +8,3 @@\n 8\n-9\n+x9\n 10\n"
    )
    assert diff(NUMBERS, numbers_with({5, 7}), context=0) == (
        "--- a\n+++ b\n@@ -5 +5 @@\n-5\n+x5\n@@ -7 +7 @@\n-7\n+x7\n"
    )
    assert diff("1\n2\n3\n", "1\n2\n3\n4\n5\n", context=0) == "--- a\n+++ b\n@@ -3,0 +4,2 @@\n+4\n+5\n"


def test_a_missing_newline_at_the_end_of_one_file():
    assert diff("a\nb", "a\nb\n") == "--- a\n+++ b\n@@ -1,2 +1,2 @@\n a\n-b\n\\ No newline at end of file\n+b\n"
    assert diff("a", "a\nb\n") == "--- a\n+++ b\n@@ -1 +1,2 @@\n-a\n\\ No newline at end of file\n+a\n+b\n"
    assert diff("a\nb\n", "a\nb") == "--- a\n+++ b\n@@ -1,2 +1,2 @@\n a\n-b\n+b\n\\ No newline at end of file\n"
    assert diff("a\n", "") == "--- a\n+++ b\n@@ -1 +0,0 @@\n-a\n"


def test_a_last_line_without_newline_in_both_files():
    assert diff("x\nend", "y\nend") == "--- a\n+++ b\n@@ -1,2 +1,2 @@\n-x\n+y\n end\n\\ No newline at end of file\n"
    assert diff("a\nb", "a\nc") == (
        "--- a\n+++ b\n@@ -1,2 +1,2 @@\n a\n-b\n\\ No newline at end of file\n+c\n\\ No newline at end of file\n"
    )
    assert diff("1\n2\n3\n4\n5\n6", "one\n2\n3\n4\n5\n6", context=1) == "--- a\n+++ b\n@@ -1,2 +1,2 @@\n-1\n+one\n 2\n"


def test_carriage_returns_are_ordinary_characters():
    assert diff("a\r\nb\r\n", "a\nb\r\n") == "--- a\n+++ b\n@@ -1,2 +1,2 @@\n-a\r\n+a\n b\r\n"
    assert diff("one\rtwo\n", "one\rtoo\n") == "--- a\n+++ b\n@@ -1 +1 @@\n-one\rtwo\n+one\rtoo\n"


def test_the_tie_break_shows_in_the_diff():
    assert diff("a\nb\n", "b\na\n") == "--- a\n+++ b\n@@ -1,2 +1,2 @@\n-a\n b\n+a\n"
    assert diff("x\nend\n", "end\ny\nend\n", context=0) == "--- a\n+++ b\n@@ -1 +1,2 @@\n-x\n+end\n+y\n"
    assert diff("a\nb\na\n", "b\nc\na\nb\n", context=0) == (
        "--- a\n+++ b\n@@ -0,0 +1,2 @@\n+b\n+c\n@@ -3 +4,0 @@ b\n-a\n"
    )


def test_unified_prefers_fewer_hunks():
    # diff_lines gives [I("b"), K("a"), K("a"), K("a"), I("a"), I("b")]: two changes 3 keeps apart.
    old, new = "a\na\na\n", "b\na\na\na\na\nb\n"
    assert diff(old, new, context=1) == "--- a\n+++ b\n@@ -1,3 +1,6 @@\n+b\n a\n a\n+a\n a\n+b\n"
    assert diff(old, new, context=0) == "--- a\n+++ b\n@@ -0,0 +1 @@\n+b\n@@ -3,0 +5,2 @@ a\n+a\n+b\n"
    assert diff(old, new, context=3) == "--- a\n+++ b\n@@ -1,3 +1,6 @@\n+b\n a\n a\n a\n+a\n+b\n"
    old, new = "a\na\na\na\na\na\nb\n", "b\na\na\na\na\na\n"
    assert diff(old, new, context=2) == "--- a\n+++ b\n@@ -1,7 +1,6 @@\n+b\n a\n a\n a\n a\n-a\n a\n-b\n"
    assert diff(old, new, context=1) == "--- a\n+++ b\n@@ -1,2 +1,2 @@\n-a\n+b\n a\n@@ -6,2 +6 @@ a\n a\n-b\n"


def test_a_realistic_diff():
    two = unified(old_name="a/hello.py", new_name="b/hello.py", old_text=HELLO_OLD, new_text=HELLO_NEW, context=2)
    assert two == (
        "--- a/hello.py\n+++ b/hello.py\n@@ -1,12 +1,14 @@\n"
        "-def greet(name):\n"
        '-    print("hello", name)\n'
        "+import sys\n"
        "+\n"
        "+\n"
        '+def greet(name, punctuation="!"):\n'
        '+    print("hello", name + punctuation)\n'
        " \n"
        " \n"
        " def main():\n"
        '     greet("ada")\n'
        '-    greet("bob")\n'
        "     return 0\n"
        " \n"
        " \n"
        ' if __name__ == "__main__":\n'
        "-    main()\n"
        "+    sys.exit(main())\n"
    )
    one = unified(old_name="a/hello.py", new_name="b/hello.py", old_text=HELLO_OLD, new_text=HELLO_NEW, context=1)
    assert one == (
        "--- a/hello.py\n+++ b/hello.py\n@@ -1,8 +1,10 @@\n"
        "-def greet(name):\n"
        '-    print("hello", name)\n'
        "+import sys\n"
        " \n"
        " \n"
        '+def greet(name, punctuation="!"):\n'
        '+    print("hello", name + punctuation)\n'
        "+\n"
        "+\n"
        " def main():\n"
        '     greet("ada")\n'
        '-    greet("bob")\n'
        "     return 0\n"
        "@@ -11,2 +13,2 @@ def main():\n"
        ' if __name__ == "__main__":\n'
        "-    main()\n"
        "+    sys.exit(main())\n"
    )


def test_hunk_headings_come_from_lines_before_the_hunk():
    new = SHAPES.replace("return w * h", "return w * h / 2")
    assert diff(SHAPES, new, context=1) == (
        "--- a\n+++ b\n@@ -6,2 +6,2 @@ def area(s):\n     h = s.h\n-    return w * h\n+    return w * h / 2\n"
    )
    assert diff(SHAPES, new, context=3) == (
        "--- a\n+++ b\n@@ -4,4 +4,4 @@ class Shape:\n def area(s):\n     w = s.w\n     h = s.h\n"
        "-    return w * h\n+    return w * h / 2\n"
    )
    assert diff(SHAPES, new, context=4).startswith("--- a\n+++ b\n@@ -3,5 +3,5 @@ class Shape:\n \n")
    assert diff(SHAPES, new, context=10).startswith("--- a\n+++ b\n@@ -1,7 +1,7 @@\n class Shape:\n")
    inner = new.replace("    w = s.w\n", "    w = s.w\ndef inner():\n")
    assert diff(SHAPES, inner, context=0) == (
        "--- a\n+++ b\n@@ -5,0 +6 @@ def area(s):\n+def inner():\n"
        "@@ -7 +8 @@ def area(s):\n-    return w * h\n+    return w * h / 2\n"
    )
    renamed = "1\nname\n2\n3\n4\n5\n6\n"
    assert diff(renamed, "1\nName\n2\n3\n4\n5\nsix\n", context=0) == (
        "--- a\n+++ b\n@@ -2 +2 @@\n-name\n+Name\n@@ -7 +7 @@ name\n-6\n+six\n"
    )


def test_which_lines_are_headings():
    def header(before):
        return diff(before + "x\n", before + "y\n", context=0).split("\n")[2]

    assert header("1\n2\n") == "@@ -3 +3 @@"
    assert header("alpha\nbeta\n gamma\n") == "@@ -4 +4 @@ beta"
    assert header("_private = 1\n") == "@@ -2 +2 @@ _private = 1"
    assert header("$var\n") == "@@ -2 +2 @@ $var"
    assert header("Zed\n#comment\n\n\tdef tab():\n") == "@@ -5 +5 @@ Zed"
    assert header("élan\n") == "@@ -2 +2 @@"
    assert header("Zed\r\n") == "@@ -2 +2 @@ Zed\r"
    long_line = "def a_function_with_a_long_name(first_argument, second_argument):"
    assert header(long_line + "\n") == "@@ -2 +2 @@ def a_function_with_a_long_name(first_ar"
    assert header("ab" * 20 + "\n") == "@@ -2 +2 @@ " + "ab" * 20


# apply_patch


def test_apply_simple_patches():
    patch = "--- a\n+++ b\n@@ -1,3 +1,3 @@\n one\n-two\n+2\n three\n"
    assert patched("one\ntwo\nthree\n", patch) == "one\n2\nthree\n"
    moved = patch.replace("-1,3 +1,3 @@", "-2,3 +2,3 @@ zero")
    assert patched("zero\none\ntwo\nthree\nfour\n", moved) == "zero\none\n2\nthree\nfour\n"
    assert apply_patch({"b": "abc\n"}, "") == {"b": "abc\n"}
    assert apply_patch({}, "") == {}
    assert apply_patch({"x": "no newline", "y": ""}, "") == {"x": "no newline", "y": ""}


def test_apply_several_hunks():
    patch = (
        "--- old\n+++ new\n"
        "@@ -1,2 +1,4 @@\n a\n+a1\n+a2\n b\n"
        "@@ -5,3 +7,2 @@ d\n e\n-f\n g\n"
        "@@ -9,0 +11 @@\n+j\n"
    )
    text = "a\nb\nc\nd\ne\nf\ng\nh\ni\n"
    assert apply_patch({"new": text}, patch) == {"new": "a\na1\na2\nb\nc\nd\ne\ng\nh\ni\nj\n"}


def test_apply_to_and_from_empty_texts():
    assert patched("", "--- a\n+++ b\n@@ -0,0 +1,2 @@\n+x\n+y\n") == "x\ny\n"
    assert patched("x\ny\n", "--- a\n+++ b\n@@ -1,2 +0,0 @@\n-x\n-y\n") == ""
    assert patched("", "--- a\n+++ b\n@@ -0,0 +1 @@\n+x\n\\ No newline at end of file\n") == "x"


def test_apply_handles_missing_newlines():
    assert patched("a\nb", "--- a\n+++ b\n@@ -1,2 +1,2 @@\n a\n-b\n\\ No newline at end of file\n+b\n") == "a\nb\n"
    assert patched("a\nb\n", "--- a\n+++ b\n@@ -1,2 +1,2 @@\n a\n-b\n+b\n\\ No newline at end of file\n") == "a\nb"
    assert patched("x\nend", "--- a\n+++ b\n@@ -1,2 +1,2 @@\n-x\n+y\n end\n\\ No newline at end of file\n") == "y\nend"
    marker = "\\ Kein Zeilenumbruch am Dateiende.\n"
    assert patched("a", "--- a\n+++ b\n@@ -1 +1,2 @@\n-a\n" + marker + "+a\n+b\n") == "a\nb\n"


def test_body_lines_may_look_like_headers():
    text = "body\n-- \nsig\n"
    patch = "--- a\n+++ b\n@@ -1,3 +1,3 @@\n body\n--- \n+++ x\n sig\n"
    assert patched(text, patch) == "body\n++ x\nsig\n"
    old = "--- a\n+++ b\n@@ -1 +1 @@\n"
    new = "--- a\n+++ c\n@@ -1 +1 @@\n"
    assert patched(old, diff(old, new)) == new


def test_patch_lines_keep_carriage_returns():
    text = "a\r\nb\r\n"
    assert patched(text, "--- a\n+++ b\n@@ -1,2 +1,2 @@\n-a\r\n+A\r\n b\r") == "A\r\nb\r\n"
    assert error_of(text, "--- a\n+++ b\n@@ -1,2 +1,2 @@\n-a\n+A\n b\n") == ("mismatch", 1, 1)


def test_header_errors():
    hunk = "@@ -1 +1 @@\n-a\n+b\n"
    assert error_of("a\n", "+++ b\n--- a\n" + hunk) == ("bad_header", None, 1)
    assert error_of("a\n", "---a\n+++ b\n" + hunk) == ("bad_header", None, 1)
    assert error_of("a\n", "--- a\n++++b\n" + hunk) == ("bad_header", None, 2)
    assert error_of("a\n", "--- a\n") == ("bad_header", None, 2)
    assert error_of("a\n", "--- a\n+++ b\n") == ("bad_header", None, 3)
    assert error_of("a\n", "--- a\n+++ b\n-a\n+b\n") == ("bad_header", None, 3)
    assert error_of("a\n", "\n") == ("bad_header", None, 1)


def test_malformed_hunk_headers():
    for header in [
        "@@ -1 +1 @@section",
        "@@ -1 +1 @@@",
        "@@ -1 +1",
        "@@ -1,+1 +1 @@",
        "@@ -+1 +1 @@",
        "@@ -1, +1 @@",
        "@@ -1,1,1 +1 @@",
        "@@ 1 +1 @@",
        "@@  -1 +1 @@",
        "@@ -1  +1 @@",
        "@@ -a +1 @@",
        "@@ -1 -1 @@",
        " @@ -1 +1 @@",
    ]:
        assert error_of("a\n", f"--- a\n+++ b\n{header}\n-a\n+b\n") == ("bad_header", None, 3), header
    for header in ["@@ -1 +1 @@ ", "@@ -1 +1 @@ any text @@ at all", "@@ -01 +1,01 @@"]:
        assert patched("a\n", f"--- a\n+++ b\n{header}\n-a\n+b\n") == "b\n", header
    second = "--- a\n+++ b\n@@ -1 +1 @@\n-a\n+b\n@@ -3 +3 @@x\n-c\n+d\n"
    assert error_of("a\nb\nc\n", second) == ("bad_header", None, 6)


def test_body_line_errors():
    assert error_of("a\nb\n", "--- a\n+++ b\n@@ -1,2 +1,2 @@\n a\n\n-b\n+c\n") == ("bad_line", None, 5)
    assert error_of("a\n", "--- a\n+++ b\n@@ -1 +1 @@\n*a\n+b\n") == ("bad_line", None, 4)
    marker = "\\ No newline at end of file\n"
    assert error_of("a", "--- a\n+++ b\n@@ -1 +1 @@\n" + marker + "-a\n+b\n") == ("bad_line", None, 4)
    assert error_of("a", "--- a\n+++ b\n@@ -1 +1 @@\n-a\n" + marker + marker + "+b\n") == ("bad_line", None, 6)


def test_count_errors():
    assert error_of("a\nb\n", "--- a\n+++ b\n@@ -1,2 +1,2 @@\n a\n-b\n") == ("bad_count", 1, None)
    assert error_of("a\nb\n", "--- a\n+++ b\n@@ -1 +1 @@\n-a\n-b\n+c\n") == ("bad_count", 1, None)
    assert error_of("a\nb\n", "--- a\n+++ b\n@@ -1,2 +1 @@\n+x\n a\n-b\n") == ("bad_count", 1, None)
    assert error_of("a\nb\n", "--- a\n+++ b\n@@ -1 +1,2 @@\n-a\n--- b\n+c\n") == ("bad_count", 1, None)
    two = "--- a\n+++ b\n@@ -1 +1 @@\n-a\n+A\n@@ -3,2 +3,3 @@\n c\n-d\n+D\n"
    assert error_of("a\nb\nc\nd\n", two) == ("bad_count", 2, None)


def test_a_body_longer_than_its_counts():
    assert error_of("a\n", "--- a\n+++ b\n@@ -1,1 +1,1 @@\n a\n-a\n+a\n") == ("bad_header", None, 5)
    two = "--- a\n+++ b\n@@ -1 +1 @@\n-a\n+A\n@@ -3,2 +3,2 @@\n c\n-d\n+D\n+E\n"
    assert error_of("a\nb\nc\nd\n", two) == ("bad_header", None, 10)
    marker = "\\ No newline at end of file\n"
    assert error_of("a", "--- a\n+++ b\n@@ -1 +1 @@\n-a\n+b\n" + marker + marker) == ("bad_header", None, 7)
    assert error_of("a\n", "--- a\n+++ b\n@@ -1 +1 @@\n-a\n+b\n\n") == ("bad_header", None, 6)


def test_the_first_patch_error_wins():
    assert error_of("a\n", "--- a\n+++ b\n@@ -1,2 +1,2 @@\n-a\n?\n") == ("bad_line", None, 5)
    assert error_of("a\n", "--- a\n+++ b\n@@ -1,3 +1 @@\n-a\n@@ -9 +9 @@x\n") == ("bad_count", 1, None)


def test_the_patch_is_read_before_any_hunk_is_applied():
    patch = "--- a\n+++ b\n@@ -1 +1 @@\n-zzz\n+b\n@@ -2 +2 @@\n-b\n!b\n"
    assert error_of("a\nb\n", patch) == ("bad_line", None, 8)
    patch = "--- a\n+++ b\n@@ -5 +5 @@\n-e\n+E\n@@ -9 +9 @@\n-i\n"
    assert error_of("a\n", patch) == ("bad_count", 2, None)


def test_mismatch_errors_and_final_newlines():
    text = "1\n2\n3\n4\n5\n6\n"
    assert error_of(text, "--- a\n+++ b\n@@ -2,3 +2,3 @@\n 2\n-3\n+three\n 5\n") == ("mismatch", 1, 4)
    assert error_of(text, "--- a\n+++ b\n@@ -2,3 +2,3 @@\n 2\n-4\n+four\n 4\n") == ("mismatch", 1, 3)
    patch = "--- a\n+++ b\n@@ -1 +1 @@\n-1\n+one\n@@ -5,2 +5 @@\n 5\n-7\n"
    assert error_of(text, patch) == ("mismatch", 2, 6)
    patch = "--- a\n+++ b\n@@ -1,2 +1,2 @@\n a\n-b\n+c\n"
    assert error_of("a\nb", patch) == ("mismatch", 1, 2)
    marked = "--- a\n+++ b\n@@ -1,2 +1,2 @@\n a\n-b\n\\ No newline at end of file\n+c\n"
    assert error_of("a\nb\n", marked) == ("mismatch", 1, 2)
    assert patched("a\nb", marked) == "a\nc\n"


def test_range_errors_and_new_starts():
    text = "1\n2\n3\n4\n5\n"
    overlap = "--- a\n+++ b\n@@ -1,2 +1,2 @@\n 1\n-2\n+B\n@@ -2,2 +2,2 @@\n-2\n+X\n 3\n"
    assert error_of(text, overlap) == ("bad_range", 2, None)
    backwards = "--- a\n+++ b\n@@ -4 +4 @@\n-4\n+D\n@@ -1 +1 @@\n-1\n+A\n"
    assert error_of(text, backwards) == ("bad_range", 2, None)
    assert error_of(text, "--- a\n+++ b\n@@ -5,2 +5,2 @@\n 5\n-6\n+F\n") == ("bad_range", 1, None)
    assert error_of(text, "--- a\n+++ b\n@@ -6,0 +7 @@\n+7\n") == ("bad_range", 1, None)
    assert patched(text, "--- a\n+++ b\n@@ -5,0 +6 @@\n+6\n") == "1\n2\n3\n4\n5\n6\n"
    assert error_of(text, "--- a\n+++ b\n@@ -0 +1 @@\n-1\n+A\n") == ("bad_range", 1, None)
    text = "1\n2\n3\n4\n5\n"
    assert error_of(text, "--- a\n+++ b\n@@ -2 +3 @@\n-2\n+B\n") == ("bad_range", 1, None)
    assert error_of(text, "--- a\n+++ b\n@@ -2,0 +2 @@\n+x\n") == ("bad_range", 1, None)
    assert patched(text, "--- a\n+++ b\n@@ -2,0 +3 @@\n+x\n") == "1\n2\nx\n3\n4\n5\n"
    assert error_of(text, "--- a\n+++ b\n@@ -3 +3,0 @@\n-3\n") == ("bad_range", 1, None)
    assert patched(text, "--- a\n+++ b\n@@ -3 +2,0 @@\n-3\n") == "1\n2\n4\n5\n"
    shifted = "--- a\n+++ b\n@@ -1 +1,3 @@\n 1\n+x\n+y\n@@ -4 +4 @@\n-4\n+D\n"
    assert error_of(text, shifted) == ("bad_range", 2, None)
    assert patched(text, shifted.replace("@@ -4 +4 @@", "@@ -4 +6 @@")) == "1\nx\ny\n2\n3\nD\n5\n"


def test_hunks_are_checked_in_order_ranges_first():
    patch = "--- a\n+++ b\n@@ -1 +1 @@\n-1\n+A\n@@ -3 +2 @@\n-x\n+C\n"
    assert error_of("1\n2\n3\n", patch) == ("bad_range", 2, None)
    patch = "--- a\n+++ b\n@@ -1 +1 @@\n-x\n+A\n@@ -1 +1 @@\n-1\n+B\n"
    assert error_of("1\n2\n3\n", patch) == ("mismatch", 1, 1)


# several files


def test_a_patch_for_several_files():
    files = {"notes.txt": "a\nb\n", "todo.txt": "x\n", "keep.txt": "same\n"}
    patch = (
        "--- notes.txt\n+++ notes.txt\n@@ -1,2 +1,2 @@\n a\n-b\n+B\n"
        "--- todo.txt\n+++ todo.txt\n@@ -1 +1,2 @@\n x\n+y\n"
    )
    assert apply_patch(files, patch) == {"notes.txt": "a\nB\n", "todo.txt": "x\ny\n", "keep.txt": "same\n"}
    assert apply_patch({}, "--- /dev/null\n+++ new.txt\n@@ -0,0 +1 @@\n+hello\n") == {"new.txt": "hello\n"}
    renamed = "--- old.txt\n+++ new.txt\n@@ -1 +1 @@\n-x\n+y\n"
    assert apply_patch({"old.txt": "x\n", "new.txt": "x\n"}, renamed) == {"old.txt": "x\n", "new.txt": "y\n"}
    assert error_in({"old.txt": "x\n"}, renamed) == ("bad_range", 1, None)
    assert apply_patch({"f": "x\n"}, "--- f\n+++ f\n@@ -1 +0,0 @@\n-x\n") == {"f": ""}


def test_a_dash_line_after_a_complete_hunk_starts_the_next_file():
    files = {"mail.txt": "hi\n-- \nme\n", "sig.txt": "-- old\n"}
    patch = (
        "--- mail.txt\n+++ mail.txt\n@@ -1,3 +1,2 @@\n hi\n--- \n me\n"
        "--- sig.txt\n+++ sig.txt\n@@ -1 +1 @@\n--- old\n+++ new\n"
    )
    assert apply_patch(files, patch) == {"mail.txt": "hi\nme\n", "sig.txt": "++ new\n"}


def test_sections_for_the_same_file_apply_in_turn():
    patch = "--- f\n+++ f\n@@ -1 +1,2 @@\n a\n+b\n--- f\n+++ f\n@@ -2 +2 @@ a\n-b\n+B\n"
    assert apply_patch({"f": "a\n"}, patch) == {"f": "a\nB\n"}


def test_hunks_are_numbered_across_the_patch():
    files = {"x": "1\n2\n3\n", "y": "a\nb\n"}
    patch = (
        "--- x\n+++ x\n@@ -1 +1 @@\n-1\n+one\n@@ -3 +3 @@\n-3\n+three\n"
        "--- y\n+++ y\n@@ -1 +1 @@\n-a\n+A\n@@ -2 +2 @@\n-c\n+C\n"
    )
    assert error_in(files, patch) == ("mismatch", 4, 2)
    short = "--- x\n+++ x\n@@ -1 +1 @@\n-1\n+one\n--- y\n+++ y\n@@ -1,2 +1,2 @@\n-a\n+A\n"
    assert error_in(files, short) == ("bad_count", 2, None)


def test_file_header_errors():
    start = "--- f\n+++ f\n@@ -1 +1 @@\n-a\n+b\n"
    assert error_in({"f": "a\n"}, start + "---x\n") == ("bad_header", None, 6)
    assert error_in({"f": "a\n"}, start + "--- g\n") == ("bad_header", None, 7)
    assert error_in({"f": "a\n"}, start + "--- g\n--- g\n") == ("bad_header", None, 7)
    assert error_in({"f": "a\n"}, start + "--- g\n+++ g\n") == ("bad_header", None, 8)
    assert error_in({"f": "a\n"}, start + "--- g\n+++ g\n-a\n") == ("bad_header", None, 8)


# diffstat


def test_diffstat_of_simple_patches():
    assert diffstat("", 80) == ""
    hello = unified(old_name="a/hello.py", new_name="b/hello.py", old_text=HELLO_OLD, new_text=HELLO_NEW, context=2)
    assert diffstat(hello, 80) == " b/hello.py | 10 ++++++----\n 1 file changed, 6 insertions(+), 4 deletions(-)\n"
    # Only reading: a patch that wouldn't apply anywhere is fine.
    assert diffstat("--- f\n+++ f\n@@ -5 +9 @@\n-a\n+b\n", 80) == (
        " f | 2 +-\n 1 file changed, 1 insertion(+), 1 deletion(-)\n"
    )
    assert stat_error("--- a\n+++ b\n@@ -1 +1 @@\n") == ("bad_count", 1, None)
    assert stat_error("--- a\n+++ b\n@@ -1 +1 @@\n-a\n+b\n\n") == ("bad_header", None, 6)


def test_diffstat_pads_names_and_counts_and_combines_sections():
    patch = (
        unified(old_name="a/x", new_name="x", old_text="1\n2\n3\n", new_text="1\ntwo\n3\n", context=1)
        + unified(old_name="README.md", new_name="README.md", old_text="", new_text="hello\n", context=0)
        + unified(
            old_name="x",
            new_name="x",
            old_text="1\ntwo\n3\n",
            new_text="".join(f"{i}\n" for i in ["1", "two"] + list(range(3, 13))),
            context=0,
        )
    )
    assert diffstat(patch, 80) == (
        " x         | 11 ++++++++++-\n"
        " README.md |  1 +\n"
        " 2 files changed, 11 insertions(+), 1 deletion(-)\n"
    )


def test_diffstat_scales_long_bars():
    hello = unified(old_name="a/hello.py", new_name="b/hello.py", old_text=HELLO_OLD, new_text=HELLO_NEW, context=2)
    assert diffstat(hello, 10) == " b/hello.py | 10 ++++++----\n 1 file changed, 6 insertions(+), 4 deletions(-)\n"
    assert diffstat(hello, 9) == " b/hello.py | 10 +++++----\n 1 file changed, 6 insertions(+), 4 deletions(-)\n"
    big = (
        unified(old_name="big", new_name="big", old_text="a\nb\nc\nd\ne\n", new_text="1\n2\n3\n4\n5\n", context=0)
        + unified(old_name="small", new_name="small", old_text="x\n", new_text="", context=0)
    )
    assert diffstat(big, 5) == (
        " big   | 10 +++---\n"
        " small |  1 -\n"
        " 2 files changed, 5 insertions(+), 6 deletions(-)\n"
    )
    skewed = unified(
        old_name="s", new_name="s", old_text="".join(f"{i}\n" for i in range(19)), new_text="new\n", context=0
    )
    assert diffstat(skewed, 5) == " s | 20 +-----\n 1 file changed, 1 insertion(+), 19 deletions(-)\n"


def test_diffstat_summary_lines():
    added = unified(old_name="n", new_name="n", old_text="", new_text="a\n", context=0)
    assert diffstat(added, 80) == " n | 1 +\n 1 file changed, 1 insertion(+)\n"
    removed = unified(old_name="n", new_name="n", old_text="a\nb\n", new_text="", context=0)
    assert diffstat(removed, 80) == " n | 2 --\n 1 file changed, 2 deletions(-)\n"
    assert diffstat("--- z\n+++ z\n@@ -1 +1 @@\n a\n", 80) == (
        " z | 0\n 1 file changed, 0 insertions(+), 0 deletions(-)\n"
    )


# properties

LINE_POOL = ["a", "b", "c", "a\r", "", "-- ", "++ y", "@@ -1 +1 @@"]


def random_text(rng):
    lines = [rng.choice(LINE_POOL) for _ in range(rng.randrange(9))]
    text = "".join(line + "\n" for line in lines)
    if text and rng.random() < 0.3:
        text = text[:-1]
    return text


def lcs_length(a, b):
    prev = [0] * (len(b) + 1)
    for x in a:
        row = [0]
        for j, y in enumerate(b):
            row.append(prev[j] + 1 if x == y else max(prev[j + 1], row[j]))
        prev = row
    return prev[-1]


def best_script(a, b):
    """The rules' choice, found by trying every edit script of the middle part."""
    p = 0
    while p < min(len(a), len(b)) and a[p] == b[p]:
        p += 1
    s = 0
    while s < min(len(a), len(b)) - p and a[-1 - s] == b[-1 - s]:
        s += 1
    ma, mb = a[p:len(a) - s], b[p:len(b) - s]
    best = None

    def walk(i, j, keeps, changes, in_change, kinds, edits):
        nonlocal best
        if i == len(ma) and j == len(mb):
            if best is None or (-keeps, changes, kinds) < best[0]:
                best = ((-keeps, changes, kinds), edits)
            return
        starts = 0 if in_change else 1
        if i < len(ma) and j < len(mb) and ma[i] == mb[j]:
            walk(i + 1, j + 1, keeps + 1, changes, False, kinds + "0", edits + [K(ma[i])])
        if i < len(ma):
            walk(i + 1, j, keeps, changes + starts, True, kinds + "1", edits + [D(ma[i])])
        if j < len(mb):
            walk(i, j + 1, keeps, changes + starts, True, kinds + "2", edits + [I(mb[j])])

    walk(0, 0, 0, 0, False, "", [])
    return [K(x) for x in a[:p]] + best[1] + [K(x) for x in a[len(a) - s:]]


def fewest_hunks(a, b, context):
    """The fewest hunks among the middle scripts that keep the most lines, found by trying them all."""
    p = 0
    while p < min(len(a), len(b)) and a[p] == b[p]:
        p += 1
    s = 0
    while s < min(len(a), len(b)) - p and a[-1 - s] == b[-1 - s]:
        s += 1
    ma, mb = a[p:len(a) - s], b[p:len(b) - s]
    best = None

    def walk(i, j, keeps, hunks, gap):
        # gap: None before the first change, else the keeps since the last change.
        nonlocal best
        if i == len(ma) and j == len(mb):
            if best is None or (-keeps, hunks) < best:
                best = (-keeps, hunks)
            return
        if i < len(ma) and j < len(mb) and ma[i] == mb[j]:
            walk(i + 1, j + 1, keeps + 1, hunks, None if gap is None else gap + 1)
        starts = 1 if gap is None or gap > 2 * context else 0
        if i < len(ma):
            walk(i + 1, j, keeps, hunks + starts, 0)
        if j < len(mb):
            walk(i, j + 1, keeps, hunks + starts, 0)

    walk(0, 0, 0, 0, None)
    return best[1]


def test_unified_shows_the_fewest_hunks():
    rng = random.Random(44)
    for _ in range(150):
        a = [rng.choice("aab") for _ in range(rng.randrange(8))]
        b = [rng.choice("aab") for _ in range(rng.randrange(8))]
        for context in range(3):
            patch = diff("".join(x + "\n" for x in a), "".join(x + "\n" for x in b), context)
            hunks = [line for line in patch.split("\n") if line.startswith("@@")]
            assert len(hunks) == fewest_hunks(a, b, context), (a, b, context, patch)
            removed = [line for line in patch.split("\n")[2:] if line.startswith("-")]
            assert len(removed) == len(a) - lcs_length(a, b), (a, b, context, patch)


def test_patches_round_trip():
    rng = random.Random(41)
    cases = [("", ""), ("", "a"), ("a", ""), ("a", "a\n"), ("a\n", "a"), ("a\r\n", "a\n")]
    cases += [(random_text(rng), random_text(rng)) for _ in range(300)]
    for old, new in cases:
        for context in range(4):
            patch = diff(old, new, context)
            assert (patch == "") == (old == new)
            assert patched(old, patch) == new, (old, new, context, patch)
    for _ in range(200):
        old_files, new_files, patch = {}, {}, ""
        for name in ["f0", "f1", "f2"]:
            old, new = random_text(rng), random_text(rng)
            if old != "" or rng.random() < 0.5:
                old_files[name] = old
            if name in old_files or new != "":
                new_files[name] = new
            patch += unified(old_name=name, new_name=name, old_text=old, new_text=new, context=rng.randrange(4))
        assert apply_patch(old_files, patch) == new_files, (old_files, patch)


def test_diff_lines_follows_the_rules_on_random_lists():
    rng = random.Random(42)
    for _ in range(300):
        a = [rng.choice("abc") for _ in range(rng.randrange(10))]
        b = [rng.choice("abc") for _ in range(rng.randrange(10))]
        edits = diff_lines(a, b)
        assert [e.line for e in edits if e.kind != "insert"] == a
        assert [e.line for e in edits if e.kind != "delete"] == b
        assert sum(1 for e in edits if e.kind == "keep") == lcs_length(a, b)
        for before, after in zip(edits, edits[1:]):
            assert not (before.kind == "insert" and after.kind == "delete"), (a, b, edits)
    rng = random.Random(43)
    for _ in range(200):
        a = [rng.choice("abcd") for _ in range(rng.randrange(7))]
        b = [rng.choice("abcd") for _ in range(rng.randrange(7))]
        assert diff_lines(a, b) == best_script(a, b), (a, b)
