# Evaluate a spreadsheet

Write the Python module `sheet.py`. It parses spreadsheet formulas and evaluates a whole sheet: each cell's raw text goes in, each cell's display text comes out.

## What to implement

```python
from dataclasses import dataclass


@dataclass(frozen=True)
class Num:
    """A number literal in units of 0.0001: 2.5 is Num(25000)."""
    units: int


@dataclass(frozen=True)
class Str:
    """A string literal, with "" already turned into "."""
    text: str


@dataclass(frozen=True)
class Ref:
    """A cell reference, normalized: b07 is Ref("B7")."""
    cell: str


@dataclass(frozen=True)
class Range:
    """first:last, both corners normalized, in the order written."""
    first: str
    last: str


@dataclass(frozen=True)
class Neg:
    """Unary minus."""
    operand: "Expr"


@dataclass(frozen=True)
class Percent:
    """Postfix %."""
    operand: "Expr"


@dataclass(frozen=True)
class Binary:
    """op is one of + - * / ^ & = <> < <= > >=."""
    op: str
    left: "Expr"
    right: "Expr"


@dataclass(frozen=True)
class Call:
    """A function call; name is upper-cased."""
    name: str
    args: list["Expr"]


Expr = Num | Str | Ref | Range | Neg | Percent | Binary | Call


def parse_formula(text: str) -> Expr | None:
    """Parses a formula's text (everything after the leading =); None if it is malformed."""


def format_number(units: int) -> str:
    """The display form of a number given in units of 0.0001."""


def evaluate(cells: dict[str, str]) -> dict[str, str]:
    """Evaluates a sheet: cell name -> raw text in, cell name -> display text out."""
```

Include the eight dataclasses and `Expr` exactly as shown.

## Numbers

Numbers are exact decimals with 4 fractional digits. Hold one as an `int` count of units of 0.0001: 2.5 is 25000, -0.0003 is -3. Don't use `float`: some tests have answers that binary floating point gets wrong. (`decimal` or `fractions` work if you round exactly as described, but note that the built-in `round()` and the `decimal` module's default context round halves to even, which is not the rule here.)

**Rounding.** When a result has more than 4 fractional digits, it is rounded to 4, **half away from zero**: 0.00015 becomes 0.0002, -0.00015 becomes -0.0002, and 0.000149 becomes 0.0001. This applies to number literals (`1.00005` is 1.0001, `0.99995` is 1), to the result of every `*`, `/` and `%`, to every step of `^`, and to AVERAGE and ROUND.

**Size.** In the tests, every number (literal, cell value or intermediate result) is below 10^9 in magnitude, and the two operands of every multiplication have a product below 10^10 in magnitude.

**`format_number`** writes an optional `-`, the integer part (`0` if it is zero), and then, only if the fractional part isn't zero, a `.` and the fractional digits without trailing zeros. 25000 gives `2.5`, -25000 gives `-2.5`, 10000 gives `1`, -1 gives `-0.0001`, 1230000 gives `123`, 1001 gives `0.1001`, and 0 gives `0`. `-0` is never written.

## Cells

- A cell name is a column letter `A`–`Z` followed by a row number from 1 to 99: the grid runs from `A1` to `Z99`. The input dict's keys are always valid names without leading zeros, in either case (`b7`), and never two keys for the same cell. The output uses upper case (`B7`).
- The raw text decides what a cell holds:
  - `""`: the cell is **empty**, exactly as if it were missing from the dict.
  - Text that starts with `=`: a **formula**. The text after the `=` is parsed by `parse_formula`.
  - Text that is *exactly* an optional `-`, one or more digits `0`–`9`, and optionally a `.` followed by one or more digits: a **number**, rounded to 4 places. `007`, `-0`, `1.50` and `-2.00005` are numbers. ` 5`, `5 `, `+5`, `.5`, `5.`, `1e3`, `1_000`, `1,000`, `50%`, `inf` and `nan` are not. Note that `int()`, `float()` and `Decimal()` accept several of these: check the syntax yourself.
  - Anything else: **text**, kept exactly, spaces included. ` =1` is text, because it doesn't start with `=`.
