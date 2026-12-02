# JSON Schemas for `glass --json`

All schemas are JSON Schema draft 2020-12. Each has an `$id` under `https://glass-lang.dev/schemas/` and refers to its siblings by relative `$ref` (`diagnostic.json`, `error.json`).

| Command | Schema |
| --- | --- |
| `glass new` | `new.json` |
| `glass check` | `check.json` |
| `glass run` | `run.json` |
| `glass test` | `test.json` |
| `glass fmt` | `fmt.json` |
| `glass build` | `build.json` (provisional, permissive) |
| `glass add` | `add.json` |
| `glass fetch` | `fetch.json` |
| `glass outline` | `outline.json` |
| `glass find` | `find.json` |
| `glass explain` | `explain.json` |
| `glass spec` | `spec.json` |

Shared shapes: `diagnostic.json` (every problem with a code, in every command) and `error.json` (`{"error": "..."}` for a problem without a code). `glass lsp` speaks LSP over stdio, not `--json`, and has no schema.

## JSON Lines

Commands that print several records (`check`, `run`, `test`, `fmt`, `find`, and `outline` on a directory) print JSON Lines: one object per line. Their schema describes **one line**, as a `oneOf` over the kinds of line (diagnostic, summary, record). Validate each line separately. A failed command may print diagnostics only, with no summary line. `glass run` shares stdout with the program, so skip lines that aren't JSON objects.

`crates/glass_cli/tests/json_schemas.rs` runs the real binary and validates its output against these files.
