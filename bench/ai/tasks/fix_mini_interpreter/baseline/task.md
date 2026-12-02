# Fix the Tally interpreter

The package below runs and formats programs written in Tally, a small scripting language. Users have reported wrong results. Find and fix the bugs so that everything behaves as described here. Keep all signatures as they are.

The code is split across fifteen modules:

- `position.py`: `Pos` (a line and a column), `start`, `step` and `advance`.
- `errors.py`: `Diagnostic` (an exception with a position and a message), `describe`, and `TallyError`.
- `tokens.py`: `Token`, `KEYWORDS`, `is_keyword`, `token_is`, `describe_token` and `quote`.
- `lexer.py`: `tokenize`, which splits the source into tokens.
- `syntax.py`: the syntax tree: `BinOp`, `UnOp`, `Param`, and the expression and statement dataclasses.
- `prec.py`: operator levels and grouping: `Assoc`, `LEVEL_NOT`, `LEVEL_NEG`, `LEVEL_POSTFIX`, `level`, `assoc`, `is_comparison`, `binop_of` and `symbol`.
- `parsing.py`: `parse_program`, a Pratt parser.
- `resolver.py`: `resolve`, which checks names before a program runs and finds the scope of each one.
- `values.py`: `Closure`, `Builtin`, `type_name`, `display` and `equal` (the other values are Python ints, bools, strs, `None` and lists).
- `ops.py`: the operators: `binary`, `unary`, `floor_div` and `floor_mod`.
- `frames.py`: `Frame`, the variables of a scope of a running program.
- `natives.py`: the builtin functions: `BUILTINS`, `arity_message`, `print_line` and `call_builtin`.
- `evaluator.py`: `Machine`, which runs a program.
- `pretty.py`: `format_program`, which writes a program in the canonical layout.
- `tally.py`: `run(source) -> str` and `format_source(source) -> str`, which raise `TallyError`.

Errors are reported with this exception from `errors.py`:

```python
class TallyError(Exception):
    """A program failed. str(e) is the output printed before the failure (if it was running),
    followed by "LINE:COLUMN: message"."""
```

## Intended behavior

**Running and formatting.** `run(source)` runs a program and returns everything it printed, as one string. `format_source(source)` returns the program in the canonical layout (see *Formatting*). Both raise `TallyError` for an error, and every error is reported as `"LINE:COLUMN: message"`:

- First the whole source is split into tokens, then parsed, then (for `run` only) its names are checked. The first error found stops everything, and nothing runs: `str(e)` of the `TallyError` is `"LINE:COLUMN: message"`. A lexical error anywhere in the source wins over a syntax error before it.
- If the program fails while running, `str(e)` is the output printed so far followed by `"LINE:COLUMN: message"`, for example `"1\n2\n3:10: index 5 is out of range for length 1"`.

### Source text

**Positions.** Lines and columns count from 1, and every character of the source moves the position, including the characters inside string literals and comments: a newline starts the next line at column 1; a tab moves to the next tab stop, the tab stops being columns 1, 5, 9, 13, ... (a tab at any of the columns 1 to 4 moves to column 5, one at a column from 5 to 8 moves to column 9, and so on); every other character, a carriage return or a non-ASCII character included, moves one column to the right. A token is at the position of its first character, and the end of the input is at the position just after the last character.

**Tokens.**

- Spaces, tabs, carriage returns and newlines separate tokens. `#` starts a comment that runs to the end of the line.
- A name is an ASCII letter or `_` followed by ASCII letters, digits and `_`. These names are keywords: `and else false fn for if in let nil not or return true while`.
- An integer literal is a run of ASCII digits (`007` is 7). Its value must be at most 9223372036854775807, otherwise it is the error `integer literal too large` at its first digit. There are no negative literals: `-5` is `-` applied to `5`.
- A string literal is written in double quotes and may span lines; tabs and newlines inside it are part of its value. It knows the escapes `\n`, `\t`, `\\` and `\"`. A `\` followed by any other character is the error ``invalid escape `\q` `` (with that character) at the backslash. A string with no closing quote, which includes a source that ends right after a `\` in a string, is the error `unterminated string` at the opening quote.
- The operators and punctuation are `==` `!=` `<=` `>=` `**` (two characters, which win over their first character alone) and `(` `)` `[` `]` `{` `}` `,` `;` `=` `<` `>` `+` `-` `*` `/` `%`. Any other character outside strings and comments, such as `@`, a lone `!` or `é`, is the error ``unexpected character `@` ``.

### Syntax

```
program    = { statement }
statement  = "let" NAME "=" expr ";"
           | NAME "=" expr ";"
           | "fn" NAME params block
           | "if" expr block [ "else" ( block | if-statement ) ]
           | "while" expr block
           | "for" NAME "in" expr block
           | "return" [ expr ] ";"
           | block
           | expr ";"
