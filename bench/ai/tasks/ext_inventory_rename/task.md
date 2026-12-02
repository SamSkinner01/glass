# Add renaming to the inventory tool

The package below reads stock commands from standard input, one per line, applies them to an inventory and prints the history and the final stock. It is split across five modules:

- `src/commands.gls`: the `Command` enum and `describe(command: Command) -> String`.
- `src/parse.gls`: `parse_command(line: String) -> Result[Command, String]`, `valid_sku` and `MAX_QTY`.
- `src/store.gls`: the `StoreError` enum, `apply(stock: Map[String, Int], command: Command) -> Result[Map[String, Int], StoreError]` and `explain(error: StoreError) -> String`.
- `src/session.gls`: `Session` and `process(lines: List[String]) -> Result[Session, String]`, which parses and applies each non-blank line and reports the first failure as `"line N: message"`.
- `src/main.gls`: the entry point.

Add a command that renames a SKU, keeping its quantity.

## What to change

1. Add the variant `Rename(from: String, to: String)` to `Command` in `src/commands.gls`. `describe` returns `"rename A-1 to B-2"` for `Command.Rename(from: "A-1", to: "B-2")`.
2. `parse_command` accepts `rename OLD NEW` (words separated by any whitespace, like the other commands) and returns `Command.Rename(from: OLD, to: NEW)`. Its errors, checked in this order, are exactly:
   - ``"`rename` takes 2 arguments, got N"`` when there aren't exactly two words after `rename` (N is how many there were).
   - ``"invalid SKU `X`"`` for the first of OLD and NEW that isn't a valid SKU (the existing rule, `valid_sku`).
   - ``"`rename` needs two different SKUs"`` when OLD and NEW are the same.
3. Add the variant `Exists(sku: String)` to `StoreError` in `src/store.gls`. `explain` returns ``"SKU `B-2` already exists"`` for `StoreError.Exists(sku: "B-2")`.
4. `apply` with `Command.Rename(from, to)` returns the stock with the entry for `from` removed and an entry for `to` holding the same quantity (also when it is 0); the other entries are unchanged. Its errors, checked in this order: `StoreError.UnknownSku(sku: from)` when `from` isn't in the stock, then `StoreError.Exists(sku: to)` when `to` already is.

Keep every existing behavior and signature as it is. `process` and `main` need no change: a failing rename is reported like any other failure, for example ``"line 3: SKU `B-2` already exists"``. The hidden tests call `parse_command`, `describe`, `apply`, `explain` and `process`. No capabilities are needed beyond `io`, which `main` already declares.

Reply with every file you change, in full.
