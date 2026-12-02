import os
import random
import tempfile

from solution import Changes, EnvError, apply_updates


class Env:
    def __init__(self, text):
        self.tmp = tempfile.TemporaryDirectory()
        self.path = os.path.join(self.tmp.name, "app.env")
        with open(self.path, "w", encoding="utf-8", newline="") as f:
            f.write(text)

    def text(self):
        with open(self.path, encoding="utf-8", newline="") as f:
            return f.read()


def test_set_add_and_remove():
    env = Env("# app settings\nHOST=localhost\nPORT=8080\n\nDEBUG=true\n")
    got = apply_updates(env.path, [("PORT", "9090"), ("NAME", "demo"), ("DEBUG", None), ("HOST", "localhost")])
    assert got == Changes(added=["NAME"], changed=["PORT"], removed=["DEBUG"])
    assert env.text() == "# app settings\nHOST=localhost\nPORT=9090\n\nNAME=demo\n"


def test_new_keys_are_appended_in_update_order():
    env = Env("A=1\n")
    got = apply_updates(env.path, [("C", "3"), ("B", "2"), ("EMPTY", "")])
    assert got == Changes(added=["C", "B", "EMPTY"], changed=[], removed=[])
    assert env.text() == "A=1\nC=3\nB=2\nEMPTY=\n"


def test_comments_and_blank_lines_are_kept():
    env = Env("  # indented comment\n#A=commented out\n\t\nA=1\n   \n# end\n")
    got = apply_updates(env.path, [("A", "2"), ("MISSING", None)])
    assert got == Changes(added=[], changed=["A"], removed=[])
    assert env.text() == "  # indented comment\n#A=commented out\n\t\nA=2\n   \n# end\n"


def test_duplicate_keys():
    env = Env("A=1\nB=2\nA=3\n")
    assert apply_updates(env.path, [("A", "9")]) == Changes(added=[], changed=["A"], removed=[])
    assert env.text() == "A=9\nB=2\nA=3\n"
    assert apply_updates(env.path, [("A", "9")]) == Changes(added=[], changed=[], removed=[])
    assert apply_updates(env.path, [("A", None)]) == Changes(added=[], changed=[], removed=["A"])
    assert env.text() == "B=2\n"


def test_keys_are_trimmed_and_values_kept_exactly():
    env = Env("  NAME = Ada\nURL=postgres://u:p@h/db?x=1\n")
    got = apply_updates(env.path, [("URL", "postgres://h/db?y=2"), ("NAME", " Ada")])
    assert got == Changes(added=[], changed=["URL"], removed=[])
    assert env.text() == "  NAME = Ada\nURL=postgres://h/db?y=2\n"
    got = apply_updates(env.path, [("NAME", "Ada")])
    assert got == Changes(added=[], changed=["NAME"], removed=[])
    assert env.text() == "NAME=Ada\nURL=postgres://h/db?y=2\n"


def test_keys_are_case_sensitive():
    env = Env("key=lower\n")
    got = apply_updates(env.path, [("KEY", "upper")])
    assert got == Changes(added=["KEY"], changed=[], removed=[])
    assert env.text() == "key=lower\nKEY=upper\n"


def test_the_file_always_ends_with_a_newline():
    env = Env("A=1")
    assert apply_updates(env.path, []) == Changes()
    assert env.text() == "A=1\n"
    empty = Env("")
    assert apply_updates(empty.path, []) == Changes()
    assert empty.text() == ""
    assert apply_updates(empty.path, [("A", "1")]) == Changes(added=["A"], changed=[], removed=[])
    assert empty.text() == "A=1\n"


def test_malformed_lines_are_reported_and_nothing_is_written():
    for text, line in [("A=1\nnot an entry\n", 2), ("=value\n", 1), ("A=1\n   = x\n", 2), ("# ok\n\nB\n", 3)]:
        env = Env(text)
        try:
            apply_updates(env.path, [("A", "2")])
        except EnvError as e:
            assert (e.kind, e.line) == ("malformed", line)
        else:
            raise AssertionError(f"apply_updates accepted {text!r}")
        assert env.text() == text


def test_a_missing_file():
    with tempfile.TemporaryDirectory() as d:
        path = os.path.join(d, "missing.env")
        try:
            apply_updates(path, [("A", "1")])
        except EnvError as e:
            assert (e.kind, e.path) == ("unreadable", path)
        else:
            raise AssertionError("apply_updates of a missing file didn't raise")
        assert not os.path.exists(path)


def test_applying_the_same_updates_twice_changes_nothing_the_second_time():
    rng = random.Random(7)
    cases = [(0, 0), (99, 99)] + [(rng.randrange(100), rng.randrange(100)) for _ in range(98)]
    for a, b in cases:
        env = Env("# settings\nA=0\nB=1\n\nC=2\n")
        updates = [("A", str(a)), ("B", None), ("D", str(b))]
        first = apply_updates(env.path, updates)
        after_first = env.text()
        assert first.removed == ["B"]
        assert first.added == ["D"]
        assert after_first == f"# settings\nA={a}\n\nC=2\nD={b}\n"
        assert apply_updates(env.path, updates) == Changes()
        assert env.text() == after_first