block      = "{" { statement } "}"
params     = "(" [ NAME { "," NAME } ] ")"
```

A statement that starts with a name followed by `=` is an assignment, and one that starts with `fn` followed by a name is a function declaration (`fn` followed by `(` starts an expression statement). Only a name can be assigned: `xs[0] = 1;` is the error ``expected `;`, found `=` ``. In the tree, `else if` is an else body that holds just the inner `if` statement.

**Expressions**, from the loosest level to the tightest:

| Level | Operators | Grouping |
|---|---|---|
| 1 | `or` | left: `a or b or c` is `(a or b) or c` |
| 2 | `and` | left |
| 3 | prefix `not` | |
| 4 | `==` `!=` `<` `<=` `>` `>=` | none: a chain is an error |
| 5 | `+` `-` | left |
| 6 | `*` `/` `%` | left |
| 7 | prefix `-` | |
| 8 | `**` | right: `2 ** 3 ** 2` is `2 ** (3 ** 2)` |
| 9 | calls `f(a, b)` and indexing `xs[i]`, after integer, string, `true`, `false` and `nil` literals, names, lists `[a, b]`, function literals `fn(a, b) { ... }` and `( ... )` | |

- Wherever an operand is expected, it may start with a prefix operator. The operand of `-` takes in the operators of level 7 and up, so `-2 ** 2` is `-(2 ** 2)` and `-a * b` is `(-a) * b`. The operand of `not` takes in the operators of level 3 and up, so `not a == b` is `not (a == b)`, `not a + 1 < b` is `not ((a + 1) < b)`, and `not a and b` is `(not a) and b`.
- The right operand of an operator of level L that groups to the left, or not at all, takes in only operators above level L. The right operand of `**` is read like the operand of a prefix `-`: `2 ** -1` is `2 ** (-1)` and `2 ** 3 * 4` is `(2 ** 3) * 4`.
- A comparison can't follow another comparison in the same chain: `a < b < c`, `a == b != c` and `a + 1 < b == c` are the error `comparison operators cannot be chained`, at the second comparison operator. With parentheses, `(a < b) == c` is fine.
- Calls and indexing apply to what is right before them, any number of times: `f(1)(2)`, `xs[0][1]`, `fn() { ... }()`. Argument, list and parameter lists have no trailing comma.

**Syntax errors** read ``expected WHAT, found TOKEN`` at the token found, where TOKEN is `end of input`, `a string` for a string literal, or the token's text in backticks (`` `print` ``, `` `5` ``, `` `)` ``). WHAT is:

- `` `;` `` after the expression of a `let`, an assignment, a `return` or an expression statement;
- `a name` after `let`, after `fn` in a declaration, after `for`, and for each parameter; `` `=` `` after the name of a `let`; `` `in` `` after the name of a `for`;
- `` `{` `` where a block must start, and `` `}` `` when the input ends inside a block;
- `` `(` `` where a parameter list must start; `` `)` `` when an argument or a parameter isn't followed by `,` or `)`, or the expression in parentheses isn't followed by `)`; `` `]` `` when a list item isn't followed by `,` or `]`, or an index isn't followed by `]`;
- `an expression` where an operand is expected but the token can't start one (`)`, `;`, `else`, `}`, the end of input, ...). A statement that starts with any other token is an expression statement, so `else { }` and a stray `}` give ``expected an expression, found `else` `` and ``expected an expression, found `}` ``.

### Names and scopes

Before a program runs, every name in it is checked. The scopes, from the outside in, are: the builtins (`print`, `len`, `push`, `str`, `range`); the top level of the program; and one scope for each block (the body of an `if`, `else`, `while` or `for`, or a bare `{ ... }`), for each function (its parameters and the statements of its body share one scope), and for the loop variable of each `for` (a scope around its body block).

- `let x = e;` checks `e` first and then declares `x` in the current scope, so in `let x = x + 1;` the `x` on the right is an outer `x`. `fn f(a, b) { ... }` declares `f` first (so the function can call itself), then its parameters from left to right, then checks its body. `for x in e { ... }` checks `e` before declaring `x`.
- A name refers to the innermost declaration of that name that comes before it in the source, in the current scope or an enclosing one. So a function can't use a variable or function declared after it in the source, two functions can't call each other, and `let f = fn() { return f; };` doesn't see the `f` being declared. This is settled before the program runs: a declaration that comes later in an enclosing scope never changes what a name refers to, even when the code with the name runs after it. A name with no such declaration, used or assigned, is the error ``undefined variable `x` `` at the name.
- Declaring a name twice in one scope (with `let`, `fn` or as a parameter) is the error `` `x` is already declared in this scope `` at the second declaration's name. Declaring a name that an enclosing scope declares (a builtin's name included) is fine and hides the outer one.
- `return` outside every function is the error `` `return` outside a function `` at the `return`.
- The checks go through the program in source order, left to right, and report the first problem.

### Running

**Values** are integers (64-bit in Tally; the tests never leave that range), the booleans `true` and `false`, strings, `nil`, lists, and functions. In error messages their types are `int`, `bool`, `string`, `nil`, `list` and `function`. No operation changes a list: `push` and `+` make new lists.

**Statements.**

- `let` evaluates its expression and creates the variable in the current scope. An assignment evaluates its expression and stores it in the variable the name refers to, whichever scope it is in.
- `fn name(...) { ... }` creates a function and stores it in a new variable `name`.
- The condition of an `if` or a `while` must be a bool: otherwise the error is `condition must be a bool, got int` (with the type) at the `if` or `while` keyword (for an `else if`, its own `if`). A `while` checks its condition before each run of its body.
- `for x in e { ... }` evaluates `e` once; it must be a list, otherwise the error is `` `for` needs a list, got string `` at the `for`. The body runs once per item, in order. Assigning to the variable `e` came from, or to `x`, doesn't change which items the loop visits.
- `return e;` and `return;` end the innermost function call that is running, from inside any loops and blocks, with the value of `e` or `nil`. A call whose body ends without `return` gives `nil`.
- An expression statement evaluates the expression and ignores its value.

**Scopes at run time.** Each time a block runs, its scope starts afresh with new variables; each call gets new variables for its parameters and its body; and each iteration of a `for` gets a new loop variable holding that iteration's item.

**Functions.** A function value (from a declaration or a function literal) remembers the scope it was created in. When it is called, its body sees that scope and the ones around it: the variables themselves, not copies of their values. It sees assignments made to them after it was created, and its own assignments are seen by everyone else. A function created in a loop body sees the variables of its own iteration.

```
fn make_counter() {
    let n = 0;
    return fn() {
        n = n + 1;
        return n;
    };
}
let a = make_counter();
let b = make_counter();
print(a(), a(), b(), a());    # 1 2 1 3
```

**Calls** evaluate the function, then the arguments from left to right, then check that the function is one (``cannot call int``) and that the number of arguments matches its parameters (`expected 2 arguments, got 1`, and `expected 1 argument, got 2` when one is expected). These errors are at the call's `(`.

**Operators.** Operands are evaluated from left to right, except as `and` and `or` say. Errors are at the operator.

- `+` adds two ints, joins two strings, or joins two lists.
- `-`, `*`, `/`, `%` and `**` take two ints.
- `/` divides and rounds toward negative infinity, and `%` gives the remainder that goes with it, `a - b * (a / b)`, which has the sign of the divisor: `7 / 2` is 3, `-7 / 2` is -4, `7 / -2` is -4, `-7 / -2` is 3; `7 % 3` is 1, `-7 % 3` is 2, `7 % -3` is -2, `-7 % -3` is -1. Dividing by zero, with `/` or `%`, is the error `division by zero`.
- `a ** b` is `a` multiplied by itself `b` times (`0 ** 0` is 1); a negative `b` is the error `negative exponent`.
- `==` and `!=` take any two values. Two values are equal when they have the same type and the same value; lists are equal item by item. A function equals only itself: the value one evaluation of a `fn` declaration or literal created, wherever it has been copied. Two builtins are equal when they are the same builtin. So `1 == true`, `nil == false` and `[0] == [false]` are all `false`.
- `<`, `<=`, `>` and `>=` compare two ints, or two strings character by character by Unicode code point (a string comes before any longer string that starts with it, and `"B" < "a"`).
- Prefix `-` takes an int, and `not` a bool.
- `and` and `or` evaluate their left operand, which must be a bool. If it decides the result (`false` for `and`, `true` for `or`), that is the result and the right operand isn't evaluated at all. Otherwise the right operand is evaluated, must be a bool, and is the result.
- Any other operand types are an error naming the operator and the operand types: ``cannot apply `+` to int and string``, ``cannot apply `-` to string`` for a prefix operator, and ``cannot apply `and` to int`` for the operand of `and` or `or` that isn't a bool. The types are checked before division by zero and negative exponents.

**Indexing** `target[index]` gives an item of a list, or a one-character string of a string (counting characters, not bytes). The target must be a list or a string (``cannot index int``), the index an int (`index must be an int, got string`), and `0 <= index < length` (`index 3 is out of range for length 3`; a negative index is out of range too), checked in that order. The errors are at the `[`.

**Builtins.** A builtin with the wrong number of arguments is the error `expected 1 argument, got 2` (or `arguments`, as for calls), checked before the argument types; all their errors are at the call's `(`.

- `print(a, b, ...)` takes any number of arguments, writes them as `display` shows them, separated by single spaces and followed by a newline, and returns `nil`.
- `len(x)`: the number of items of a list or of characters of a string; otherwise `` `len` needs a list or a string, got int ``.
- `push(xs, v)`: a new list, `xs` with `v` added at the end; `xs` must be a list, otherwise `` `push` needs a list, got string ``.
- `str(x)`: `x` as `display` shows it, as a string.
- `range(a, b)`: the list of ints from `a` up to `b`, not including `b` (empty when `b <= a`); both must be ints, otherwise `` `range` needs ints, got string `` names the type of the first one that isn't.

**Display** (`print` and `str`): an int in decimal, `true`, `false`, `nil`, a string as itself, and a list as `[`, its items separated by `, `, and `]`, where an item that is a string is written as a string literal by `quote`, and every other item as it displays (lists inside lists the same way). A declared function displays as `<fn NAME>`, a function literal as `<fn>`, and a builtin as `<builtin NAME>`. So `print("a", ["a", 1, [nil]])` prints `a ["a", 1, [nil]]`.

`quote(text)` writes `text` in double quotes, with `\`, `"`, newline and tab written as `\\`, `\"`, `\n` and `\t`, and every other character as it is.

### Formatting

`format_source` parses the program (it doesn't make the checks of *Names and scopes*) and writes it in the canonical layout:

- Each statement goes on a line of its own, indented by four spaces for each block it is inside, and every line ends with a newline. Comments and blank lines are dropped; an empty program gives `""`.
- The statements are written `let NAME = EXPR;`, `NAME = EXPR;`, `EXPR;`, `return EXPR;`, `return;`, `fn NAME(A, B) {...}`, `if COND {...}`, `while COND {...}`, `for NAME in EXPR {...}` and a bare `{...}`. An `if` with an else body continues with ` else {...}` after its `}`, or with ` else if ...` when the else body holds just one `if` statement (whether or not the source wrote `else if`).
- A block `{...}` is written as `{`, then its statements on the following lines one level deeper, then `}` on a line of its own at the indentation of the line the block started on. An empty block is `{`, a newline and `}`.
- Expressions: a binary operator has a single space on each side; `-` is written right before its operand (`-x`, `--x`); `not` is followed by one space; calls `f(a, b)` and lists `[a, b]` have `, ` between items, and indexing is `xs[i]`. Integers are written in decimal, strings by `quote`, and `true`, `false`, `nil` as they are.
- A function literal is written `fn(A, B) {`, then its statements one level deeper than the line its statement starts on, then `}` at that line's indentation, after which the rest of the expression continues:

```
print(apply(fn(x) {
    return x * 2;
}, 3));
```

**Parentheses.** No parentheses from the source are kept. An expression's level is its operator's level for a binary operator, 7 for `-x`, 3 for `not x`, and 9 for everything else. An operand is written in parentheses exactly when its level is lower than the minimum for its place:

| Place | Minimum level |
|---|---|
| left operand of an operator of level L that groups to the left (`or`, `and`, `+`, `-`, `*`, `/`, `%`) | L |
| right operand of an operator of level L that groups to the left | L + 1 |
| either operand of a comparison | 5 |
| left operand of `**` | 9 |
| right operand of `**` | 7 |
| operand of `-` | 7 |
| operand of `not` | 3 |
| the function of a call, and the list or string of an indexing | 9 |
| an argument, a list item, an index, or a statement's whole expression | none |

For example: `10 - (4 - 3)`, `a - b + c`, `a and (b and c)`, `(2 ** 3) ** 2`, `2 ** 3 ** 2`, `2 ** -1`, `(-2) ** 2`, `-2 ** 2`, `-(a * b)`, `(a < b) == c`, `not a == b`, `(not a) == b`, `a * (not b)`, `(a ** b)[0]`, `f(x)(y)`. Reading the written program back gives the same tree.

## Reported problems

1. `run` reports the error in this program on line 2, though `greting` is on line 3: it raises ``TallyError("2:7: undefined variable `greting`")`` instead of ``TallyError("3:7: undefined variable `greting`")``.

   ```
   let greeting = "Hello,
   world";
   print(greting);
   ```

2. This program prints `30`, `30`, `30` instead of `10`, `20`, `30`:

   ```
   let fs = [];
   for i in [1, 2, 3] {
       fs = push(fs, fn() { return i * 10; });
   }
   for f in fs {
       print(f());
   }
   ```

3. `format_source("print(10 - (4 - 3));")` returns `"print(10 - 4 - 3);\n"`, a program that prints 3 instead of 9.

There may be more than one bug behind these reports, and the reports may not show every bug. The hidden tests call `run` and `format_source` and catch `TallyError`. Reply with every file you change, in full.
