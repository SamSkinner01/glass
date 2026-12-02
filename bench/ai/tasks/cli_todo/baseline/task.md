# A to-do list tool

Write the Python module `main.py`: a command-line to-do list that keeps its items in a JSON database file. Its logic lives in `run`, which the hidden tests call directly, and `main` connects it to the command line.

## What to implement

```python
class CliError(Exception):
    """A usage or data error; str(error) is the message."""


def run(args: list[str], db_path: str) -> str:
    """Runs one todo command against the database file at `db_path` and returns its output; raises CliError."""


def main() -> int:
    """Calls run with sys.argv[1:] and "todo.json", prints the output; returns the exit status."""


if __name__ == "__main__":
    sys.exit(main())
```

Include the `CliError` class exactly as shown. On a `CliError`, `main` prints `error: MESSAGE` to stderr and returns 1.

## The database file

The file at `db_path` holds one JSON object:

```json
{"next_id": 3, "items": [{"id": 1, "text": "buy milk", "done": false}, {"id": 2, "text": "call mom", "done": true}]}
```

- `next_id` is the id the next added item gets; `items` holds the items in the order they were added, each with exactly the keys `id` (int), `text` (str) and `done` (bool).
- When the file doesn't exist, the database is empty with `next_id` 1.
- Read it with a JSON decoder: the tests may write the file themselves with other whitespace or key order. Write it as JSON in this shape, with any formatting (the `json` module will do).
- If the file exists but isn't valid JSON of this shape, the command raises `CliError` (message of your choice) and the file is left as it is. Every command that reads the database checks the whole shape, `list` included: `{"items": []}` (no `next_id`) is an error too.

## Commands

`args[0]` is the command; the rest are its arguments. Every output and error message below is exact. `N` is an item's id, written as a plain decimal number.

| Command | Does | Output |
|---|---|---|
| `add WORDS...` | Adds a new pending item with id `next_id`, then increments `next_id`. The text is the words joined with single spaces, with leading and trailing whitespace trimmed (inner spacing is kept: `add "  call   mom  "` adds `call   mom`). | `added N: TEXT` |
| `list` | Lists every item in stored order, one per line, joined with `\n` (no trailing newline): `[ ] N TEXT` for a pending item, `[x] N TEXT` for a done one. | the lines, or `no items` if none are listed |
| `list --pending` / `list --done` | Lists only the pending / done items, the same way. | the lines, or `no items` |
| `done ID` | Marks the item done (already done is fine). | `done N: TEXT` |
| `undo ID` | Marks the item pending (already pending is fine). | `undone N: TEXT` |
| `remove ID` | Deletes the item. | `removed N: TEXT` |
| `clear-done` | Deletes every done item. | `cleared COUNT` (how many were deleted, possibly 0) |

- Ids are never reused: `next_id` only grows, even after items are removed.
- An `ID` argument is one or more ASCII digits (leading zeros are allowed: `09` means 9).
- `list` never writes the file (so listing a missing database leaves it missing). Every other successful command writes the updated database. A command that fails never writes the file.

## Errors

Raise `CliError` with exactly these messages:

| Situation | Message |
|---|---|
| no arguments at all | `usage: todo <add|list|done|undo|remove|clear-done>` |
| an unknown command (commands are case-sensitive) | `unknown command: CMD` |
| `add` with no words, or only whitespace | `nothing to add` |
| `done`, `undo` or `remove` without exactly one argument | `usage: todo CMD ID` (such as `usage: todo remove ID`) |
| an `ID` that isn't one or more ASCII digits (`abc`, `-1`, `+1`, the empty string) | `not an id: ARG` (ARG exactly as given) |
| no item has that id | `no item N` (N as a number: `007` gives `no item 7`) |
| `list` with more than one argument | `usage: todo list [--pending|--done]` |
| `list` with one argument other than `--pending` or `--done` | `unknown option: ARG` |
| `clear-done` with any argument | `usage: todo clear-done` |

The arguments are checked before the database is read: `done abc` is `not an id: abc` and `add` with no words is `nothing to add` even when the database file is invalid.
