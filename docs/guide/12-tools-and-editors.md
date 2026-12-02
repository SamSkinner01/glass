# 12. Tools and editor setup

## The `glass` command

| Command | What it does |
|---|---|
| `glass new NAME` | create a package |
| `glass check [PATH] [--fix] [--strict] [--allow ...]` | type-check without running; `--fix` applies fixes the compiler is sure of; `--strict` turns warnings into errors; `--allow` warns about grants a child process could exceed |
| `glass run [FILE] [--allow ...] [--seed N] [--native] [-- ARGS]` | run on the VM, which starts instantly; `--native` compiles to machine code first |
| `glass test [PATH] [--filter TEXT] [--seed N] [--timeout-ms N] [--allow ...] [--native]` | run tests; a test over 10 s fails (T0004) |
| `glass fmt [--check]` | format code; `--check` only reports (for CI) |
| `glass build [--release] [--allow ...] [-o OUT]` | build a native executable |
| `glass add URL@REF` | add a git dependency, pinned to its full commit hash |
| `glass fetch` | download dependencies |
| `glass outline PATH` or `glass outline std.MODULE` | signatures, docs, effects and contracts, without bodies |
| `glass find NAME` | where something is defined and used |
| `glass explain CODE` | a longer explanation of an error code |
| `glass lsp` | run the language server (your editor starts it) |
| `glass spec` | print the language reference and the standard library listing |

Add `--json` to any command for machine-readable output.

**Running and building:**
- **`glass run` and `glass test`** use Glass's bytecode VM, so they start instantly. Add `--native` when you want full speed, such as for a big data job.
- **`glass build`** compiles a native executable with LLVM. Dev builds keep extra debugging detail, such as argument values in stack traces.
- **Release builds** (`--release`) optimize fully, check only `requires` contracts and struct invariants, and refuse to compile leftover `dbg` calls.

## VS Code and VSCodium

The extension in `editors/vscode/` gives you:
- **Completion:** methods after `.`, argument names, `use` paths, missing `match` cases
- **Hover:** signatures, docs, effects and contracts for any name, and the type of any expression
- **Signature help** while you type arguments, including which ones need names
- **Inlay hints** that show inferred types next to `let` bindings and lambda parameters
- **Live errors** as you type, with **quick fixes** such as "add missing match arms", "add `uses net`" and "name the arguments"
- **Navigation:** go to definition, find references, symbol search, and rename (always safe, because nothing in Glass is dynamic)
- **Format on save**
- **"Run test"** links above every `test` block
- **Syntax highlighting,** including an optional style for calls that have effects

It isn't on the Marketplace or Open VSX yet. [Editor setup](../EDITORS.md#2-vs-code-and-vscodium) shows how to install it, check that each feature works, and fix common problems.

**Tips:**
- Hover over a function call to see what it `uses` before you trust it.
- Hover over a `todo()` to see the type it needs.

## Neovim

Neovim 0.11 and newer need no plugins: the built-in LSP client and tree-sitter support do the work. [Editor setup](../EDITORS.md#3-neovim) has a complete `init.lua` block, the commands that install the highlighting parser, and the keys for each feature.

## Helix

```toml
# ~/.config/helix/languages.toml
[[language]]
name = "glass"
scope = "source.glass"
file-types = ["gls"]
roots = ["glass.toml"]
comment-token = "//"
language-servers = ["glass-lsp"]

[language-server.glass-lsp]
command = "glass"
args = ["lsp"]
```

## Zed, Emacs and others

Any editor with LSP support works. Have it run `glass lsp` over stdio for `.gls` files.

## Errors as data

Every error, warning, test failure and panic uses the same structure. With `--json` you get, for example:

```json
{
  "code": "E0207",
  "severity": "error",
  "message": "arguments for `width` and `height` must be named: both parameters have type Int",
  "file": "src/thumbs.gls",
  "span": {"start": {"line": 14, "col": 25}, "end": {"line": 14, "col": 33}},
  "notes": ["signature: fn resize(img: Image, width: Int, height: Int) -> Image  (src/image.gls:3)"],
  "fixes": [{"title": "name the arguments", "certain": true,
             "edits": [{"span": {"start": {"line": 14, "col": 25}, "end": {"line": 14, "col": 33}},
                        "replacement": "width: 640, height: 480"}]}]
}
```

That's what the editor uses for quick fixes, and what AI agents read to fix their own code.

## Formatting

`glass fmt` has one style and no options. Format on save, and run `glass fmt --check` in CI.

Next, [coming from other languages](13-coming-from-other-languages.md).