- The output has an entry for every cell that isn't empty, and only those. A number cell shows `format_number` of its value (`007` shows `7`, `1.50` shows `1.5`, `-0` shows `0`). A text cell shows its text. A formula cell shows its value: a number through `format_number`, a text as itself (even `""`), an error as its code.

## Formula syntax

Spaces and tabs between tokens are ignored. The tokens are:

- **Number literal:** one or more digits, optionally followed by `.` and one or more digits: `3`, `0.25`, `007.5`. `.5` and `5.` are malformed. There are no negative literals: `-3` is unary minus applied to `3`. A literal with more than 4 fractional digits is rounded: `1.00005` parses to `Num(10001)`.
- **String literal:** text between double quotes. Inside, `""` stands for one `"` character, and there are no other escapes: `"say ""hi"""` is the text `say "hi"`. A string without its closing quote is malformed.
- **Word:** an ASCII letter followed by any number of ASCII letters and digits: `SUM`, `A1`, `b07`, `LOG10`, `A1B2`.
  - A word followed by `(` (spaces between them are allowed) is a **function name**. The call's `name` is the word in upper case.
  - Otherwise, a word made of one or more letters followed by one or more digits is a **reference**. Any other word (`TRUE`, `A`, `A1B2`) is malformed.
- **Operators and punctuation:** `+ - * / ^ % & = <> < <= > >= ( ) , :`. `<>`, `<=` and `>=` are single tokens, with no space inside. Any other character (`!`, `$`, `'`, `;`, a `.` outside a number) is malformed.

**References.** A reference is normalized to its letters in upper case followed by its digits with leading zeros removed (one `0` is kept if all the digits are zeros): `b07` becomes `B7`, `aa1` becomes `AA1`, `a000` becomes `A0`. It is **valid** if it names a cell of the grid, one letter and a row from 1 to 99: `B7` and `Z99` are valid, but `A0`, `A100` and `AA1` are not. Invalid references parse normally and fail only when evaluated.

**Ranges.** A reference, `:` and another reference form a range, `Range(first, last)`, with both corners normalized and kept in the order written: `b3:A01` is `Range("B3", "A1")`. Spaces around the `:` are allowed. Only a reference may stand on either side of the `:`: `A1:5`, `(A1):B2` and `A1:B2:C3` are malformed.

**Precedence**, from lowest to highest:

| Level | Operators | Associativity | Example |
|---|---|---|---|
| 1 (lowest) | `=` `<>` `<` `<=` `>` `>=` | left | `1<2<3` is `(1<2)<3` |
| 2 | `&` | left | `1+2&3` is `(1+2)&3` |
| 3 | binary `+` `-` | left | `1-2-3` is `(1-2)-3` |
| 4 | `*` `/` | left | `8/4/2` is `(8/4)/2` |
| 5 | `^` | **left** | `2^3^2` is `(2^3)^2` |
| 6 | postfix `%` | may repeat | `5%%` is `(5%)%`, `2^50%` is `2^(50%)`, `-50%` is `(-50)%` |
| 7 | unary `-` | prefix, may repeat | `-2^2` is `(-2)^2`, `2^-1` is `2^(-1)`, `--1` is `-(-1)` |
| 8 (highest) | literal, reference, range, call, `( ... )` | | |

As in Excel, and unlike most programming languages, unary minus binds tighter than `^` and `^` groups to the left: `-2^2` is 4, `2^3^2` is 64, `2*-3^2` is `2*((-3)^2)`, which is 18, and `0-2^2` is -4. `%` binds looser than unary minus and tighter than `^`: it applies to a unary-minus expression, so `-50%` parses to `Percent(Neg(Num(500000)))` and `-(50%)` to `Neg(Percent(...))`, and an operand of `^` may end in `%`. There is no unary `+`: `+1` is malformed. Comparisons are lowest, so `1=1&""` is `1=(1&"")`.

