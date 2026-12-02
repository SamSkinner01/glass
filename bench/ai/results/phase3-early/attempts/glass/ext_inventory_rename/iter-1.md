```glass path=src/commands.gls
/// One stock command, as read from a line of input.
pub enum Command {
    Add(sku: String, qty: Int),
    Remove(sku: String, qty: Int),
    Delete(sku: String),
    Rename(from: String, to: String),
}

/// A one-line description for the history log: "add 5 x A-1", "remove 2 x A-1", "delete A-1",
/// "rename A-1 to B-2".
pub fn describe(command: Command) -> String {
    match command {
        Command.Add(sku, qty) => "add ${qty} x ${sku}",
        Command.Remove(sku, qty) => "remove ${qty} x ${sku}",
        Command.Delete(sku) => "delete ${sku}",
        Command.Rename(from, to) => "rename ${from} to ${to}",
    }
}
```

```glass path=src/parse.gls
use commands.{Command}

/// The largest quantity a single command may name.
pub const MAX_QTY: Int = 1000000

/// A SKU is an uppercase ASCII letter followed by uppercase ASCII letters, digits and `-`.
pub fn valid_sku(text: String) -> Bool {
    let chars = text.chars()
    if chars.is_empty() || !is_upper_ascii(chars[0]) {
        return false
    }
    chars.all(fn(c) => is_upper_ascii(c) || c.is_digit() || c == '-')
}

/// Parses "add SKU QTY", "remove SKU QTY", "delete SKU" or "rename OLD NEW".
pub fn parse_command(line: String) -> Result[Command, String] {
    let words = line.split_whitespace()
    if words.is_empty() {
        return Err("empty command")
    }
    let verb = words[0]
    let args = words.skip(1)
    match verb {
        "add" => {
            let (sku, qty) = sku_and_quantity(verb, args: args)?
            Ok(Command.Add(sku: sku, qty: qty))
        },
        "remove" => {
            let (sku, qty) = sku_and_quantity(verb, args: args)?
            Ok(Command.Remove(sku: sku, qty: qty))
        },
        "delete" => {
            if args.len() != 1 {
                return Err("`delete` takes 1 argument, got ${args.len()}")
            }
            Ok(Command.Delete(sku: sku(args[0])?))
        },
        "rename" => {
            if args.len() != 2 {
                return Err("`rename` takes 2 arguments, got ${args.len()}")
            }
            let old_sku = sku(args[0])?
            let new_sku = sku(args[1])?
            if old_sku == new_sku {
                return Err("`rename` needs two different SKUs")
            }
            Ok(Command.Rename(from: old_sku, to: new_sku))
        },
        other => Err("unknown command `${other}`"),
    }
}

fn is_upper_ascii(c: Char) -> Bool {
    c >= 'A' && c <= 'Z'
}

fn sku_and_quantity(verb: String, args: List[String]) -> Result[(String, Int), String] {
    if args.len() != 2 {
        return Err("`${verb}` takes 2 arguments, got ${args.len()}")
    }
    Ok((sku(args[0])?, quantity(args[1])?))
}

fn sku(text: String) -> Result[String, String] {
    if !valid_sku(text) {
        return Err("invalid SKU `${text}`")
    }
    Ok(text)
}

fn quantity(text: String) -> Result[Int, String] {
    let message = "quantity must be a whole number from 1 to ${MAX_QTY}, got `${text}`"
    if text.is_empty() || text.len() > 7 || !text.chars().all(fn(c) => c.is_digit()) {
        return Err(message)
    }
    let qty = text.parse_int().ok_or(message)?
    if qty < 1 || qty > MAX_QTY {
        return Err(message)
    }
    Ok(qty)
}
```

```glass path=src/store.gls
use commands.{Command}

/// Why a command couldn't be applied to the stock.
pub enum StoreError {
    UnknownSku(sku: String),
    NotEnough(sku: String, have: Int, want: Int),
    Exists(sku: String),
}

/// Applies a command to the stock (SKU to quantity) and returns the new stock.
pub fn apply(stock: Map[String, Int], command: Command) -> Result[Map[String, Int], StoreError] {
    var out = stock
    match command {
        Command.Add(sku, qty) => {
            out.update(key: sku, default: 0, fn(n) => n + qty)
        },
        Command.Remove(sku, qty) => {
            let have = quantity_of(stock, sku: sku)?
            if have < qty {
                return Err(StoreError.NotEnough(sku: sku, have: have, want: qty))
            }
            out[sku] = have - qty
        },
        Command.Delete(sku) => {
            let _ = quantity_of(stock, sku: sku)?
            out.remove(sku)
        },
        Command.Rename(from, to) => {
            let qty = quantity_of(stock, sku: from)?
            if stock.contains_key(to) {
                return Err(StoreError.Exists(sku: to))
            }
            out.remove(from)
            out[to] = qty
        },
    }
    Ok(out)
}

/// A message for people: "unknown SKU `A-1`" or "not enough `A-1`: have 2, want 5".
pub fn explain(error: StoreError) -> String {
    match error {
        StoreError.UnknownSku(sku) => "unknown SKU `${sku}`",
        StoreError.NotEnough(sku, have, want) => "not enough `${sku}`: have ${have}, want ${want}",
        StoreError.Exists(sku) => "SKU `${sku}` already exists",
    }
}

fn quantity_of(stock: Map[String, Int], sku: String) -> Result[Int, StoreError] {
    stock.get(sku).ok_or(StoreError.UnknownSku(sku: sku))
}
```
