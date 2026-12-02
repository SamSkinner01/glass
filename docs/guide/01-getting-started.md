# 1. Getting started

## Install

Glass ships as a single program, `glass`. It contains the compiler, test runner, formatter, package manager and language server.

Glass isn't released yet, so build it from this repository:

```sh
cargo install --path crates/glass_cli
glass --version
```

For IntelliSense in VS Code, VSCodium or Neovim, see [Editor setup](../EDITORS.md). For Helix and other editors, see [Chapter 12](12-tools-and-editors.md).

## Hello, world

Create `hello.gls`:

```glass
fn main() uses io {
    print("Hello, world!")
}
```

Run it:

```sh
glass run hello.gls
```

Two things to notice:
- **`uses io`** declares that `main` prints. Any function that does input or output must say so ([Chapter 7](07-effects-and-permissions.md)). If you forget, the compiler tells you and offers to add it.
- **No semicolons.** A newline ends a statement. A stray `;` is accepted, and `glass fmt` removes it.

## Your first project

```sh
glass new greeter
cd greeter
```

```
greeter/
  glass.toml       package name, language version, dependencies
  src/
    main.gls       the entry point
```

Replace `src/main.gls` with:

```glass
/// Builds a greeting for `name`.
pub fn greet(name: String) -> String {
    "Hello, ${name}!"
}

fn main(args: List[String]) uses io {
    let name = args.get(0).unwrap_or("world")
    print(greet(name))
}

test "greets by name" {
    assert(greet("Ada") == "Hello, Ada!")
}
```

This one file shows a lot of Glass:
- `"Hello, ${name}!"` interpolates a value into a string.
- A function returns its last expression, so `greet` needs no `return`.
- `args.get(0)` returns an `Option[String]` because there might not be an argument. `unwrap_or` supplies a default.
- The test lives right next to the code it tests.

Now try the main commands:

```sh
glass run -- Ada     # prints: Hello, Ada!
glass test           # runs every test block
glass check          # type-checks without running anything
glass fmt            # formats every file in the package
```

## Reading compiler errors

Break the test on purpose by changing it to `assert(greet(42) == "Hello, Ada!")`, then run `glass check`:

```
error[E0301]: expected String, found Int
  --> src/main.gls:11:18
   |
11 |     assert(greet(42) == "Hello, Ada!")
   |                  ^^ expected String because of the parameter `name`
   |
   = note: signature: fn greet(name: String) -> String  (src/main.gls:2)
   = help: to turn a number into text, interpolate it: "${42}"
```

Errors are designed to be acted on in one step:
- **The error shows its context.** It says what the compiler expected, what it found and *why* it expected it, and it includes the signature involved.
- **Every error has a stable code.** `glass explain E0301` prints a longer explanation with wrong and right examples.
- **Some errors come with a fix** the compiler is certain of. `glass check --fix` applies those.
- **`--json` gives you data.** The same information comes out as structured data for tools and AI agents.

Next, [the basics](02-basics.md).
