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
    let cmd = args.get(0).ok_or("usage: todo <add|list|done|undo|remove|clear-done>")?
    let rest = args.skip(1)
    match cmd {
        "add" => cmd_add(rest, db_path),
        "list" => cmd_list(rest, db_path),
        "done" => cmd_by_id(verb: cmd, rest: rest, db_path: db_path),
        "undo" => cmd_by_id(verb: cmd, rest: rest, db_path: db_path),
        "remove" => cmd_by_id(verb: cmd, rest: rest, db_path: db_path),
        "clear-done" => cmd_clear_done(rest, db_path),
        other => Err("unknown command: ${other}"),
    }
}

fn main(args: List[String]) -> Result[(), String] uses fs, io {
    let output = run(args, "todo.json")?
    print(output)
    Ok(())
}

fn load_db(path: String) -> Result[Db, String] uses fs {
    if !fs.exists(path) {
        return Ok(Db { next_id: 1, items: [] })
    }
    let text = fs.read_text(path).map_err(fn(e) => "cannot read database: ${e}")?
    let db: Db = json.decode(text).map_err(fn(e) => "invalid database: ${e}")?
    Ok(db)
}

fn save_db(path: String, db: Db) -> Result[(), String] uses fs {
    fs.write_text(path: path, text: json.encode(db)).map_err(fn(e) => "cannot write database: ${e}")
}

fn parse_id(arg: String) -> Result[Int, String] {
    if arg.is_empty() || !arg.chars().all(fn(c) => c.is_digit()) {
        return Err("not an id: ${arg}")
    }
    arg.parse_int().ok_or("not an id: ${arg}")
}

fn cmd_add(words: List[String], db_path: String) -> Result[String, String] uses fs {
    let text = words.join(" ").trim()
    if text.is_empty() {
        return Err("nothing to add")
    }
    var db = load_db(db_path)?
    let id = db.next_id
    db.items.push(Item { id: id, text: text, done: false })
    db.next_id += 1
    save_db(db_path, db)?
    Ok("added ${id}: ${text}")
}

fn cmd_list(opts: List[String], db_path: String) -> Result[String, String] uses fs {
    if opts.len() > 1 {
        return Err("usage: todo list [--pending|--done]")
    }
    let mode = match opts.get(0) {
        None => "all",
        Some("--pending") => "pending",
        Some("--done") => "done",
        Some(other) => return Err("unknown option: ${other}"),
    }
    let db = load_db(db_path)?
    let shown = db.items.filter(fn(i) => mode == "all" || (mode == "pending" && !i.done) || (mode == "done" && i.done))
    if shown.is_empty() {
        return Ok("no items")
    }
    let lines = shown.map(fn(i) => {
        let mark = if i.done { "[x]" } else { "[ ]" }
        "${mark} ${i.id} ${i.text}"
    })
    Ok(lines.join("\n"))
}

fn cmd_by_id(verb: String, rest: List[String], db_path: String) -> Result[String, String] uses fs {
    if rest.len() != 1 {
        return Err("usage: todo ${verb} ID")
    }
    let id = parse_id(rest[0])?
    var db = load_db(db_path)?
    var pos = -1
    for (i, item) in db.items.enumerate() {
        if item.id == id {
            pos = i
        }
    }
    if pos < 0 {
        return Err("no item ${id}")
    }
    let text = db.items[pos].text
    if verb == "remove" {
        db.items.remove_at(pos)
    } else {
        db.items[pos].done = verb == "done"
    }
    save_db(db_path, db)?
    let word = if verb == "done" {
        "done"
    } else if verb == "undo" {
        "undone"
    } else {
        "removed"
    }
    Ok("${word} ${id}: ${text}")
}

fn cmd_clear_done(rest: List[String], db_path: String) -> Result[String, String] uses fs {
    if !rest.is_empty() {
        return Err("usage: todo clear-done")
    }
    var db = load_db(db_path)?
    let before = db.items.len()
    db.items = db.items.filter(fn(i) => !i.done)
    let count = before - db.items.len()
    save_db(db_path, db)?
    Ok("cleared ${count}")
}
```
