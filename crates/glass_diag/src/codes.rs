//! The registry of diagnostic codes. Codes are stable forever and never reused
//! (PROMPT.md §5.1 rule 7). Every code used anywhere in the toolchain must be
//! listed here; `glass explain CODE` prints its entry.
//!
//! Ranges:
//! - E00xx syntax          - E01xx names, modules, items
//! - E02xx calls, arguments - E03xx types
//! - E04xx patterns, match  - E05xx mutation, places, unused values
//! - E06xx effects          - E07xx contracts, tests
//! - E08xx concurrency      - E09xx packages, capabilities
//! - W01xx warnings         - R00xx runtime   - T00xx test failures

pub struct CodeInfo {
    pub code: &'static str,
    pub title: &'static str,
    /// Longer explanation, with a wrong and a right example where useful.
    pub explain: &'static str,
}

macro_rules! codes {
    ($( $code:literal, $title:literal, $explain:literal; )*) => {
        pub static CODES: &[CodeInfo] = &[ $( CodeInfo { code: $code, title: $title, explain: $explain }, )* ];
    };
}

codes! {
    // ---- syntax ----
    "E0001", "unexpected character", "The lexer found a character that can't start any token.";
    "E0002", "unterminated string", "A string literal has no closing `\"` before the end of the line or file. Strings can't span lines; use `\\n`.";
    "E0003", "invalid escape", "Valid escapes, in strings and chars, are `\\n \\r \\t \\\\ \\\" \\\x27 \\$ \\{` and `\\u{HEX}`.";
    "E0004", "invalid number literal", "Number literals are decimal, `0x`, `0o` or `0b`, with optional `_` separators. Floats need digits on both sides of the dot: `1.0`, not `1.`.";
    "E0005", "unexpected token", "The parser expected something else here. The message says what it expected.";
    "E0006", "unclosed delimiter", "A `(`, `[` or `{` is never closed.";
    "E0007", "mistaken interpolation", "Glass interpolates with `${expr}` only, and has no format specs.\n\nWrong: \"Hi {name}\" or \"Hi $name\"\nRight: \"Hi ${name}\"\n\nFormat with methods instead of specs: `{x:.2f}` → `${x.to_fixed(2)}`, `{n:>4}` → `${\"${n}\".pad_left(4)}`, `{n:05d}` → `${\"${n}\".pad_left(5, fill: '0')}`.\n\nTo write a literal `{` before a name, escape it: \"\\{name}\".";
    "E0008", "foreign syntax", "This is syntax from another language. The fix shows the Glass form.\n\nExamples: `if let` → `match`; `|x| e` and `(x) => e` → `fn(x) => e`; `Vec<T>` → `List[T]`; `a::b` → `a.b`; `let mut` → `var`; `x++` → `x += 1`; `c ? a : b` → `if c { a } else { b }`; `null`/`nil` → `None`; `~x` → `!x`; `f\"...\"` → `\"...\"`; `lambda x: e` → `fn(x) => e`; `loop { }` → `while true { }`; `println!(\"{}\", x)` → `print(\"${x}\")`; `vec![1, 2]` → `[1, 2]`; `assert_eq!(a, b)` → `assert(a == b)`.";
    "E0009", "statement starts with `-`", "A line starting with `-` would be ambiguous with continuing the previous line. Glass treats it as a new statement, which is almost never what was meant. Put the operator at the end of the previous line, or wrap the expression in parentheses.";
    "E0010", "invalid character literal", "A character literal holds exactly one Unicode scalar value: 'a', '\\n', '\\u{1F600}'.";
    "E0011", "reserved word", "This word is reserved for a future version of Glass and can't be used as a name.";
    "E0012", "missing comma", "Items in a list, map, struct literal, argument list or parameter list are separated by commas.";
    "E0013", "expected expression", "An expression was expected here.";
    "E0014", "invalid assignment target", "Only places can be assigned: a `var` binding followed by any chain of `.field` and `[index]`.";
    "E0015", "invalid multi-line string", "A `\"\"\"` string starts on the line after the opening `\"\"\"`, and the closing `\"\"\"` goes on its own line. Its indentation is removed from every line, so no content line may be indented less than it. A one-line `\"\"\"text\"\"\"`, as in Python, gets a fix that rewrites it as `\"text\"`.\n\nWrong:\n    let s = \"\"\"Hello\n      world\"\"\"\nRight:\n    let s = \"\"\"\n        Hello\n          world\n        \"\"\"";
    "E0016", "chained comparison", "Comparisons don't chain: Python reads `a < b < c` as `a < b && b < c`, while C compares the Bool `a < b` with `c`. Write the two comparisons explicitly.\n\nWrong: if 0 <= i < n { ... }\nRight: if 0 <= i && i < n { ... }";

    // ---- names, modules, items ----
    "E0101", "unknown name", "No variable, function, type or module with this name is in scope. The diagnostic lists the closest matches.";
    "E0102", "unknown field", "The struct has no field with this name. The diagnostic lists the struct's fields.";
    "E0103", "unknown method", "The type has no method with this name. The diagnostic lists close matches and, for names from other languages, the Glass equivalent.";
    "E0104", "unknown module", "No module with this path exists. Standard modules are under `std.`; package modules use the package name.";
    "E0105", "duplicate definition", "Two items in the same module have the same name.";
    "E0106", "unknown type", "No type with this name is in scope.";
    "E0107", "unknown variant", "The enum has no variant with this name. The diagnostic lists its variants.";
    "E0108", "private item", "This item isn't marked `pub`, so it can't be used from another module.";
    "E0109", "import cycle", "Modules may not import each other in a cycle.";
    "E0110", "missing type annotation", "Function parameters must have written types, and so must the return types of `pub` functions. `let` bindings, and constants whose value is a literal, are inferred.";
    "E0111", "wrong number of type arguments", "A generic type was given the wrong number of type arguments in `[...]`.";
    "E0112", "duplicate field", "A struct or variant declares the same field twice, or a literal sets it twice.";
    "E0113", "missing field", "A struct literal must set every field that has no default.";
    "E0114", "`Self` outside impl", "`Self` names the type of the enclosing `impl` block and can only be used inside one.";
    "E0115", "unused import", "This `use` imports a name that is never used. Remove it.";
    "E0116", "wrong naming case", "Naming case is part of the syntax: functions, variables, parameters and fields are `snake_case`; types, variants and type parameters are `PascalCase`; constants are `SCREAMING_SNAKE_CASE`. The fix renames the declaration and its uses in the same file.\n\nWrong: fn getUser(userId: Int) -> User\nRight: fn get_user(user_id: Int) -> User";
    "E0117", "default or constant not a literal", "Parameter defaults and constants must be literal constants: numbers, strings without interpolation, chars, `true`/`false`, `[]`, `[:]`, `None`, `Some(literal)`, unit variants, and lists, maps and tuples of those. Compute other values inside the function.\n\nWrong: fn wait(ms: Int = 60 * 1000)\nRight: fn wait(ms: Int = 60000)";
    "E0118", "invalid `main`", "`main` is `fn main()` or `fn main(args: List[String])`, and returns `()` or `Result[(), E]` where `E` can be printed. `args` excludes the program name.";
    "E0119", "impl outside its type's module", "An `impl` block must be in the same file as the struct or enum it extends, so one `glass outline` shows a type's whole API. Built-in and standard types can't get new methods; write a free function instead.";

    // ---- calls and arguments ----
    "E0201", "wrong number of arguments", "The call passes a different number of arguments than the function takes. The diagnostic shows the signature.";
    "E0202", "unknown argument name", "No parameter has this name. The diagnostic shows the signature.";
    "E0203", "argument given twice", "The same parameter received two values.";
    "E0204", "positional after named", "Not used: positional arguments may follow named ones and fill the remaining parameters in order, as in `m.update(key: k, default: 0, fn(n) => n + 1)`. (Reserved.)";
    "E0205", "not callable", "This value isn't a function.";
    "E0206", "missing argument", "A parameter without a default received no value.";
    "E0207", "arguments must be named", "When a call passes two or more arguments to parameters of the same type, those arguments must be named, because positional arguments of the same type can be swapped without a type error. A type parameter counts as the same type as any non-function parameter. Calls through function values are exempt.\n\nWrong: resize(img, 640, 480)\nRight: resize(img, width: 640, height: 480)";
    "E0208", "type arguments at call site", "Glass never takes type arguments at a call site; they are inferred. If inference needs help, annotate the `let` binding: `let xs: List[Int] = []`.";
    "E0209", "constructor used as a function", "`Some`, `Ok`, `Err` and enum variants with fields are constructors, not function values. Wrap them in a lambda.\n\nWrong: xs.map(Some)\nRight: xs.map(fn(x) => Some(x))";

    // ---- types ----
    "E0301", "type mismatch", "A value has a different type than the one expected. The diagnostic says where the expectation comes from.\n\nWrong: let n: Int = \"3\"\nRight: let n: Int = \"3\".parse_int().expect(\"literal\")";
    "E0302", "cannot infer type", "The compiler couldn't work out a type here. Add an annotation, usually on the `let` binding.";
    "E0303", "missing trait", "The type doesn't support this operation. Functions and Floats aren't hashable; functions can't be compared or printed.";
    "E0304", "`?` on wrong type", "`?` works on `Result` inside a function returning `Result` with the same error type, and on `Option` inside a function returning `Option`. Convert the error with `.map_err(...)` first.";
    "E0305", "operator type mismatch", "The operator doesn't apply to these operand types. Arithmetic needs two Ints or two Floats; convert with `.to_float()` or `.to_int()`.";
    "E0306", "non-Bool condition", "`if`, `while` and `&&`/`||` need a Bool. Glass has no truthiness: write `xs.len() > 0`, not `xs`.";
    "E0307", "recursive type without indirection", "Not used: Glass boxes recursion automatically. (Reserved.)";
    "E0308", "if without else used as value", "An `if` used as a value needs an `else` branch.";
    "E0309", "integer literal out of range", "Int is a 64-bit signed integer.";
    "E0310", "return type mismatch", "The function body's value doesn't match the declared return type.";
    "E0311", "not iterable", "`for` iterates a `List`, a `Set` or a range (`0..n`, `0..=n`). Iterate a Map with `.entries()` (each entry has `.key` and `.value`), a String with `.chars()`, and Bytes with `.to_list()`.\n\nWrong: for k in counts { ... }\nRight: for e in counts.entries() { ... }";

    // ---- patterns, match ----
    "E0401", "unreachable pattern", "An earlier arm already matches everything this arm would.";
    "E0402", "pattern type mismatch", "The pattern can't match a value of this type.";
    "E0403", "refutable pattern in let", "A `let` pattern must always match. Use `match` for patterns that can fail.";
    "E0404", "wrong number of fields in pattern", "A variant or tuple pattern binds a different number of fields than the variant has.";
    "E0405", "payload field not named", "Variant payload fields are matched by name. An unnamed pattern must be a binding with the field's own name; anything else is written `field: pattern`.\n\nWrong: Shape.Rect(w, h) => w * h\nRight: Shape.Rect(width: w, height: h) => w * h";
    "E0406", "or-pattern bindings differ", "Every alternative of `p | q` must bind the same names, with the same types.";
    "E0410", "non-exhaustive match", "A `match` must handle every case. The fix adds the missing arms.\n\nAdd an arm for each missing variant, or `_ => ...` for the rest.";

    // ---- mutation, places, unused ----
    "E0501", "assignment to `let`", "Only `var` bindings can be reassigned or mutated. Change `let` to `var`.";
    "E0502", "mutating method on immutable value", "This method takes `var self`, so it must be called on a place rooted at a `var` binding.";
    "E0503", "unused value", "The value of this expression is discarded. Use it, or write `let _ = expr` to discard it deliberately.";
    "E0504", "unused variable", "This binding is never used. Remove it, or name it `_` or `_name`.";
    "E0505", "`var` never mutated", "This `var` is never changed. Use `let`.";
    "E0506", "mutation inside lambda", "A lambda can't change variables from the enclosing function. Return a value instead, or use `fold`.";
    "E0507", "break outside loop", "`break` and `continue` must be inside `for` or `while`.";
    "E0508", "return in test", "Not used. (Reserved.)";

    // ---- effects ----
    "E0601", "undeclared effects", "A function performs effects its signature doesn't declare. The error points at the first call that introduces one, labels each such call, and shows the call chain when an effect comes through your own functions. The fix adds the effects to `uses`, and `glass check --fix` adds them to every caller that needs them in one pass. Effects: io, fs, net, env, clock, random, proc, state.";
    "E0602", "unknown effect", "The effects are io, fs, net, env, clock, random, proc and state.";
    "E0603", "effectful function where pure expected", "A function value with effects was passed where a pure function is required, for example to `Atom.update`.";
    "E0604", "effect not allowed by package limit", "A dependency uses an effect its `effects` limit in `glass.toml` doesn't allow.";
    "E0605", "`dbg` rejected", "`dbg` calls are rejected by `--strict`, release builds and dependencies. Remove them.";
    "E0606", "function value has too many effects", "A function value flows into a function type that doesn't allow all of its effects: a struct field (`on_event: fn(Event) -> () uses io`), a declared parameter type, or a function's return type. Function types stored in data or returned must name their effects; add the missing effects to that type's `uses`, or pass a function that doesn't need them.";

    // ---- contracts, tests ----
    "E0701", "contract not Bool", "`requires` and `ensures` clauses must be Bool expressions.";
    "E0702", "`result` outside ensures", "`result` refers to the return value and is only available in `ensures`.";
    "E0703", "`old` outside ensures", "`old(expr)` is only available in `ensures` of a `var self` method or a function with `var` parameters.";
    "E0704", "contract has effects", "Contract expressions must be pure.";
    "E0705", "property input not generatable", "A property test input type must be generatable: Int, Float, Bool, Char, String, lists, maps, sets, options, tuples, and structs/enums built from them.";
    "E0706", "range on non-numeric input", "`in a..b` bounds only Int and Float inputs.";

    // ---- concurrency ----
    "E0801", "spawn outside scope", "`spawn` must be inside a `scope` block in the same function.";
    "E0802", "task escapes scope", "A `Task`, or a function that calls `spawn`, can't leave its `scope`: not returned, stored in a field, or assigned to a variable from outside the scope.";
    "E0803", "`Task` in signature", "`Task[T]` can't appear in a function signature or a type declaration.";

    // ---- packages, capabilities ----
    "E0901", "bad glass.toml", "The manifest couldn't be parsed. See the guide's chapter on packages.";
    "E0902", "dependency hash mismatch", "A dependency's files don't match the SHA-256 hash recorded in `glass.lock`. Either the copy in the cache (`$GLASS_HOME/cache`, by default `~/.glass/cache`) was changed, or the repository served different content for the same commit. `glass fetch` replaces a changed cache entry with a fresh download that matches the lock. If the fresh download doesn't match either, don't trust it: find out why before deleting the lock entry.";
    "E0903", "dependency not fetched", "A git dependency has no entry in `glass.lock` for its `rev`, or its files aren't in the cache. Run `glass fetch`: with `glass add`, it's the only command that uses the network. Every other command reads dependencies from the cache and works offline.";
    "E0904", "invalid --allow", "Grants look like `fs=./data:read`, `fs=./out:write`, `net=api.example.com`, `net=listen:8080`, `env=HOME`, `proc=git`.";
    "E0905", "conflicting dependency commits", "Each git repository resolves to exactly one commit per build. Two packages in the dependency graph pin different commits of the same repository; the diagnostic lists both. Declare the repository in your own `glass.toml` to choose one: the root package's pin overrides every other.\n\nRight:\n    [dependencies]\n    textkit = { git = \"https://github.com/example/textkit\", rev = \"<the commit you choose>\", effects = [] }";
    "E0906", "git failed", "`glass add` or `glass fetch` couldn't get a dependency from git: the repository is unreachable, the tag, branch or commit doesn't exist, or `git` isn't installed. The diagnostic shows git's own message. These are the only two commands that use the network.";
    "E0907", "dependency name collides", "The key in `[dependencies]` is the name you import, so it can't be `std` or the name of one of the package's own top-level modules (`src/NAME.gls` or `src/NAME/`). Pick another key; `glass add URL@REF --name NAME` sets it.";
    "E0908", "bad glass.lock", "`glass.lock` couldn't be read. It's written by `glass fetch` and `glass add`; don't edit it by hand. Delete it and run `glass fetch` to write it again.";
    "E0909", "not a Glass package", "A dependency must be a Glass package: a `glass.toml` at the repository root and its modules under `src/`. Git dependencies may depend only on other git dependencies, never on a local `path`.";
    "E0910", "invalid package name", "Package names and dependency keys are snake_case: a lowercase ASCII letter, then lowercase letters, digits and `_`. They can't be a keyword or `std`.\n\nWrong: glass new MyTool, glass new my-tool\nRight: glass new my_tool";
    "E0911", "file error", "Glass couldn't read or write a file or directory it needed. The message names the path and the operating system's error.";
    "E0912", "not in a package", "This command needs a package: a directory with a `glass.toml`, found by searching upward from the current directory. Create one with `glass new NAME`.";
    "E0913", "package already exists", "`glass new NAME` creates the directory `NAME`, so it must not already exist. Pick another name or remove the directory.";
    "E0920", "not supported natively", "The native backend (`glass build`, `glass run --native`, `glass test --native`) can't compile this construct yet; the diagnostic names the IR feature and where it's used. Native code never guesses: run the program on the VM (`glass run`, `glass test`), which supports the whole language.";

    // ---- warnings ----
    "W0101", "unfilled hole", "A `todo()` hole. The program type-checks; reaching the hole at run time panics. The diagnostic shows the expected type and candidates.";
    "W0102", "`dbg` call", "`dbg` prints a value for debugging. Remove it before committing; release builds reject it.";
    "W0103", "`_` arm on a local enum", "A `_` arm on an enum defined in this package hides missing cases when variants are added. List the variants.";
    "W0104", "missing doc comment", "`pub` items should have a `///` doc comment.";

    // ---- runtime ----
    "R0001", "panic", "The program called `panic`, or a check failed. The report shows the message, location and stack.";
    "R0002", "integer overflow", "An Int operation overflowed. Use `wrapping_add`/`wrapping_sub`/`wrapping_mul` if wrapping is intended.";
    "R0003", "index out of bounds", "A list index was negative or at least the list's length. Use `.get(i)` for an `Option`.";
    "R0004", "missing map key", "`m[k]` read a key that isn't present. Use `.get(k)` for an `Option`.";
    "R0005", "division by zero", "Int division or remainder by zero.";
    "R0006", "contract violated", "A `requires`, `ensures` or struct invariant was false.";
    "R0007", "hole reached", "Execution reached a `todo()` hole.";
    "R0008", "expect failed", "`expect` was called on `None` or `Err`.";
    "R0009", "capability denied", "The program used an effect that wasn't granted with `--allow`.";
    "R0010", "invalid shift", "Shift amounts must be between 0 and 63.";
    "R0011", "assertion failed", "`assert` received false. The report shows each subexpression's value.";
    "R0012", "stack overflow", "Recursion was too deep.";
    "R0013", "invalid argument", "A function received an argument outside the range it accepts: a negative count in `repeat`, a byte outside 0..=255 in `Bytes.from`, `clamp` with `low` greater than `high`, `random.int` with `min` greater than `max`, `Float.to_int` on NaN.";

    // ---- tests ----
    "T0001", "test failed", "A test's assertion or a panic failed the test.";
    "T0002", "property failed", "A property test found a counterexample. The report shows the shrunk input and the seed.";
    "T0003", "too many rejected inputs", "A property test's `requires` rejected 1,000 generated inputs in a row. Bound the inputs with `in a..b` instead.";
    "T0004", "test timed out", "A test ran longer than its wall-clock limit (10 s by default; `glass test --timeout-ms N` changes it), so it was stopped. The usual cause is waiting for something that never finishes, such as a scope whose task runs `serve`: a server serves until its scope is cancelled, so leave the scope with `return` once the client is done, or test the handler function directly.";
}

pub fn lookup(code: &str) -> Option<&'static CodeInfo> {
    CODES.iter().find(|c| c.code == code)
}

/// The text `glass explain CODE` prints.
pub fn explain(code: &str) -> Option<String> {
    let c = lookup(&code.to_ascii_uppercase())?;
    Some(format!("{}: {}\n\n{}\n", c.code, c.title, c.explain))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_unique_and_well_formed() {
        let mut seen = std::collections::HashSet::new();
        for c in CODES {
            assert!(seen.insert(c.code), "duplicate code {}", c.code);
            assert_eq!(c.code.len(), 5, "{}", c.code);
            assert!(matches!(c.code.as_bytes()[0], b'E' | b'W' | b'R' | b'T'));
            assert!(!c.explain.is_empty());
        }
    }
}
