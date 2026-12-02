```python path=main.py
import json
import os
import re
import sys


class CliError(Exception):
    """A usage or data error; str(error) is the message."""


USAGE = "usage: todo <add|list|done|undo|remove|clear-done>"
COMMANDS = ("add", "list", "done", "undo", "remove", "clear-done")
ID_RE = re.compile(r"[0-9]+")


def _load(db_path: str) -> dict:
    if not os.path.exists(db_path):
        return {"next_id": 1, "items": []}
    try:
        with open(db_path, encoding="utf-8") as f:
            data = json.load(f)
    except (OSError, ValueError) as e:
        raise CliError(f"invalid database: {e}") from None
    if not isinstance(data, dict) or set(data.keys()) != {"next_id", "items"}:
        raise CliError("invalid database: wrong shape")
    next_id = data["next_id"]
    items = data["items"]
    if not isinstance(next_id, int) or isinstance(next_id, bool) or not isinstance(items, list):
        raise CliError("invalid database: wrong shape")
    for item in items:
        if not isinstance(item, dict) or set(item.keys()) != {"id", "text", "done"}:
            raise CliError("invalid database: wrong item shape")
        if not isinstance(item["id"], int) or isinstance(item["id"], bool) \
                or not isinstance(item["text"], str) or not isinstance(item["done"], bool):
            raise CliError("invalid database: wrong item shape")
    return data


def _save(db_path: str, data: dict) -> None:
    with open(db_path, "w", encoding="utf-8") as f:
        json.dump(data, f)


def _format(item: dict) -> str:
    mark = "[x]" if item["done"] else "[ ]"
    return f"{mark} {item['id']} {item['text']}"


def _parse_id(arg: str) -> int:
    if not ID_RE.fullmatch(arg):
        raise CliError(f"not an id: {arg}")
    return int(arg)


def _find(data: dict, n: int) -> dict:
    for item in data["items"]:
        if item["id"] == n:
            return item
    raise CliError(f"no item {n}")


def run(args: list[str], db_path: str) -> str:
    """Runs one todo command against the database file at `db_path` and returns its output; raises CliError."""
    if not args:
        raise CliError(USAGE)
    cmd, rest = args[0], args[1:]
    if cmd not in COMMANDS:
        raise CliError(f"unknown command: {cmd}")

    # Argument checks come before the database is read.
    if cmd == "add":
        text = " ".join(rest).strip()
        if not text:
            raise CliError("nothing to add")
    elif cmd in ("done", "undo", "remove"):
        if len(rest) != 1:
            raise CliError(f"usage: todo {cmd} ID")
        n = _parse_id(rest[0])
    elif cmd == "list":
        if len(rest) > 1:
            raise CliError("usage: todo list [--pending|--done]")
        if rest and rest[0] not in ("--pending", "--done"):
            raise CliError(f"unknown option: {rest[0]}")
    elif cmd == "clear-done":
        if rest:
            raise CliError("usage: todo clear-done")

    data = _load(db_path)

    if cmd == "list":
        items = data["items"]
        if rest == ["--pending"]:
            items = [i for i in items if not i["done"]]
        elif rest == ["--done"]:
            items = [i for i in items if i["done"]]
        if not items:
            return "no items"
        return "\n".join(_format(i) for i in items)

    if cmd == "add":
        item = {"id": data["next_id"], "text": text, "done": False}
        data["items"].append(item)
        data["next_id"] += 1
        _save(db_path, data)
        return f"added {item['id']}: {text}"

    if cmd in ("done", "undo", "remove"):
        item = _find(data, n)
        if cmd == "done":
            item["done"] = True
            _save(db_path, data)
            return f"done {n}: {item['text']}"
        if cmd == "undo":
            item["done"] = False
            _save(db_path, data)
            return f"undone {n}: {item['text']}"
        data["items"] = [i for i in data["items"] if i["id"] != n]
        _save(db_path, data)
        return f"removed {n}: {item['text']}"

    # clear-done
    before = len(data["items"])
    data["items"] = [i for i in data["items"] if not i["done"]]
    removed = before - len(data["items"])
    _save(db_path, data)
    return f"cleared {removed}"


def main() -> int:
    """Calls run with sys.argv[1:] and "todo.json", prints the output; returns the exit status."""
    try:
        output = run(sys.argv[1:], "todo.json")
    except CliError as e:
        print(f"error: {e}", file=sys.stderr)
        return 1
    print(output)
    return 0


if __name__ == "__main__":
    sys.exit(main())
```
