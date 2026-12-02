import random

from commands import Add, Delete, Remove, Rename, describe
from parse import parse_command
from session import Session, process
from store import StoreError, apply, explain


def parse_error(line):
    try:
        value = parse_command(line)
    except ValueError as e:
        return str(e)
    raise AssertionError(f"parse_command({line!r}) returned {value!r} instead of raising")


def store_error(stock, command):
    try:
        value = apply(stock, command)
    except StoreError as e:
        return (e.kind, e.sku, e.have, e.want)
    raise AssertionError(f"apply({stock!r}, {command!r}) returned {value!r} instead of raising")


def process_error(lines):
    try:
        value = process(lines)
    except ValueError as e:
        return str(e)
    raise AssertionError(f"process({lines!r}) returned {value!r} instead of raising")


def test_existing_commands_still_parse():
    assert parse_command("add A-1 5") == Add(sku="A-1", qty=5)
    assert parse_command("  remove   B-2   3  ") == Remove(sku="B-2", qty=3)
    assert parse_command("delete C-3") == Delete(sku="C-3")
    assert parse_command("add Z9 1000000") == Add(sku="Z9", qty=1000000)


def test_existing_parse_errors():
    assert parse_error("") == "empty command"
    assert parse_error("   ") == "empty command"
    assert parse_error("move A-1") == "unknown command `move`"
    assert parse_error("ADD A-1 5") == "unknown command `ADD`"
    assert parse_error("add A-1") == "`add` takes 2 arguments, got 1"
    assert parse_error("remove A-1 1 2") == "`remove` takes 2 arguments, got 3"
    assert parse_error("delete") == "`delete` takes 1 argument, got 0"
    assert parse_error("add a-1 5") == "invalid SKU `a-1`"
    assert parse_error("add 1A 5") == "invalid SKU `1A`"
    for bad in ["0", "-3", "2.5", "1000001", "five"]:
        assert parse_error(f"add A-1 {bad}") == f"quantity must be a whole number from 1 to 1000000, got `{bad}`"


def test_parse_rename():
    assert parse_command("rename A-1 B-2") == Rename(old="A-1", new="B-2")
    assert parse_command("  rename   A-1   B-2 ") == Rename(old="A-1", new="B-2")


def test_rename_parse_errors():
    assert parse_error("rename A-1") == "`rename` takes 2 arguments, got 1"
    assert parse_error("rename") == "`rename` takes 2 arguments, got 0"
    assert parse_error("rename A-1 B-2 C-3") == "`rename` takes 2 arguments, got 3"
    assert parse_error("rename a-1 B-2") == "invalid SKU `a-1`"
    assert parse_error("rename A-1 b") == "invalid SKU `b`"
    assert parse_error("rename x y") == "invalid SKU `x`"
    assert parse_error("rename A-1 A-1") == "`rename` needs two different SKUs"


def test_describe():
    assert describe(Add(sku="A-1", qty=5)) == "add 5 x A-1"
    assert describe(Remove(sku="A-1", qty=2)) == "remove 2 x A-1"
    assert describe(Delete(sku="A-1")) == "delete A-1"
    assert describe(Rename(old="A-1", new="B-2")) == "rename A-1 to B-2"


def test_existing_commands_still_apply():
    stock = {"A-1": 5}
    assert apply(stock, Add(sku="A-1", qty=2)) == {"A-1": 7}
    assert apply(stock, Add(sku="B-2", qty=1)) == {"A-1": 5, "B-2": 1}
    assert apply(stock, Remove(sku="A-1", qty=5)) == {"A-1": 0}
    assert apply(stock, Delete(sku="A-1")) == {}
    assert store_error(stock, Remove(sku="A-1", qty=6)) == ("not_enough", "A-1", 5, 6)
    assert store_error(stock, Remove(sku="Z-9", qty=1)) == ("unknown_sku", "Z-9", None, None)
    assert store_error(stock, Delete(sku="Z-9")) == ("unknown_sku", "Z-9", None, None)


def test_apply_rename():
    stock = {"A-1": 5, "C-3": 2}
    assert apply(stock, Rename(old="A-1", new="B-2")) == {"B-2": 5, "C-3": 2}
    assert apply({"A-1": 0}, Rename(old="A-1", new="B-2")) == {"B-2": 0}
    assert store_error(stock, Rename(old="Z-9", new="B-2")) == ("unknown_sku", "Z-9", None, None)
    assert store_error(stock, Rename(old="A-1", new="C-3")) == ("exists", "C-3", None, None)
    assert store_error(stock, Rename(old="Z-9", new="C-3")) == ("unknown_sku", "Z-9", None, None)


def test_explain():
    assert explain(StoreError("unknown_sku", "A-1")) == "unknown SKU `A-1`"
    assert explain(StoreError("not_enough", "A-1", have=2, want=5)) == "not enough `A-1`: have 2, want 5"
    assert explain(StoreError("exists", "B-2")) == "SKU `B-2` already exists"


def test_process_with_renames():
    lines = ["add A-1 5", "", "add B-2 3", "rename A-1 C-3", "remove C-3 2"]
    assert process(lines) == Session(
        stock={"B-2": 3, "C-3": 3},
        history=["add 5 x A-1", "add 3 x B-2", "rename A-1 to C-3", "remove 2 x C-3"],
    )
    assert process_error(["add A-1 5", "add B-2 1", "rename A-1 B-2"]) == "line 3: SKU `B-2` already exists"
    assert process_error(["add A-1 5", "rename A-1"]) == "line 2: `rename` takes 2 arguments, got 1"
    assert process_error(["", "remove A-1 1"]) == "line 2: unknown SKU `A-1`"


def test_rename_moves_the_whole_quantity():
    rng = random.Random(7)
    cases = [(0, 0), (999, 999), (1, 0)] + [(rng.randrange(1000), rng.randrange(1000)) for _ in range(97)]
    for q1, q2 in cases:
        stock = {"A-1": q1, "C-3": q2}
        renamed = apply(stock, Rename(old="A-1", new="B-2"))
        assert renamed == {"B-2": q1, "C-3": q2}
        assert apply(renamed, Rename(old="B-2", new="A-1")) == stock
