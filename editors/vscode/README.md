# Glass for Visual Studio Code

Language support for Glass (`.gls` files), the AI-first programming language.

Syntax highlighting works on its own. Everything else comes from the Glass
language server, `glass lsp`, which ships in the `glass` binary:

- errors and warnings as you type, with quick fixes (add missing `match` arms,
  add a missing `uses`, name same-typed arguments, add a type annotation)
- completion after `.`, in `use` paths, for argument names and missing `match` cases
- hover with signatures, effects, contracts and `///` docs, and the type of any expression
- signature help that marks which arguments must be named
- inlay hints with inferred types on `let` bindings and lambda parameters
- go to definition, find references, document and workspace symbols, rename
- formatting with `glass fmt` (format on save is on by default)
- a **Run test** link above every `test` block
- semantic highlighting, including an `effectful` modifier on calls that touch
  the outside world

## Requirements

Put `glass` on your `PATH`, or set `glass.serverPath` to the binary.

## Settings

| Setting | Default | What it does |
|---|---|---|
| `glass.serverPath` | `"glass"` | The `glass` executable; the extension runs `<serverPath> lsp` |
| `glass.serverArgs` | `[]` | Extra arguments after `glass lsp` |
| `glass.inlayHints.types` | `true` | Inferred types after `let` and `var` bindings |
| `glass.inlayHints.lambdaParameterTypes` | `true` | Inferred types of lambda parameters |
| `glass.codeLens.runTest` | `true` | **Run test** links above `test` blocks |
| `glass.trace.server` | `"off"` | Log LSP traffic to the **Glass Language Server** output |

`glass.path` is still read as an older name for `glass.serverPath`.

The extension also sets these defaults for Glass files, which you can override:

```json
"[glass]": {
  "editor.formatOnSave": true,
  "editor.tabSize": 4,
  "editor.insertSpaces": true
}
```

## Seeing effects at a glance

Calls that perform effects (`print`, `fs.read_text`, `http.get`, `time.now`, ...)
can get their own style. The language server marks them with the `effectful`
semantic token modifier; before it starts, the TextMate grammar marks the
obvious ones with the scope `entity.name.function.call.effectful.glass`. To
underline them, add to your settings:

```json
"editor.semanticTokenColorCustomizations": {
  "rules": { "*.effectful:glass": { "underline": true } }
},
"editor.tokenColorCustomizations": {
  "textMateRules": [
    { "scope": "entity.name.function.call.effectful.glass", "settings": { "fontStyle": "underline" } }
  ]
}
```

Effects named in a `uses` clause have the scope `support.constant.effect.glass`.

## Commands

- **Glass: Restart Language Server**
- **Glass: Show Language Server Output**
- **Glass: Run Test at Cursor** runs `glass test FILE --filter NAME` as a task
- **Glass: Run Tests in File** runs `glass test FILE`

## Snippets

`fn`, `pfn` (documented `pub fn`), `fnu` (with `uses`), `main`, `struct`, `enum`,
`impl`, `match`, `matchr` (on a `Result`), `test`, `testfor` (property test),
`scope`, `for` and `lam` (lambda).

Glass code blocks in Markdown (```` ```glass ```` and ```` ```glass-outline ````) are
highlighted too.

## Building from source

```sh
cd editors/vscode
npm install
npm run compile          # TypeScript -> out/
npm run check-grammar    # validates the JSON files and the TextMate grammar
npm run package          # writes glass-0.1.0.vsix
code --install-extension glass-0.1.0.vsix
```

`npm run check-grammar` compiles every grammar regex with Oniguruma (the engine
VS Code uses), tokenizes every Glass snippet in `docs/` and the tree-sitter
corpus, checks that none leaves a string or block open, and spot-checks the
scopes of tricky tokens.
