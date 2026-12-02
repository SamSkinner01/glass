# Fix the tokenizer

The package below tokenizes a tiny expression language. `lexer.py` has the token dataclasses (`Number`, `Ident`, `Str`, `Op`, `LParen`, `RParen`), the `LexError` exception and `tokenize`; `printer.py` has `render`, which writes tokens back as source text. Users have reported wrong results. Find and fix the bugs so that `tokenize` behaves as described here. Keep all signatures as they are.

## The language

`tokenize(source: str) -> list[Token]` reads `source` from left to right, raising `LexError` on the first error:

- **Whitespace** (space, tab, `\r`, `\n`) separates tokens and is otherwise ignored.
- **Comments** start with `#` (outside a string) and run to the end of the line.
- **Words** are runs of ASCII letters, digits, `_` and `.`. A word that starts with a digit is a number: digits, optionally followed by `.` and at least one more digit, and nothing else: `Number(text)` keeps the text as written (`"007"`, `"3.14"`). Any other word is an identifier, `Ident(name)`, and may not contain `.`. A character that breaks these rules raises `LexError("unexpected_char", position, char)` at its own position: `"12abc"` fails at the `a`, `"1.2.3"` at the second `.`, `"1."` and `".5"` at the `.`.
- **Strings** are enclosed in double quotes, and `Str(value)` holds the decoded text. Inside them, `\"` is a quote, `\\` a backslash, `\n` a newline and `\t` a tab. Any other escape raises `LexError("bad_escape", position)`, at the backslash. A string that isn't closed before the end of the input (including one ending in a lone backslash) raises `LexError("unterminated_string", position)`, at the opening quote.
- **Operators** are `Op(symbol)`: the two-character operators `==`, `!=`, `<=`, `>=`, `&&` and `||`, and the one-character operators `+ - * / % = ! < >`. Two characters that form a two-character operator are always read as one.
- `(` and `)` are `LParen()` and `RParen()`.
- Any other character raises `LexError("unexpected_char", position, char)`.

Positions are 0-based character indices into `source`.

## Reported problems

1. `tokenize("total + 1")` returns `[Ident(name='total'), Op(symbol='+')]`.
2. `tokenize("(a <= b)")` returns `Op('<')` followed by `Op('=')` instead of one `<=` operator.
3. `tokenize` on the source text `print("a \"quoted\" word")` raises `LexError("unexpected_char", position=17, char="\\")`.

There may be more than one bug behind these reports. `render` is correct. Reply with every file you change, in full.
