# Fix the tokenizer

The package below tokenizes a tiny expression language. `src/lexer.gls` has `Token`, `LexError` and `tokenize`; `src/printer.gls` has `render`, which writes tokens back as source text. Users have reported wrong results. Find and fix the bugs so that `tokenize` behaves as described here. Keep all signatures as they are.

## The language

`tokenize(source: String) -> Result[List[Token], LexError]` reads `source` from left to right:

- **Whitespace** (space, tab, `\r`, `\n`) separates tokens and is otherwise ignored.
- **Comments** start with `#` (outside a string) and run to the end of the line.
- **Words** are runs of ASCII letters, digits, `_` and `.`. A word that starts with a digit is a number: digits, optionally followed by `.` and at least one more digit, and nothing else: `Token.Number(text)` keeps the text as written (`"007"`, `"3.14"`). Any other word is an identifier, `Token.Ident(name)`, and may not contain `.`. A character that breaks these rules is reported as `UnexpectedChar` at its own position: `"12abc"` fails at the `a`, `"1.2.3"` at the second `.`, `"1."` and `".5"` at the `.`.
- **Strings** are enclosed in double quotes, and `Token.Str(value)` holds the decoded text. Inside them, `\"` is a quote, `\\` a backslash, `\n` a newline and `\t` a tab. Any other escape is `BadEscape(position)`, at the backslash. A string that isn't closed before the end of the input (including one ending in a lone backslash) is `UnterminatedString(position)`, at the opening quote.
- **Operators** are `Token.Op(symbol)`: the two-character operators `==`, `!=`, `<=`, `>=`, `&&` and `||`, and the one-character operators `+ - * / % = ! < >`. Two characters that form a two-character operator are always read as one.
- `(` and `)` are `Token.LParen` and `Token.RParen`.
- Any other character is `UnexpectedChar(ch, position)`.

Positions are 0-based character indices into `source`. Tokenizing stops at the first error.

## Reported problems

1. `tokenize("total + 1")` returns `Ok([Token.Ident(name: "total"), Token.Op(symbol: "+")])`.
2. `tokenize("(a <= b)")` returns `Token.Op(symbol: "<")` followed by `Token.Op(symbol: "=")` instead of one `<=` operator.
3. `tokenize` on the source text `print("a \"quoted\" word")` fails with `LexError.UnexpectedChar(ch: '\\', position: 17)`.

There may be more than one bug behind these reports. `render` is correct. No capabilities are needed. Reply with every file you change, in full.
