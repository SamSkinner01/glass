The compiler reports an unused import, so I removed `use std.io`. `main` still needs `io` for `print`, and that is declared in its signature.

```glass path=src/main.gls
use std.fs
use std.json

/// One to-do item.
struct Item {
    id: Int,
    text: String,
    done: Bool,
}

/// The whole database file.
struct Db {
    next_id: Int,
    items: List[Item],
}

/// Runs one todo command against the database file at `db_path` and returns its output.
pub fn run(args: List[String], db_path: String) -> Result[String, String] uses fs {
    if args.is_empty() {
        return Err("usage: todo <add|list|done|undo|remove|clear-done>")
    }
    let command = args[0]
    let rest = args.skip(1)
    match command {
        "add" => add_item(words: rest, db_path: db_path),
        "list" => list_items(args: rest, db_path: db_path),
        "done" => {
            let id = one_id(command: command, args: rest)?
            set_done(db_path: db_path, id: id, done: true, verb: "done")
        },
        "undo" => {
            let id = one_id(command: command, args: rest)?
            set_done(db_path: db_path, id: id, done: false, verb: "undone")
        },
        "remove" => {
            let id = one_id(command: command, args: rest)?
            remove_item(db_path: db_path, id: id)
        },
        "clear-done" => clear_done(args: rest, db_path: db_path),
        other => Err("unknown command: ${other}"),
    }
}

fn main(args: List[String]) -> Result[(), String] uses fs, io {
    let output = run(args: args, db_path: "todo.json")?
    print(output)
    Ok(())
}

fn add_item(words: List[String], db_path: String) -> Result[String, String] uses fs {
    let text = words.join(sep: " ").trim()
    if text.is_empty() {
        return Err("nothing to add")
    }
    let db = read_db(path: db_path)?
    let id = db.next_id
    let items = db.items + [Item { id: id, text: text, done: false }]
    write_db(path: db_path, db: Db { next_id: id + 1, items: items })?
    Ok("added ${id}: ${text}")
}

fn list_items(args: List[String], db_path: String) -> Result[String, String] uses fs {
    if args.len() > 1 {
        return Err("usage: todo list [--pending|--done]")
    }
    var mode = "all"
    if args.len() == 1 {
        if args[0] == "--pending" {
            mode = "pending"
        } else if args[0] == "--done" {
            mode = "done"
        } else {
            return Err("unknown option: ${args[0]}")
        }
    }
    let db = read_db(path: db_path)?
    let shown = db.items.filter(fn(item) => wanted(item: item, mode: mode))
    let lines = shown.map(fn(item) => format_item(item: item))
    if lines.is_empty() {
        return Ok("no items")
    }
    Ok(lines.join(sep: "\n"))
}

fn one_id(command: String, args: List[String]) -> Result[Int, String] {
    if args.len() != 1 {
        return Err("usage: todo ${command} ID")
    }
    parse_id(text: args[0])
}

fn parse_id(text: String) -> Result[Int, String] {
    let message = "not an id: ${text}"
    if text.is_empty() || !text.chars().all(fn(c) => c.is_digit()) {
        return Err(message)
    }
    text.parse_int().ok_or(message)
}

fn set_done(db_path: String, id: Int, done: Bool, verb: String) -> Result[String, String] uses fs {
    let db = read_db(path: db_path)?
    match db.items.find(fn(item) => item.id == id) {
        None => Err("no item ${id}"),
        Some(found) => {
            let items = db.items.map(fn(item) => mark(item: item, id: id, done: done))
            write_db(path: db_path, db: Db { next_id: db.next_id, items: items })?
            Ok("${verb} ${id}: ${found.text}")
        },
    }
}

fn remove_item(db_path: String, id: Int) -> Result[String, String] uses fs {
    let db = read_db(path: db_path)?
    match db.items.find(fn(item) => item.id == id) {
        None => Err("no item ${id}"),
        Some(found) => {
            let items = db.items.filter(fn(item) => item.id != id)
            write_db(path: db_path, db: Db { next_id: db.next_id, items: items })?
            Ok("removed ${id}: ${found.text}")
        },
    }
}

fn clear_done(args: List[String], db_path: String) -> Result[String, String] uses fs {
    if !args.is_empty() {
        return Err("usage: todo clear-done")
    }
    let db = read_db(path: db_path)?
    let kept = db.items.filter(fn(item) => !item.done)
    let count = db.items.len() - kept.len()
    write_db(path: db_path, db: Db { next_id: db.next_id, items: kept })?
    Ok("cleared ${count}")
}

fn read_db(path: String) -> Result[Db, String] uses fs {
    if !fs.exists(path) {
        return Ok(Db { next_id: 1, items: [] })
    }
    let text = fs.read_text(path).map_err(fn(e) => "cannot read ${path}: ${e}")?
    let db: Db = json.decode(text: text).map_err(fn(e) => "invalid database ${path}: ${e}")?
    Ok(db)
}

fn write_db(path: String, db: Db) -> Result[(), String] uses fs {
    let text = json.encode(value: db)
    fs.write_text(path: path, text: text).map_err(fn(e) => "cannot write ${path}: ${e}")
}

fn mark(item: Item, id: Int, done: Bool) -> Item {
    if item.id != id {
        return item
    }
    Item { id: item.id, text: item.text, done: done }
}

fn wanted(item: Item, mode: String) -> Bool {
    if mode == "pending" {
        !item.done
    } else if mode == "done" {
        item.done
    } else {
        true
    }
}

fn format_item(item: Item) -> String {
    let status = if item.done { "[x]" } else { "[ ]" }
    "${status} ${item.id} ${item.text}"
}
```
