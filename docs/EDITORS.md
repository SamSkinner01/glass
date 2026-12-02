# Editor setup: VS Code, VSCodium and Neovim

Completion, hover, live errors, quick fixes and the other IntelliSense features all come from the Glass language server, `glass lsp`. It is part of the `glass` program, so there's nothing extra to install. Each editor only needs to know how to start it.

Once it's set up, you get:

- **Completion:** methods after `.`, argument names, `use` paths, and missing `match` cases
- **Hover:** signatures, `///` docs, effects and contracts, and the type of any expression
- **Signature help** while you type arguments, marking the ones that must be named
- **Inlay hints:** inferred types after `let` bindings and lambda parameters
- **Live errors** as you type, with **quick fixes** such as "add missing match arms", "add `uses io`" and "name the arguments"
- **Navigation:** go to definition, find references, document and workspace symbols, and rename
- **Formatting** with `glass fmt`
- A **▶ Run test** link above every `test` block
- **Semantic highlighting,** with a separate style available for calls that perform effects

## 1. Install `glass`

Build it from this repository:

```sh
cargo install --path crates/glass_cli
glass --version
```

This puts `glass` in `~/.cargo/bin`, which must be on your `PATH`. `glass` uses the system's LLVM 22 library (`libLLVM.so.22`) at run time, so install LLVM 22 first if you're on a new machine.

When you rebuild `glass`, restart the language server in your editor so it picks up the new version (see the troubleshooting sections below).

## 2. VS Code and VSCodium

The extension lives in `editors/vscode/`. It isn't on the Visual Studio Marketplace or Open VSX yet, so install the packaged copy from the repository:

```sh
codium --install-extension editors/vscode/glass-0.1.0.vsix   # VSCodium
code --install-extension editors/vscode/glass-0.1.0.vsix     # VS Code
```

Or, in the editor: open the Extensions view, click the **⋯** menu at the top, choose **Install from VSIX…**, and pick the file. The extension needs version 1.91 or newer of either editor.

That's all. The extension starts `glass lsp` when you open a `.gls` file or a folder that contains `glass.toml`.

### Check that it works

Create a package and open it:

```sh
glass new demo
codium demo        # or: code demo
```

Open `src/main.gls`, then try each feature:

1. **Hover** over `greeting`. You see its signature and its `///` doc comment.
2. **Inlay hints.** Change the body of `main` to:
   ```glass
   let message = greeting("world")
   print(message)
   ```
   `: String` appears after `message`.
3. **Completion.** On a new line in `main`, type `message.`. A list of `String` methods appears. Press **Ctrl+Space** to ask for completion anywhere else.
4. **Live errors and quick fixes.** Delete `uses io` from the first line of `main`. `print` gets a red underline. Put the cursor on it and press **Ctrl+.** to see the fix "add `uses io`".
5. **Run test.** Click **▶ Run test** above the `test` block. The test runs in a terminal panel.

Other keys work as in any language: **F12** goes to the definition, **Shift+F12** finds references, **F2** renames, **Ctrl+Shift+O** lists symbols in the file and **Ctrl+T** searches the whole workspace. Files are formatted on save. On macOS, use **Cmd** for **Ctrl**.

### Settings

| Setting | Default | What it does |
|---|---|---|
| `glass.serverPath` | `"glass"` | The `glass` program. The extension runs `<serverPath> lsp`. `~` is expanded |
| `glass.serverArgs` | `[]` | Extra arguments after `glass lsp` |
| `glass.inlayHints.types` | `true` | Inferred types after `let` and `var` bindings |
| `glass.inlayHints.lambdaParameterTypes` | `true` | Inferred types of lambda parameters |
| `glass.codeLens.runTest` | `true` | **▶ Run test** links above `test` blocks |
| `glass.trace.server` | `"off"` | Set to `"verbose"` to log all messages with the server |

For Glass files, the extension also turns on format on save and sets 4-space indentation. You can override both under `"[glass]"` in your settings.

To underline calls that perform effects (`print`, `fs.read_text`, `http.get` and so on), add this to your `settings.json`:

```json
"editor.semanticTokenColorCustomizations": {
  "rules": { "*.effectful:glass": { "underline": true } }
}
```

### Troubleshooting

