# Add renaming to the inventory tool

The package below reads stock commands from standard input, one per line, applies them to an inventory and prints the history and the final stock. It is split across five modules:

- `commands.py`: the command dataclasses `Add(sku, qty)`, `Remove(sku, qty)`, `Delete(sku)`, the `Command` union and `describe(command) -> str`.
- `parse.py`: `parse_command(line) -> Command`, which raises `ValueError`, plus `valid_sku` and `MAX_QTY`.
- `store.py`: the `StoreError` exception, `apply(stock, command) -> dict[str, int]`, which returns a new dict and raises `StoreError`, and `explain(error) -> str`.
- `session.py`: `Session` and `process(lines) -> Session`, which parses and applies each non-blank line and raises `ValueError("line N: message")` for the first failure.
- `main.py`: the entry point.

Add a command that renames a SKU, keeping its quantity.

## What to change

1. Add a frozen dataclass `Rename` with string fields `old` and `new` to `commands.py`, and add it to the `Command` union. `describe` returns `"rename A-1 to B-2"` for `Rename(old="A-1", new="B-2")`.
2. `parse_command` accepts `rename OLD NEW` (words separated by any whitespace, like the other commands) and returns `Rename(old=OLD, new=NEW)`. It raises `ValueError` with exactly these messages, checked in this order:
   - ``"`rename` takes 2 arguments, got N"`` when there aren't exactly two words after `rename` (N is how many there were).
   - ``"invalid SKU `X`"`` for the first of OLD and NEW that isn't a valid SKU (the existing rule, `valid_sku`).
   - ``"`rename` needs two different SKUs"`` when OLD and NEW are the same.
3. Add a new `StoreError` kind, `"exists"`, raised as `StoreError("exists", sku)`. `explain` returns ``"SKU `B-2` already exists"`` for `StoreError("exists", "B-2")`.
4. `apply` with `Rename(old, new)` returns the stock with the entry for `old` removed and an entry for `new` holding the same quantity (also when it is 0); the other entries are unchanged. It raises, checking in this order: `StoreError("unknown_sku", old)` when `old` isn't in the stock, then `StoreError("exists", new)` when `new` already is.

Keep every existing behavior and signature as it is. `process` and `main` need no change: a failing rename is reported like any other failure, for example ``"line 3: SKU `B-2` already exists"``. The hidden tests call `parse_command`, `describe`, `apply`, `explain` and `process`, and import `Add`, `Remove`, `Delete` and `Rename` from `commands`, `StoreError` from `store` and `Session` from `session`.

Reply with every file you change, in full.
