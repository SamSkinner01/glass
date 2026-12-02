import json
import os
import sys


class CliError(Exception):
    """A usage or data error; str(error) is the message."""


COMMANDS = "add|list|done|undo|remove|clear-done"


def load(db_path: str) -> dict:
    if not os.path.exists(db_path):
        return {"next_id": 1, "items": []}
    try:
        with open(db_path, encoding="utf-8") as f:
            data = json.load(f)
    except (OSError, ValueError) as e:
        raise CliError(f"bad database: {e}") from None
    if not (isinstance(data, dict) and _is_int(data.get("next_id")) and isinstance(data.get("items"), list)):
        raise CliError("bad database: expected next_id and items")
    items = []
    for item in data["items"]:
        if not (isinstance(item, dict) and _is_int(item.get("id")) and isinstance(item.get("text"), str)
                and isinstance(item.get("done"), bool)):
            raise CliError("bad database: expected id, text and done in every item")
        items.append({"id": item["id"], "text": item["text"], "done": item["done"]})
    return {"next_id": data["next_id"], "items": items}


def _is_int(value) -> bool:
    return isinstance(value, int) and not isinstance(value, bool)


def save(db_path: str, db: dict) -> None:
    with open(db_path, "w", encoding="utf-8") as f:
        json.dump(db, f)


def parse_id(command: str, rest: list[str]) -> int:
    if len(rest) != 1:
        raise CliError(f"usage: todo {command} ID")
    text = rest[0]
    if not text or not all(c in "0123456789" for c in text):
        raise CliError(f"not an id: {text}")
    return int(text)


def find(db: dict, item_id: int) -> dict:
    for item in db["items"]:
        if item["id"] == item_id:
            return item
    raise CliError(f"no item {item_id}")


def run(args: list[str], db_path: str) -> str:
    """Runs one todo command against the database file at `db_path`; raises CliError."""
    if not args:
        raise CliError(f"usage: todo <{COMMANDS}>")
    command, rest = args[0], args[1:]
    if command == "add":
        text = " ".join(rest).strip()
        if not text:
            raise CliError("nothing to add")
        db = load(db_path)
        item = {"id": db["next_id"], "text": text, "done": False}
        db["items"].append(item)
        db["next_id"] += 1
        save(db_path, db)
        return f"added {item['id']}: {text}"
    if command == "list":
        if len(rest) > 1:
            raise CliError("usage: todo list [--pending|--done]")
        want = None
        if rest:
            if rest[0] not in ("--pending", "--done"):
                raise CliError(f"unknown option: {rest[0]}")
            want = rest[0] == "--done"
        db = load(db_path)
        lines = [
            f"[{'x' if item['done'] else ' '}] {item['id']} {item['text']}"
            for item in db["items"]
            if want is None or item["done"] == want
        ]
        return "\n".join(lines) if lines else "no items"
    if command in ("done", "undo", "remove"):
        item_id = parse_id(command, rest)
        db = load(db_path)
        item = find(db, item_id)
        if command == "remove":
            db["items"].remove(item)
            verb = "removed"
        else:
            item["done"] = command == "done"
            verb = "done" if command == "done" else "undone"
        save(db_path, db)
        return f"{verb} {item_id}: {item['text']}"
    if command == "clear-done":
        if rest:
            raise CliError("usage: todo clear-done")
        db = load(db_path)
        before = len(db["items"])
        db["items"] = [item for item in db["items"] if not item["done"]]
        save(db_path, db)
        return f"cleared {before - len(db['items'])}"
    raise CliError(f"unknown command: {command}")


def main() -> int:
    try:
        print(run(sys.argv[1:], "todo.json"))
    except CliError as e:
        print(f"error: {e}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
