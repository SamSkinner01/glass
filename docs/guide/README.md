# The Glass Guide

> **Status: design draft.** Glass is fully designed but not built yet. This guide describes the v1 language as specified in [`PROMPT.md`](../../PROMPT.md). The examples follow that spec but haven't been run, and details may change during implementation.

Glass is a compiled, statically typed language designed to be written by AI models and read, reviewed and written by people too. If you know Rust, TypeScript, Swift, Go or Python, most of it will look familiar.

**What makes it different:**
- **A signature tells the whole story.** Types, possible errors, and side effects such as network, files or clock (`uses net`) are all in the signature. Nothing happens behind your back.
- **Common mistakes don't compile.** Swapped arguments, unhandled cases, ignored errors and forgotten results are all compile errors.
- **Values are copied, not shared.** A function can't change the list you pass it, and tasks can't race on shared data.
- **Code runs with permissions.** A program can't touch the network or your files unless you grant it.
- **It's fast.** Glass compiles to native code. Its target is to beat Go and come close to Rust and C.

## Chapters

1. [Getting started](01-getting-started.md): install, hello world, your first project
2. [The basics](02-basics.md): variables, numbers, strings, control flow
3. [Functions](03-functions.md): named arguments, lambdas, methods, generics
4. [Structs, enums and pattern matching](04-structs-enums-and-matching.md)
5. [Collections and strings](05-collections-and-strings.md)
6. [Error handling](06-error-handling.md): `Result`, `?`, and when to panic
7. [Effects and permissions](07-effects-and-permissions.md)
8. [Testing, contracts and holes](08-testing-contracts-and-holes.md)
9. [Modules and packages](09-modules-and-packages.md)
10. [A tour of the standard library](10-standard-library.md)
11. [Concurrency](11-concurrency.md): `scope`, `spawn`, and a web server
12. [Tools and editor setup](12-tools-and-editors.md): VS Code IntelliSense, Neovim, Helix
13. [Coming from other languages](13-coming-from-other-languages.md)

**Quick reference:** [`LANGUAGE.md`](../LANGUAGE.md) has the whole language on one page, and [`STDLIB.md`](../STDLIB.md) lists every standard library function. `glass spec` prints both.

**About the snippets:** short examples often show statements on their own, like `let x = 5`. In a real file, statements live inside a function.