A call is a function name, `(`, zero or more argument expressions separated by commas, and `)`. `F()` has no arguments. An empty argument (`SUM(1,,2)`, `SUM(1,)`, `SUM(,1)`) is malformed. Parentheses leave no trace in the tree: `(1+2)` and `1+2` parse to the same `Expr`, and so do `SUM((A1:B2))` and `SUM(A1:B2)`.

The whole text must be exactly one expression. An empty text, a missing operand, an unbalanced parenthesis or a leftover token (`1 2`, `1)`) is malformed. `parse_formula` returns `None` for every malformed formula, and a formula cell whose text is malformed has the value `#PARSE!`.

## Values

A value is a number, a text, an error, or the **empty value**. There are six errors, shown as `#DIV/0!`, `#REF!`, `#NAME?`, `#VALUE!`, `#PARSE!` and `#CYCLE!`.

**A cell's value.** An empty cell has the empty value. A number cell has its number, and a text cell its text. A formula cell has the value of its formula, except that the empty value becomes the number 0: with A1 empty, `=A1` shows `0`, and other formulas see the number 0 when they refer to that cell. A malformed formula is `#PARSE!`, and a cell on a cycle is `#CYCLE!` (see Cycles).

**Evaluating an expression.**
- `Num` is its number and `Str` its text.
- `Ref` is `#REF!` if the reference is invalid, and otherwise the referenced cell's value (the empty value for an empty cell).
- `Range` is `#VALUE!` everywhere except directly as an argument of SUM, MIN, MAX, COUNT or AVERAGE, or as the first argument of COUNTIF or the first or third argument of SUMIF: `=A1:A2`, `=-A1:A2` and `=ROUND(A1:A2, 0)` are `#VALUE!`.

**Conversions.**
- *To a number:* a number is itself, and the empty value is 0. A text that is *exactly* a number in the syntax of number cells becomes that number, rounded to 4 places: `"5"` is 5, `"-0.50"` is -0.5, `"007"` is 7. Any other text (`""`, `" 5"`, `"+5"`, `"1e3"`, `"abc"`) is `#VALUE!`. An error stays itself.
- *To text:* a number is written by `format_number`, a text is itself, the empty value is `""`, and an error stays itself.

**Operators.** Both operands are evaluated, the left one first. If either value is an error, the result is that error (the left one if both are). Only then is the operator applied, and it may fail:

- `+`, `-`, `*`, `/` and unary `-` convert their operands to numbers, so `="5"+1` is 6 and `="a"+1` is `#VALUE!`. `*` and `/` round their result. Dividing by zero gives `#DIV/0!`.
- `%` converts its operand to a number and divides it by 100, rounding as `/` does: `=50%` is 0.5, `=0.005%` is 0.0001, `="50"%` is 0.5.
- `^` converts both operands to numbers. The exponent must be a whole number, otherwise the result is `#VALUE!`. For an exponent n ≥ 0, start from 1 and multiply by the base n times, rounding after each multiplication exactly as `*` does. So `0.5^6` is 0.0157 (from 0.0313 × 0.5), not 0.015625 rounded to 0.0156. `0^0` is 1. For a negative exponent -n, compute the n-th power that way, then divide 1 by it as `/` does: `#DIV/0!` if the power is 0. Exponents in the tests are at most 30 in magnitude.
- `&` converts both operands to text and joins them: `=1/4&"x"` is `0.25x`. The result is text; arithmetic converts it back when it is exactly a number, so `=(1&2)+1` is 13, but `=(1&" ")+1` is `#VALUE!`.
- Comparisons give the number 1 for true and 0 for false.
  - If one operand is the empty value, it's replaced by `""` when the other is text, and by 0 otherwise (two empty values are equal).
  - Two numbers compare by value.
  - Two texts compare case-insensitively: change ASCII `A`–`Z` to lower case, then compare character by character by code point, a proper prefix being smaller. `"a"="A"` is 1, `"apple"<"Banana"` is 1 and `"_"<"a"` is 1.
  - A number is smaller than every text and never equal to one: `1<"a"` is 1, `"1"=1` is 0 and `""<0` is 0. Comparisons never convert text to a number, so `=(1&2)=12` is 0.

