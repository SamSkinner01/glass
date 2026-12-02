import json
import os
import random
import tempfile

from main import CliError, run

USAGE = "usage: todo <add|list|done|undo|remove|clear-done>"


class Todo:
    """A fresh directory with a database path that doesn't exist yet."""

    def __init__(self, name="todo.json"):
        self.tmp = tempfile.TemporaryDirectory()
        self.path = os.path.join(self.tmp.name, name)

    def ok(self, *args):
        return run(list(args), self.path)

    def err(self, *args):
        try:
            value = run(list(args), self.path)
        except CliError as e:
            return str(e)
        raise AssertionError(f"run({list(args)!r}) returned {value!r} instead of raising CliError")

    def write(self, text):
        with open(self.path, "w", encoding="utf-8") as f:
            f.write(text)

    def text(self):
        with open(self.path, encoding="utf-8") as f:
            return f.read()

    def stored(self):
        """The database as (next_id, [(id, text, done), ...])."""
        data = json.loads(self.text())
        return data["next_id"], [(i["id"], i["text"], i["done"]) for i in data["items"]]


def three_items():
    t = Todo()
    assert t.ok("add", "buy", "milk") == "added 1: buy milk"
    assert t.ok("add", "  call   mom  ") == "added 2: call   mom"
    assert t.ok("add", "write report") == "added 3: write report"
    return t


def test_add_and_list():
    t = three_items()
    assert t.ok("list") == "[ ] 1 buy milk\n[ ] 2 call   mom\n[ ] 3 write report"


def test_done_undo_and_filters():
    t = three_items()
    assert t.ok("done", "2") == "done 2: call   mom"
    assert t.ok("list") == "[ ] 1 buy milk\n[x] 2 call   mom\n[ ] 3 write report"
    assert t.ok("list", "--pending") == "[ ] 1 buy milk\n[ ] 3 write report"
    assert t.ok("list", "--done") == "[x] 2 call   mom"
    assert t.ok("done", "2") == "done 2: call   mom"
    assert t.ok("undo", "2") == "undone 2: call   mom"
    assert t.ok("undo", "2") == "undone 2: call   mom"
    assert t.ok("list", "--done") == "no items"


def test_remove_clear_done_and_ids_are_never_reused():
    t = three_items()
    assert t.ok("remove", "1") == "removed 1: buy milk"
    assert t.ok("list") == "[ ] 2 call   mom\n[ ] 3 write report"
    assert t.ok("add", "new") == "added 4: new"
    assert t.ok("done", "3") == "done 3: write report"
    assert t.ok("done", "4") == "done 4: new"
    assert t.ok("clear-done") == "cleared 2"
    assert t.ok("list") == "[ ] 2 call   mom"
    assert t.ok("clear-done") == "cleared 0"
    assert t.ok("add", "again") == "added 5: again"
    assert t.stored() == (6, [(2, "call   mom", False), (5, "again", False)])


def test_the_database_format():
    t = Todo()
    t.ok("add", "a")
    t.ok("add", "b")
    t.ok("done", "1")
    assert t.stored() == (3, [(1, "a", True), (2, "b", False)])


def test_an_existing_database_is_read():
    t = Todo()
    t.write(
        '{\n  "items": [\n    {"done": true, "text": "old task", "id": 4},\n'
        '    {"text": "pending task", "id": 9, "done": false}\n  ],\n  "next_id": 12\n}\n'
    )
    assert t.ok("list") == "[x] 4 old task\n[ ] 9 pending task"
    assert t.ok("add", "next") == "added 12: next"
    assert t.ok("done", "09") == "done 9: pending task"
    assert t.err("done", "007") == "no item 7"
    assert t.ok("list", "--done") == "[x] 4 old task\n[x] 9 pending task"
    assert t.stored() == (13, [(4, "old task", True), (9, "pending task", True), (12, "next", False)])


def test_a_missing_database_is_empty_and_list_doesnt_create_it():
    t = Todo()
    assert t.ok("list") == "no items"
    assert t.ok("list", "--done") == "no items"
    assert not os.path.exists(t.path)


def test_usage_errors():
    t = Todo()
    assert t.err() == USAGE
    assert t.err("frobnicate") == "unknown command: frobnicate"
    assert t.err("LIST") == "unknown command: LIST"
    assert t.err("add") == "nothing to add"
    assert t.err("add", " ", "") == "nothing to add"
    assert t.err("done") == "usage: todo done ID"
    assert t.err("undo") == "usage: todo undo ID"
    assert t.err("remove", "1", "2") == "usage: todo remove ID"
    assert t.err("done", "abc") == "not an id: abc"
    assert t.err("done", "-1") == "not an id: -1"
    assert t.err("done", "+1") == "not an id: +1"
    assert t.err("done", "") == "not an id: "
    assert t.err("undo", "7") == "no item 7"
    assert t.err("remove", "0") == "no item 0"
    assert t.err("list", "--all") == "unknown option: --all"
    assert t.err("list", "--done", "--pending") == "usage: todo list [--pending|--done]"
    assert t.err("clear-done", "now") == "usage: todo clear-done"
    assert not os.path.exists(t.path)


def test_failed_commands_dont_change_the_file():
    t = Todo()
    t.ok("add", "keep me")
    before = t.text()
    assert t.err("done", "5") == "no item 5"
    assert t.err("remove", "x") == "not an id: x"
    assert t.err("add") == "nothing to add"
    assert t.err("list", "--all") == "unknown option: --all"
    assert t.text() == before


def test_a_corrupt_database_is_an_error():
    t = Todo()
    t.write("not json")
    t.err("list")
    t.err("add", "x")
    t.err("clear-done")
    assert t.text() == "not json"
    assert t.err("done", "abc") == "not an id: abc"
    assert t.err("add") == "nothing to add"
    t.write('{"items": []}')
    t.err("list")


def test_text_round_trips_through_the_file():
    t = Todo()
    text = 'say "hi" \\ and ünïcode 😀'
    assert t.ok("add", text) == f"added 1: {text}"
    assert t.ok("list") == f"[ ] 1 {text}"
    assert t.stored() == (2, [(1, text, False)])


def test_ids_count_up_and_are_never_reused():
    rng = random.Random(11)
    for n in [1, 19] + [rng.randrange(1, 20) for _ in range(18)]:
        t = Todo()
        for k in range(1, n + 1):
            assert t.ok("add", "task", str(k)) == f"added {k}: task {k}"
        expected = []
        for k in range(1, n + 1):
            if k % 2 == 1:
                assert t.ok("remove", str(k)) == f"removed {k}: task {k}"
            else:
                expected.append(f"[ ] {k} task {k}")
        assert t.ok("list") == ("\n".join(expected) if expected else "no items")
        assert t.ok("add", "last") == f"added {n + 1}: last"


def test_the_filters_split_the_list():
    rng = random.Random(12)
    cases = [[], [True], [False]] + [[rng.random() < 0.5 for _ in range(rng.randrange(12))] for _ in range(27)]
    for flags in cases:
        t = Todo()
        done, pending = [], []
        for i, flag in enumerate(flags):
            item_id = i + 1
            t.ok("add", f"item {item_id}")
            if flag:
                t.ok("done", str(item_id))
                done.append(f"[x] {item_id} item {item_id}")
            else:
                pending.append(f"[ ] {item_id} item {item_id}")
        assert t.ok("list", "--done") == ("\n".join(done) if done else "no items")
        assert t.ok("list", "--pending") == ("\n".join(pending) if pending else "no items")
        assert t.ok("clear-done") == f"cleared {len(done)}"
