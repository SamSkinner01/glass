# 9. Modules and packages

## Files are modules

```
report_tool/
  glass.toml
  glass.lock
  src/
    main.gls            module `main`
    models.gls          module `models`
    export/
      csv.gls           module `export.csv`
      html.gls          module `export.html`
```

A module's name is its path under `src/`. There's nothing else to configure.

## `pub`

Items are private to their file unless they're marked `pub`:

```glass
// src/models.gls

/// One customer order.
pub struct Order {
    id: Int,
    total_cents: Int,
}

/// Total revenue in cents.
pub fn revenue(orders: List[Order]) -> Int {
    orders.map(fn(o) => o.total_cents).sum()
}

fn is_large(order: Order) -> Bool {
    order.total_cents > 100_000
}
```

## `use`

```glass
use models.{Order, revenue}       // specific items
use export.csv                     // a module: call it as csv.write(...)
use std.json
use std.fs.{read_text}
```

- **Every name has a visible source.** Every name in a file is either defined in that file or comes from one of its `use` lines. There are no wildcard imports.
- **`as` is for resolving clashes:** `use export.csv.{write as write_csv}`.
- **Order doesn't matter.** Items in a file can appear in any order.
- **No cycles.** Modules can't import each other in a loop. The error shows the cycle.

## `glass.toml`

```toml
[package]
name = "report_tool"
language = "0.1"

[dependencies]
shared = { path = "../shared" }
textkit = { git = "https://github.com/example/textkit", rev = "9fceb02d0ae598e95dc970b74767f19372d61af8", effects = [] }
```

- **`path`** points at another package on disk.
- **`git` dependencies** are pinned to a full 40-character commit hash. Branches, tags and version ranges aren't allowed, because they can change under you. You don't type the hash yourself: `glass add` looks it up (below).
- **`effects`** says what the dependency's own code may do, and it's required for git dependencies. With `effects = []`, the library must be pure. If a new commit of a "string utilities" package suddenly opens network connections, your build fails. Effects that come from functions *you* pass into the library don't count, and the library decides how to call them: hand it `fs.read_text` and it chooses which path to read. Those effects appear in your signatures, not the library's.
- **The key is the import name.** With the file above, you write `use textkit.wrap`.

## Adding a dependency

```sh
glass add https://github.com/example/textkit@v1.2
```

`glass add` takes a tag, branch or commit. It looks up the full commit hash, downloads the code, works out which effects the library's own code uses, and writes the `[dependencies]` line. Review the `effects` list it proposes before you commit: that list is the library's permission slip.

## Fetching

```sh
glass fetch
```

- **`add` and `fetch` are the only commands that use the network.** `fetch` downloads dependencies into a shared cache and writes `glass.lock`, which records a content hash for each one. Commit `glass.lock`.
- **Everything else works offline.** Other commands fail with a clear message if a dependency is missing, or if its files no longer match the recorded hash.
- **Version conflicts.** If two of your dependencies want different commits of the same repository, the build stops and shows both. Pick one by adding that repository to your own `[dependencies]`.
- **No install-time code.** Dependencies never run code when they're fetched or built. There are no build scripts and no install hooks.

Next, [a tour of the standard library](10-standard-library.md).