- **"Glass: couldn't find `glass`".** The editor can't see `glass` on its `PATH`. This is common when you start the editor from a desktop menu, which doesn't read `~/.bashrc`. Set the full path in your settings:
  ```json
  "glass.serverPath": "~/.cargo/bin/glass"
  ```
- **Colours but no errors or completion.** The server isn't running. Run **Glass: Show Language Server Output** from the command palette (**Ctrl+Shift+P**) to see why. For more detail, set `"glass.trace.server": "verbose"` and look again.
- **Old behaviour after rebuilding `glass`.** Run **Glass: Restart Language Server**.
- **No inlay hints.** Check that the editor-wide setting `editor.inlayHints.enabled` isn't `"off"`.
- **VSCodium from Flatpak or Snap.** Those builds run in a sandbox that can't start `glass` with your system's LLVM library. Use the `.rpm`, `.deb` or `.tar.gz` build of VSCodium instead.

## 3. Neovim

You need Neovim 0.11 or newer. Its built-in LSP client and tree-sitter support do all the work, so no plugins are required. If you already use nvim-lspconfig or nvim-treesitter, this setup works alongside them.

There are two parts. The language server gives you IntelliSense. The tree-sitter parser gives you syntax highlighting of keywords, strings and comments. Each works without the other.

### The language server

Add this to `~/.config/nvim/init.lua`:

```lua
-- Glass ---------------------------------------------------------------------
vim.filetype.add({ extension = { gls = "glass" } })

vim.lsp.config("glass", {
  cmd = { "glass", "lsp" },
  filetypes = { "glass" },
  root_markers = { "glass.toml" },
  settings = {
    glass = {
      inlayHints = { types = true, lambdaParameterTypes = true },
      codeLens = { runTest = true },
    },
  },
})
vim.lsp.enable("glass")

-- "▶ Run test" asks the editor to run the test; show it in a terminal split.
vim.lsp.commands["glass.runTest"] = function(command)
  local file = vim.uri_to_fname(command.arguments[1])
  vim.cmd("botright 12new")
  vim.fn.jobstart({ "glass", "test", file, "--filter", command.arguments[2] }, { term = true })
end

vim.api.nvim_create_autocmd("FileType", {
  pattern = "glass",
  callback = function(ev)
    vim.bo[ev.buf].commentstring = "// %s"
    vim.bo[ev.buf].expandtab = true
    vim.bo[ev.buf].shiftwidth = 4
    vim.bo[ev.buf].tabstop = 4
    pcall(vim.treesitter.start, ev.buf, "glass") -- highlighting, once the parser is installed
  end,
})

vim.api.nvim_create_autocmd("LspAttach", {
  callback = function(ev)
    local client = vim.lsp.get_client_by_id(ev.data.client_id)
    if not client or client.name ~= "glass" then
      return
    end
    local buf = ev.buf
    local group = vim.api.nvim_create_augroup("glass_buffer_" .. buf, { clear = true })

    -- Completion pops up after "."; Ctrl-Space asks for it anywhere.
    vim.lsp.completion.enable(true, client.id, buf, { autotrigger = true })
    vim.keymap.set("i", "<C-Space>", vim.lsp.completion.get, { buffer = buf })

    -- Inferred types after `let` bindings and lambda parameters.
    vim.lsp.inlay_hint.enable(true, { bufnr = buf })

    -- "▶ Run test" above each test block; grx runs the one on the cursor's line.
    if vim.fn.has("nvim-0.12") == 1 then
      vim.lsp.codelens.enable(true, { bufnr = buf })
    else
      vim.lsp.codelens.refresh({ bufnr = buf })
      vim.api.nvim_create_autocmd({ "BufEnter", "InsertLeave", "BufWritePost" }, {
        group = group,
        buffer = buf,
        callback = function()
          vim.lsp.codelens.refresh({ bufnr = buf })
        end,
      })
    end
    vim.keymap.set("n", "grx", vim.lsp.codelens.run, { buffer = buf })
    vim.keymap.set("n", "gd", vim.lsp.buf.definition, { buffer = buf })

    -- Format with `glass fmt` on save.
    vim.api.nvim_create_autocmd("BufWritePre", {
      group = group,
      buffer = buf,
      callback = function()
        vim.lsp.buf.format({ bufnr = buf, id = client.id })
      end,
    })
  end,
})
```

The server starts when you open a `.gls` file. Files inside a package (a folder with `glass.toml`) share one server, which also powers workspace-wide search. A lone `.gls` file works too.

