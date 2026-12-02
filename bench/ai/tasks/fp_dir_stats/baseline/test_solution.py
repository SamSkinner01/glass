import os
import random
import tempfile

from solution import ExtStat, ScanError, extension_stats


class Tree:
    def __init__(self):
        self.tmp = tempfile.TemporaryDirectory()

    def path(self, rel):
        return os.path.join(self.tmp.name, rel)

    def dir(self, rel):
        os.makedirs(self.path(rel), exist_ok=True)

    def file(self, rel, text):
        os.makedirs(os.path.dirname(self.path(rel)), exist_ok=True)
        with open(self.path(rel), "w", encoding="utf-8", newline="") as f:
            f.write(text)


def error_of(path):
    try:
        value = extension_stats(path)
    except ScanError as e:
        return (e.kind, e.path)
    raise AssertionError(f"extension_stats returned {value!r} instead of raising")


def test_a_project_tree():
    t = Tree()
    t.file("proj/README", "hello\n")
    t.file("proj/.bashrc", "export A=1\n")
    t.file("proj/notes.TXT", "abc")
    t.file("proj/src/main.rs", "fn main() {}\n")
    t.file("proj/src/lib.rs", "pub fn f() {}\n")
    t.file("proj/src/deep/data.tar.gz", "xxxxxxxxxx")
    t.file("proj/src/deep/.config.json", "{}")
    t.file("proj/docs/guide.txt", "ééééé")
    t.file("proj/docs/empty.md", "")
    t.file("proj/docs/notes.", "dot")
    assert extension_stats(t.path("proj")) == [
        ExtStat(ext="rs", files=2, bytes=27),
        ExtStat(ext="", files=3, bytes=20),
        ExtStat(ext="txt", files=2, bytes=13),
        ExtStat(ext="gz", files=1, bytes=10),
        ExtStat(ext="json", files=1, bytes=2),
        ExtStat(ext="md", files=1, bytes=0),
    ]


def test_ties_are_broken_by_extension():
    t = Tree()
    t.file("ties/b.b", "12345")
    t.file("ties/a.a", "54321")
    t.file("ties/sub/c.C", "1")
    t.file("ties/sub/d.c", "2345")
    assert extension_stats(t.path("ties")) == [
        ExtStat(ext="a", files=1, bytes=5),
        ExtStat(ext="b", files=1, bytes=5),
        ExtStat(ext="c", files=2, bytes=5),
    ]


def test_empty_trees():
    t = Tree()
    t.dir("empty")
    assert extension_stats(t.path("empty")) == []
    t.dir("nested/a/b/c")
    t.dir("nested/d")
    assert extension_stats(t.path("nested")) == []


def test_not_a_directory():
    t = Tree()
    assert error_of(t.path("nope")) == ("not_a_directory", t.path("nope"))
    t.file("plain.txt", "x")
    assert error_of(t.path("plain.txt")) == ("not_a_directory", t.path("plain.txt"))


def test_counts_and_bytes_add_up():
    rng = random.Random(6)
    cases = [(0, 0), (19, 49)] + [(rng.randrange(20), rng.randrange(50)) for _ in range(98)]
    t = Tree()
    for n, size in cases:
        root = f"prop_{n}_{size}"
        t.dir(root)
        for i in range(n):
            t.file(f"{root}/f{i}.dat", "x" * size)
        expected = [ExtStat(ext="dat", files=n, bytes=n * size)] if n > 0 else []
        assert extension_stats(t.path(root)) == expected