So `="a"+1/0` is `#DIV/0!`, because both operands are evaluated before the `+` looks at their types, while `=("a"+1)+1/0` is `#VALUE!`, because the left operand is already an error.

**Functions.** The functions are SUM, MIN, MAX, COUNT, AVERAGE, ROUND, IF, COUNTIF and SUMIF, in any case. A call is checked in this order:

1. An unknown name gives `#NAME?`, and the arguments aren't evaluated: `=FOO(1/0)` is `#NAME?`.
2. The wrong number of arguments gives `#VALUE!`, and the arguments aren't evaluated: `=IF(1/0, 1)` is `#VALUE!`. SUM, MIN, MAX, COUNT and AVERAGE need at least one argument, ROUND and COUNTIF exactly 2, SUMIF 2 or 3, and IF exactly 3.
3. Then the arguments are evaluated, as described for each function.

**SUM, MIN, MAX, COUNT, AVERAGE.** The arguments are taken from left to right, and each one contributes items:
- An argument that is a `Ref` or a `Range` contributes the values of its cells. A range covers every cell of the rectangle between its two corners, whichever corners are given (`A1:B3`, `B3:A1` and `A3:B1` are the same), taken row by row from the top and from left to right within a row: A1, B1, A2, B2, A3, B3. A number counts, a text (even the text `5` that the formula `="5"` produces) or an empty cell is skipped, and an error is an error item. If the reference or either corner of the range is invalid, the argument contributes the single error item `#REF!` instead.
- Any other argument is evaluated and converted to a number: a number counts (so the empty value counts as 0 and `"3"` counts as 3), and an error, including the `#VALUE!` from text that isn't a number, is an error item.

Then:
- SUM, MIN, MAX and AVERAGE: if there is an error item, the result is the first one in that order. Otherwise SUM adds the numbers (0 if there are none), MIN and MAX give the smallest and the largest number (0 if there are none), and AVERAGE divides the sum by the count of numbers, rounding as `/` does (`#DIV/0!` if there are none).
- COUNT gives the number of numbers. It never gives an error: error items, text and empty cells just aren't counted.

**ROUND(x, digits).** Evaluate `x` and convert it to a number, then do the same with `digits`; the first error is the result (`=ROUND("a", 1/0)` is `#VALUE!`). `digits` is truncated toward zero to a whole number (1.9 gives 1, -0.5 gives 0). The result is `x` rounded to `digits` fractional digits, half away from zero. A negative `digits` rounds to tens, hundreds and so on: `ROUND(1250, -2)` is 1300 and `ROUND(-2.5, 0)` is -3. With `digits` 4 or more, `x` is unchanged. `digits` in the tests is between -12 and 12.