### Syntax highlighting

The tree-sitter grammar is in `editors/tree-sitter-glass/`. Compile it into Neovim's data folder and link its queries there. You need a C compiler. From the root of this repository:

```sh
cd editors/tree-sitter-glass
site="$(nvim --headless --clean +'lua io.write(vim.fn.stdpath("data"))' +q)/site"
mkdir -p "$site/parser" "$site/queries"
cc -shared -fPIC -O2 -I src src/parser.c src/scanner.c -o "$site/parser/glass.so"
ln -sfn "$PWD/queries" "$site/queries/glass"
```

The `FileType` autocommand in the config above starts highlighting for Glass files. The queries are linked rather than copied, so pulling a new version of this repository updates them. If the grammar itself changes, run the `cc` line again.

Without the parser, you still get the server's semantic highlighting of names (types, functions, parameters, effectful calls), but keywords, strings and comments stay plain.

### Check that it works

Make a package and open its main file:

```sh
glass new demo
nvim demo/src/main.gls
```

Then try each feature:

| Feature | How |
|---|---|
| Hover | Put the cursor on `greeting` and press `K` |
| Inlay hints | Write `let message = greeting("world")`. `: String` appears after `message` |
| Completion | In insert mode, type `message.`. Pick an item with `Ctrl-N`/`Ctrl-P`, accept it with `Ctrl-Y`. Press `Ctrl-Space` to ask anywhere |
| Signature help | Press `Ctrl-S` in insert mode, inside a call's parentheses |
| Live errors | Delete `uses io` from `main`. A diagnostic appears on `print`. `[d` and `]d` move between diagnostics, `Ctrl-W d` shows the full message |
| Quick fixes | On the error, press `gra` and choose "add `uses io`" |
| Run test | Put the cursor on the `test` line, below "▶ Run test", and press `grx` |
| Go to definition | `gd` |
| References, rename, symbols | `grr`, `grn`, `gO` |
| Format | Save the file, or run `:lua vim.lsp.buf.format()` |

To underline calls that perform effects, add this after the line that sets your colour scheme:

```lua
vim.api.nvim_set_hl(0, "@lsp.mod.effectful.glass", { underline = true })
```

### Troubleshooting

- **Nothing happens.** Run `:set filetype?`. It should print `filetype=glass`. If it doesn't, the `vim.filetype.add` line isn't being read.
- **No completion, hover or errors.** Run `:checkhealth vim.lsp`. It shows whether the `glass` client is running for the current buffer and the last errors it logged. If Neovim can't find `glass`, use its full path in the config: `cmd = { vim.fn.expand("~/.cargo/bin/glass"), "lsp" }`.
- **Old behaviour after rebuilding `glass`.** Run `:lsp restart` (Neovim 0.12 and newer), or restart Neovim.
- **You need to see the messages with the server.** Run `:lua vim.lsp.log.set_level("debug")`, reproduce the problem, then open the log with `:lua vim.cmd.tabnew(vim.lsp.log.get_filename())`.
- **No highlighting of keywords and strings.** Run `:lua print(vim.treesitter.language.add("glass"))`. It prints `true` when Neovim finds the parser. An error that mentions the ABI version means Neovim is older than 0.11. `:InspectTree` shows the syntax tree under the cursor.

## 4. Other editors

Any editor with an LSP client works: have it run `glass lsp` over standard input and output for `*.gls` files, with `glass.toml` marking the project root. [Chapter 12 of the guide](guide/12-tools-and-editors.md) has a ready-made config for Helix.

**Settings.** The server accepts them in `initializationOptions`, or later through `workspace/didChangeConfiguration`, nested under `glass` or not:

```json
{
  "inlayHints": { "types": true, "lambdaParameterTypes": true },
  "codeLens": { "runTest": true }
}
```

**The Run test lens.** It carries the client command `glass.runTest` with the arguments `[fileUri, testName]`. The server doesn't run commands itself, so a client that wants the lens must handle the command by running `glass test FILE --filter NAME`. Otherwise, set `codeLens.runTest` to `false`.

**Semantic tokens,** for theme authors. The token types are `namespace`, `type`, `struct`, `enum`, `enumMember`, `function`, `method`, `property`, `parameter`, `variable` and `typeParameter`. The modifiers are `declaration`, `readonly`, `defaultLibrary`, `effectful` and `mutable`.
