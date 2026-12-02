```python path=main.py
import json
import os
import sys


class CliError(Exception):
    """A usage or data error; str(error) is the message."""


DIGITS = "0123456789"


def _is_id(text: str) -> bool:
    return len(text) > 0 and all(c in DIGITS for c in text)


def _valid_db(data) -> bool:
    if not isinstance(data, dict):
        return False
    next_id = data.get("next_id")
    items = data.get("items")
    if not isinstance(next_id, int) or isinstance(next_id, bool):
        return False
    if not isinstance(items, list):
        return False
    for item in items:
        if not isinstance(item, dict) or set(item.keys()) != {"id", "text", "done"}:
            return False
        if not isinstance(item["id"], int) or isinstance(item["id"], bool):
            return False
        if not isinstance(item["text"], str):
            return False
        if not isinstance(item["done"], bool):
            return False
    return True


def _load(db_path: str) -> dict:
    if not os.path.exists(db_path):
        return {"next_id": 1, "items": []}
    try:
        with open(db_path, "r", encoding="utf-8") as f:
            data = json.load(f)
    except (OSError, ValueError) as e:
        raise CliError(f"invalid database: {e}") from None
    if not _valid_db(data):
        raise CliError("invalid database")
    return data


def _save(db_path: str, db: dict) -> None:
    with open(db_path, "w", encoding="utf-8") as f:
        json.dump({"next_id": db["next_id"], "items": db["items"]}, f)


def _line(item: dict) -> str:
    mark = "x" if item["done"] else " "
    return f"[{mark}] {item['id']} {item['text']}"


def run(args: list[str], db_path: str) -> str:
    """Runs one todo command against the database file at `db_path` and returns its output; raises CliError."""
    if not args:
        raise CliError("usage: todo <add|list|done|undo|remove|clear-done>")
    cmd, rest = args[0], args[1:]

    if cmd == "add":
        text = " ".join(rest).strip()
        if not text:
            raise CliError("nothing to add")
        db = _load(db_path)
        item_id = db["next_id"]
        db["items"].append({"id": item_id, "text": text, "done": False})
        db["next_id"] = item_id + 1
        _save(db_path, db)
        return f"added {item_id}: {text}"

    if cmd == "list":
        if len(rest) > 1:
            raise CliError("usage: todo list [--pending|--done]")
        if len(rest) == 1 and rest[0] not in ("--pending", "--done"):
            raise CliError(f"unknown option: {rest[0]}")
        db = _load(db_path)
        items = db["items"]
        if rest == ["--pending"]:
            items = [i for i in items if not i["done"]]
        elif rest == ["--done"]:
            items = [i for i in items if i["done"]]
        if not items:
            return "no items"
        return "\n".join(_line(i) for i in items)

    if cmd in ("done", "undo", "remove"):
        if len(rest) != 1:
            raise CliError(f"usage: todo {cmd} ID")
        if not _is_id(rest[0]):
            raise CliError(f"not an id: {rest[0]}")
        item_id = int(rest[0])
        db = _load(db_path)
        found = None
        for item in db["items"]:
            if item["id"] == item_id:
                found = item
                break
        if found is None:
            raise CliError(f"no item {item_id}")
        if cmd == "done":
            found["done"] = True
            out = f"done {item_id}: {found['text']}"
        elif cmd == "undo":
            found["done"] = False
            out = f"undone {item_id}: {found['text']}"
        else:
            db["items"] = [i for i in db["items"] if i is not found]
            out = f"removed {item_id}: {found['text']}"
        _save(db_path, db)
        return out

    if cmd == "clear-done":
        if rest:
            raise CliError("usage: todo clear-done")
        db = _load(db_path)
        kept = [i for i in db["items"] if not i["done"]]
        count = len(db["items"]) - len(kept)
        db["items"] = kept
        _save(db_path, db)
        return f"cleared {count}"

    raise CliError(f"unknown command: {cmd}")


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