**IF(cond, a, b).** Evaluate `cond` and convert it to a number: an error (including the `#VALUE!` from text that isn't a number) is the result. If it isn't 0, the result is the value of `a`, otherwise the value of `b`, unchanged: it may be text, an error or the empty value (`=IF(1, A1, 0)&"x"` is `x` when A1 is empty). The other branch isn't evaluated, so an error there doesn't matter: `=IF(1, 2, 1/0)` is 2.

**Criteria.** COUNTIF and SUMIF test cell values against a criterion. The criterion's value gives an operator and an operand:

- A number: the operator is `=` and the operand is that number.
- The empty value: the operator is `=` and the operand is the text `""`.
- A text: if it starts with `<=`, `>=`, `<>`, `<`, `>` or `=` (the two-character ones are tried first), that is the operator and the rest of the text is the operand; otherwise the operator is `=` and the whole text is the operand. Then, if the operand is exactly a number in the syntax of a number cell, it becomes that number, rounded to 4 places. So `"3"`, `"=3"`, `"<>007"` and `">=-1.5"` have number operands, and `"= 3"`, `">1e3"` and `">"` have the text operands ` 3`, `1e3` and `""`.

A value **meets** a criterion by these rules. An error meets only `<>`.

- `=` with a number operand: a number equal to it, or a text that is exactly a number (as above) equal to it. The empty value doesn't.
- `=` with the text operand `""`: the empty value and the text `""`.
- `=` with any other text operand: a text that matches the operand as a pattern (below). A number never does.
- `<>`: every value that `=` with the same operand doesn't meet, including the empty value and errors.
- `<`, `<=`, `>`, `>=` with a number operand: a number that compares that way with it. With a text operand: a text that compares that way with it, compared as the comparison operators compare two texts, with no patterns. Nothing else meets them: not the empty value, and not a text that is a number when the operand is a number.

A **pattern** matches a text when it matches the whole text, ignoring case as text comparisons do (ASCII `A`–`Z` only). `*` matches any run of characters, including none; `?` matches exactly one character; `~` followed by `*`, `?` or `~` matches that second character itself; and any other character, including a `~` that isn't followed by one of those three, matches only itself. `fnmatch` and `re` have other rules (`fnmatch` gives `[` a meaning and knows no `~`, and `re` gives meaning to many characters), so don't rely on one as it is.

**COUNTIF(range, criterion)** counts the cells of `range` whose values meet the criterion. `range` must be a `Ref` or a `Range`; anything else gives `#VALUE!`, and an invalid reference or corner gives `#REF!`, before anything is evaluated. Then `criterion` is evaluated (an error is the result), and the cells are tested. The count is a number.

**SUMIF(range, criterion, sum_range)** adds up the numbers that go with the cells of `range` whose values meet the criterion. Without `sum_range`, they are taken from `range` itself.

1. Check `range` as COUNTIF does, then check `sum_range` the same way. The **sum area** has as many rows and columns as `range`, and its top-left corner is the top-left corner of `sum_range`, whatever the size of `sum_range`: with `range` A1:B3, `sum_range` D5 and `sum_range` E9:D5 both give the sum area D5:E7. If the sum area reaches past column Z or row 99, the result is `#REF!`.
2. Evaluate `criterion`; an error is the result.
3. Go through the cells of `range` row by row, from the top and from left to right within a row. For each one whose value meets the criterion, take the value of the cell in the same position of the sum area: a number is added, an error is the result (the first such error in this order), and a text or the empty value is skipped. When a cell doesn't meet the criterion, its partner in the sum area isn't looked at.
4. The result is the sum, 0 if nothing was added.

## Cycles

A formula cell **refers to** every cell named by a valid `Ref` anywhere in its parsed formula, and to every cell of every `Range` anywhere in it whose two corners are valid. This includes IF branches that aren't taken, arguments of unknown functions, and ranges in places where they evaluate to `#VALUE!`. Invalid references, ranges with an invalid corner, and malformed formulas refer to nothing. A SUMIF call with three arguments whose first and third arguments are each a valid `Ref` or a `Range` with valid corners also refers to every cell of its sum area that is in the grid: `=SUMIF(A1:A3, 1, B1)` refers to A1, A2, A3, B1, B2 and B3, and `=SUMIF(A1:A3, 1, B98)` to A1, A2, A3, B98 and B99.

A cell is **on a cycle** if following "refers to" from it can lead back to the cell itself. A formula that refers to its own cell is on a cycle.

- Every cell on a cycle has the value `#CYCLE!`, and its formula isn't evaluated.
- Every other cell is evaluated normally. When it refers to a cell on a cycle, it sees the value `#CYCLE!`, which propagates, or doesn't, like any other error. With A1 and B1 on a cycle, `=A1+1` is `#CYCLE!`, but `=COUNT(A1:B1)` is 0 and `=IF(1, 5, A1)` is 5.
- So `A1: =IF(1, 5, A1)` is `#CYCLE!` even though the branch isn't taken, `A2: =SUM(A1:A3)` is `#CYCLE!`, and `A1: =SUM(A1:A100)` is `#REF!`, since its range is invalid and refers to nothing.

The result must not depend on the order of the input dict's entries. Sheets in the tests have at most 300 cells that aren't empty, and no chain of references is longer than 100 cells.
