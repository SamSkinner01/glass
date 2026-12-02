# Split a group's expenses across currencies

Write two Python modules, `money.py` and `split.py`. A group of friends shares expenses paid in several currencies. `split` reads a text ledger of those expenses, converts each one into a settlement currency, shares it among the people it was for, works out every member's balance, and settles the debts with a list of transfers. `money` holds the amount arithmetic: currencies, parsing, formatting and conversion.

## Currencies

The known currencies are exactly these six codes (uppercase: `usd` isn't one of them):

| Code | Decimals |
|---|---|
| `USD` | 2 |
| `EUR` | 2 |
| `GBP` | 2 |
| `CHF` | 2 |
| `JPY` | 0 |
| `KWD` | 3 |

Every amount of money is an `int` count of its currency's minor unit: 12.34 USD is `1234`, 4,500 JPY is `4500`, 1.5 KWD is `1500`.

## `money.py`

```python
class AmountError(Exception):
    """Why an amount couldn't be parsed.

    kind is "malformed", "grouping", "leading_zero", "too_many_decimals" or "too_large";
    allowed is the number of decimals the currency allows, set only for "too_many_decimals".
    """

    def __init__(self, kind: str, allowed: int | None = None):
        super().__init__(kind, allowed)
        self.kind = kind
        self.allowed = allowed


def decimals_of(code: str) -> int | None:
    """The number of decimals of the currency `code`, or None if the code isn't known."""


def parse_amount(text: str, decimals: int) -> int:
    """Parses an amount with at most `decimals` decimals into minor units; raises AmountError."""


def format_amount(minor: int, decimals: int) -> str:
    """Formats minor units with thousands separators and exactly `decimals` decimals."""


def parse_rate(text: str) -> int | None:
    """Parses an exchange rate such as "1.0843" into millionths; None if it isn't valid."""


def convert(minor: int, from_decimals: int, to_decimals: int, rate: int) -> int:
    """Converts `minor` units at `rate` millionths into target minor units, rounding half to even."""
```

Include the `AmountError` class exactly as shown.

### `parse_amount`

`text` is used exactly as given, without trimming, and `decimals` is 0, 2 or 3. An amount is an optional sign (`+` or `-`), then an integer part, then optionally a `.` and a fraction part. Check these in order and raise the first error:

1. `AmountError("malformed")` if, looking at the text after the sign: it is empty; it has a character other than the ASCII digits, `,` and `.`; it has more than one `.`; the integer part (before the `.`) is empty; or there is a `.` and the fraction part (after it) is empty or contains a `,`. Examples: `""`, `"-"`, `"--5"`, `"+-5"`, `" 5"`, `"1 000"`, `"1e3"`, `"1.2.3"`, `".5"`, `"5."`, `"1.000,5"`.
2. `AmountError("grouping")` if the integer part contains a `,` and isn't 1 to 3 digits followed by one or more groups of a `,` and exactly 3 digits. `"1,23"`, `",123"`, `"123,"`, `"1,,234"`, `"1234,567"` and `"12,3456"` are `"grouping"`; `"1,234"` and `"12,345,678"` are fine.
3. `AmountError("leading_zero")` if the integer part's digits (commas left out) are more than one digit and the first is `0`: `"007"`, `"00.50"`, `"0,123"`. A lone `0`, as in `"0.50"` or `"-0"`, is fine.
4. `AmountError("too_many_decimals", allowed=decimals)` if the fraction part has more than `decimals` digits. With 0 decimals, any fraction part is too many: `parse_amount("5.0", 0)` raises `AmountError("too_many_decimals", allowed=0)`.
5. `AmountError("too_large")` if the integer part has more than 9 digits (commas not counted).

Otherwise the result is the integer part times 10**`decimals`, plus the fraction part padded on the right with zeros to `decimals` digits, negated after a `-`. With 2 decimals `"12.5"` is `1250` and `"-0.00"` is `0`; with 3 decimals `"-1,234.5"` is `-1234500`; with 0 decimals `"+7"` is `7`.

"ASCII digits" means `0` to `9` only: `str.isdigit()` and `int()` also accept other digits, such as `"²"` or `"٣"`.

### `format_amount`

A `-` if `minor` is negative, then the whole units of its magnitude with a `,` between groups of three digits counted from the right, then, only if `decimals` is greater than 0, a `.` and the remaining minor units as exactly `decimals` digits.

| `minor` | `decimals` | Result |
|---|---|---|
| 123456 | 2 | `"1,234.56"` |
| -5 | 2 | `"-0.05"` |
| 0 | 2 | `"0.00"` |
| 100000000 | 2 | `"1,000,000.00"` |
| -1234567 | 0 | `"-1,234,567"` |
| 999 | 0 | `"999"` |
| -1234 | 3 | `"-1.234"` |

### `parse_rate`

A rate is 1 to 4 ASCII digits, optionally followed by a `.` and 1 to 6 ASCII digits, and nothing else: no sign, no `,`, no spaces. The result is the rate in millionths: `"1"` is `1000000`, `"1.0843"` is `1084300`, `"0.006142"` is `6142`, `"162.84"` is `162840000`, `"0012.5"` is `12500000`. Anything else is `None`, and so is a rate equal to zero: `""`, `"1."`, `".5"`, `"-1"`, `"1,5"`, `"10000"`, `"1.0000001"`, `"0"` and `"0.000000"` all give `None`.

### `convert`

`rate` is in millionths: one major unit of the source currency is worth `rate` / 1,000,000 major units of the target currency. The exact converted amount, in target minor units, is

```
minor × rate × 10**to_decimals / 10**(from_decimals + 6)
```

It is rounded to an integer **half to even**: to the nearest integer, and when it lies exactly halfway between two integers, to the even one of them. Rounding is symmetric about zero: a negative amount is rounded like its magnitude, then negated.

| Call | Exact value | Result |
|---|---|---|
| `convert(minor=1007, from_decimals=2, to_decimals=2, rate=500000)` | 503.5 | 504 |
| `convert(minor=1005, from_decimals=2, to_decimals=2, rate=500000)` | 502.5 | 502 |
| `convert(minor=-1007, from_decimals=2, to_decimals=2, rate=500000)` | -503.5 | -504 |
| `convert(minor=4500, from_decimals=0, to_decimals=2, rate=6142)` | 2763.9 | 2764 |
| `convert(minor=1234, from_decimals=3, to_decimals=2, rate=2981234)` | 367.88427… | 368 |
| `convert(minor=1234, from_decimals=2, to_decimals=0, rate=162840000)` | 2009.4456 | 2009 |

Compute exactly, with integers or `decimal.Decimal`: `float` arithmetic gets halfway cases wrong (`round()` rounds the binary value, which is rarely exactly halfway).

## `split.py`

```python
from dataclasses import dataclass


@dataclass(frozen=True)
class Expense:
    """One expense line of the ledger, converted and shared."""
    line: int
    date: str
    payer: str
    amount: int
    currency: str
    converted: int
    shares: list[tuple[str, int]]
    description: str


@dataclass(frozen=True)
class Ledger:
    """A whole ledger after parsing."""
    members: list[str]
    settlement: str
    expenses: list[Expense]


@dataclass(frozen=True)
class Transfer:
    """One payment of the settlement: `debtor` pays `creditor` `amount` settlement minor units."""
    debtor: str
    creditor: str
    amount: int


class LedgerError(Exception):
    """Why a ledger was rejected: line is 1-based, or 0 for a problem that isn't on a line."""

    def __init__(self, line: int, message: str):
        super().__init__(line, message)
        self.line = line
        self.message = message


def split_amount(amount: int, weights: list[tuple[str, int]]) -> list[tuple[str, int]]:
    """Splits `amount` among the named weights by the largest-remainder method."""


def parse_ledger(text: str, rates: dict[str, str], settlement: str) -> Ledger:
    """Reads, converts and shares every expense of the ledger; raises LedgerError."""


def balances(ledger: Ledger) -> list[tuple[str, int]]:
    """Each member's balance in settlement minor units, in the order of members."""


def settle(balances: list[tuple[str, int]]) -> list[Transfer]:
    """The transfers that bring every balance to zero: exact matches first, then the greedy rule."""


def report(text: str, rates: dict[str, str], settlement: str) -> str:
    """The expenses, balances and transfers of the ledger as text; raises LedgerError."""
```

Include the four classes exactly as shown; `split.py` imports what it needs from `money`. The hidden tests build and compare values of the three dataclasses: `shares` and the results of `split_amount` and `balances` are lists of tuples.

### The ledger

```
# Lisbon trip
members alice bob carol dave

2026-03-01 | alice | 120.00 EUR | equal | Dinner at Ramiro
2026-03-02 | bob   | 4,500 JPY  | weights alice:2 bob:1 | Taxi
2026-03-03 | carol | 30.000 KWD | percent alice:33.33 bob:33.33 carol:33.34 | Hotel deposit for the first night
2026-03-04 | dave  | 50.00 USD  | exact alice:20.00 dave:30.00 | Tickets | museum
2026-03-05 | alice | -20.00 EUR | equal alice bob | Refund
```

`rates` maps a currency code to its rate into the settlement currency, as text for `parse_rate`; rate lines in the ledger can change it later. With `settlement="EUR"`, the entry `"USD": "0.921053"` means that 1 USD is worth 0.921053 EUR.

`parse_ledger` checks everything in the order below and raises the first problem as `LedgerError(line, message)`, with exactly the messages shown. A message quotes the offending text between double quotes, as in the examples, where `"eve"` or `"1,23.00"` stand for whatever the text was.

**First, with line 0:**
1. `settlement` must be a known code: `unknown currency "XYZ"`.
2. Then each entry of `rates`, in the dict's order: its key must be a known code (`unknown currency "ABC"`), and then its text must be a valid rate for `parse_rate` (`invalid rate "1,5" for GBP`). An entry for the settlement currency itself is checked like the others but never used.

**Then the lines.** Split `text` on `"\n"`; line numbers count every line, starting at 1. Trim each line's leading and trailing whitespace (which removes a `\r`). A line that is then empty, or starts with `#`, is skipped. Only whole lines are comments: a `#` anywhere else, as in a description, is ordinary text. The first line that isn't skipped is the members line. After it, a line whose first word is `rate` is a rate line, a line whose first word is `join` or `leave` is a membership line, and every other line is an expense line. If every line is skipped, the result is line 0, `missing members line`.

**The members line** is the word `members` followed by the member names, all separated by runs of whitespace.
1. If its first word isn't exactly `members`: `expected a members line`.
2. If there are no names: `no members`.
3. Then each name, left to right: it must be valid (`invalid name "Bob"`), and it must not be listed twice (`duplicate member "bob"`, at its second appearance). A valid name is 1 to 10 characters, each a lowercase ASCII letter or an ASCII digit, and the first a letter.

**Membership lines** change who the current members are, for the lines after them. The names of the members line are the first current members. Everyone who has ever been a member is ordered by first appearance: the members line, then each `join` of a new name. This is *the order of members*: `Ledger.members` lists them all in that order, including those who left, and so do `balances` and the report.
- `join NAME` makes NAME a current member. Checks, in order: the line must have exactly two words, otherwise `invalid join line "join ann ben"`, quoting the trimmed line; NAME must be a valid name, as on the members line: `invalid name "Bob"`; NAME must not be a current member: `duplicate member "bob"`. A former member may join again and keeps their place in the order of members.
- `leave NAME` makes NAME a former member. Checks, in order: the line must have exactly two words, otherwise `invalid leave line "leave"`; NAME must be a current member: `unknown member "eve"` for a name that never was a member, `member "bob" has left` for a former member; NAME must not be the only current member: `no members`.

**A rate line** is `rate CODE VALUE`, such as `rate USD 0.93`. It changes the rate of CODE for the expense lines after it (not for those before it), replacing the rate from `rates` or from an earlier rate line. Checks, in order:
1. It must have exactly three words: otherwise `invalid rate line "rate USD"`, quoting the trimmed line.
2. The code must be known: `unknown currency "usd"`.
3. The value must be a valid rate for `parse_rate`: `invalid rate "1,5" for USD`.

A rate line for the settlement currency is checked like the others but changes nothing.

**An expense line** is `DATE | PAYER | AMOUNT CODE | SHARING | DESCRIPTION`. It is split at its first four `|`: the description is everything after the fourth `|`, so it may contain `|`. Every field is trimmed. Checks, in order:
1. Fewer than four `|`: `expected 5 fields, found 3`, where the number is the count of `|` plus one.
2. The date must be `YYYY-MM-DD`: exactly 10 characters, a 4-digit year from 0001, `-`, a 2-digit month from 01 to 12, `-`, a 2-digit day from 01 to the number of days in that month. February has 29 days in a leap year: one divisible by 4, except years divisible by 100 but not by 400. Otherwise: `invalid date "2026-02-29"`. (`datetime.date.fromisoformat` accepts more than this, such as `20260301` and `2026-W09-1`, and `strptime` with `%Y-%m-%d` accepts `2026-3-1`, so don't rely on them.)
3. Dates may repeat but must not go backwards. A date before the previous expense's date: `date 2026-03-01 is before 2026-03-04` (this line's date, then the previous one).
4. The payer must be a current member: `unknown member "eve"` for a name that never was a member, `member "bob" has left` for a former member.
5. The amount field must be exactly two words separated by whitespace, the amount and then the code: otherwise `invalid amount field "120.00EUR"` (the trimmed field).
6. The code must be known: `unknown currency "usd"`.
7. The amount is parsed with `parse_amount` and the code's decimals. On an error: `invalid amount "1,23.00": REASON`, where REASON is `not a number` for `"malformed"`, `misplaced thousands separator` for `"grouping"`, `leading zero` for `"leading_zero"`, `at most 2 decimals` for `"too_many_decimals"` with `allowed=2` (`at most 0 decimals` for 0) and `more than 9 digits before the decimal point` for `"too_large"`.
8. The amount must not be zero: `amount must not be zero`. A negative amount is a refund and is allowed.
9. Unless the code is the settlement currency, a rate for it must be in effect at this line, from `rates` or from a rate line above: `no rate for GBP`.
10. The sharing field, as below.

The description has no rules and may be empty.

**The sharing field.** Its words, separated by runs of whitespace, are a mode followed by items. The mode (`""` if the field is empty) must be `equal`, `weights`, `percent` or `exact`: otherwise `unknown split mode "even"`.

- With `equal`, each item is a member name. Without items, the participants are the current members, in the order of members. Every participant has weight 1.
- With `weights`, `percent` and `exact`, each item is `NAME:VALUE`, and there must be at least one: otherwise `no participants`.

The items are checked left to right. For each one:
1. (Not for `equal`.) It must contain a `:`: otherwise `invalid share "alice"`. The name is the text before its first `:`, the value the text after it.
2. The name must be a current member, with the same two messages as for the payer: `unknown member "eve"` or `member "bob" has left`.
3. The name must not appear earlier in the same field: `duplicate participant "bob"`.
4. (Not for `equal`.) The value must be valid for the mode, giving the participant's weight; otherwise `invalid share "alice:0"`, quoting the whole item.
   - `weights`: 1 to 6 ASCII digits and nothing else, not zero. The weight is that number. (`int()` also accepts a sign, as in `+2`, and `_`, as in `1_0`; neither is a valid weight.)
   - `percent`: 1 to 3 ASCII digits, optionally followed by `.` and 1 or 2 ASCII digits; greater than 0 and at most 100. The weight is the percentage in hundredths: `33.33` is 3333, `5` is 500.
   - `exact`: an amount in the expense's currency, as `parse_amount` reads it with that currency's decimals; not zero, and of the same sign as the expense's amount. The weight is its magnitude.

After the items:
- With `percent`, the percentages must add up to exactly 100: otherwise `percentages add up to 99.99, not 100`, the sum written like `format_amount` with 2 decimals.
- With `exact`, the values must add up to the expense's amount: otherwise `exact shares add up to 49.99 USD, not 50.00 USD`, both written with `format_amount` and the currency's decimals, each followed by a space and the code.

**The `Expense`.** `line` is its line number; `date`, `payer` and `description` are the trimmed fields; `amount` is the parsed amount, in minor units of `currency`, the code.
- `converted` is `convert(amount, from_decimals, to_decimals, rate)` with the decimals of the expense's currency and of the settlement currency, and the rate in effect for the expense's currency at its line. Each expense is converted on its own: never add amounts before converting them. An expense in the settlement currency isn't converted (`converted` is `amount`), even if `rates` has an entry for that currency.
- `shares` lists the participants in the order of the sharing field (the order of members for a bare `equal`), each paired with its share of `converted` (not of `amount`): the shares are `split_amount(converted, weights)` with the participants and their weights, in that order. So an `exact` expense in another currency has its converted amount split in proportion to the exact values. Participants whose share is 0 are still listed.

With the example ledger and rates `USD 0.921053`, `JPY 0.006142` and `KWD 2.981234` into `EUR`, the taxi on line 5 is `Expense(line=5, date="2026-03-02", payer="bob", amount=4500, currency="JPY", converted=2764, shares=[("alice", 1843), ("bob", 921)], description="Taxi")`, and the tickets on line 7 are converted to 4605 and shared as `[("alice", 1842), ("dave", 2763)]`.

### `split_amount`

`weights` pairs each participant's name with its weight. It is never empty, the names are all different, and every weight is at least 1. The result pairs the same names, in the same order, with their shares. For an `amount` of 0 or more, with W the sum of the weights:
1. Each share starts as `amount × weight / W`, rounded down.
2. The units left over (`amount` minus the sum of those shares) are given out one each, to the shares with the largest remainders (`amount × weight` modulo W), larger first. Between equal remainders, the name that sorts first (plain string order) goes first, wherever it is in the list.

A negative `amount` is split like its magnitude, and then every share is negated. Examples:
- `split_amount(100, [("cy", 1), ("ann", 1), ("ben", 1)])` is `[("cy", 33), ("ann", 34), ("ben", 33)]`: the three remainders are equal, and `ann` sorts first.
- `split_amount(-100, [("cy", 1), ("ann", 1), ("ben", 1)])` is `[("cy", -33), ("ann", -34), ("ben", -33)]`.
- `split_amount(7, [("ann", 2), ("ben", 1), ("cy", 1)])` is `[("ann", 3), ("ben", 2), ("cy", 2)]`: the remainders are 2, 3 and 3 (out of 4).


### `balances`

One entry per member, including those who left, in the order of members: the `converted` amounts of the expenses the member paid, minus the member's shares of all expenses. A positive balance is owed money; a negative one owes it. The balances always add up to zero.

### `settle`

`balances` adds up to zero. A debtor is a member with a negative balance, and a creditor one with a positive balance. While there is a debtor, make one transfer, chosen by these rules from the balances as they are just before it:
1. If some debtor owes exactly what some creditor is owed, the transfer is between such a pair. The debtor is the one who owes the most among the debtors that have such a match; between equal balances, the name that sorts first (plain `<` on `str`). The creditor is the name that sorts first among the creditors owed exactly that amount.
2. Otherwise, the debtor is the member with the most negative balance, and the creditor the member with the largest positive balance; between equal balances, the name that sorts first.
3. The debtor pays the creditor the smaller of what the debtor owes and what the creditor is owed. Record a `Transfer`, and update both balances.

The transfers are returned in the order they were made. For the example ledger, the balances are `[("alice", 1334), ("bob", -3138), ("carol", 2962), ("dave", -1158)]`, and the transfers are bob → carol 2962 (rule 2), then dave → alice 1158 (rule 2: dave now owes the most), then bob → alice 176. With `[("ann", -50), ("ben", -20), ("cy", 60), ("dee", 20), ("eli", -10)]`, they are ben → dee 20 (rule 1), ann → cy 50 (rule 2), then eli → cy 10 (rule 1).

### `report`

`report` reads the ledger as `parse_ledger` does, raising the same errors, and returns the text below. Every amount is written with `format_amount` and the decimals of its currency, which for everything except the original amounts is the settlement currency. Padding adds spaces and never cuts a longer text; lengths count characters.

1. `Expenses in EUR` (with the settlement code).
2. One line per expense, in ledger order: the date, 2 spaces, the payer padded on the right to 10 characters, 2 spaces, the amount followed by a space and its code, padded on the left to 16 characters, 2 spaces, the converted amount padded on the left to 12, 2 spaces, and the description. A description longer than 24 characters is cut to its first 21 characters followed by `...` (`textwrap.shorten` works differently). Spaces at the end of the line are removed (there are some when the description is empty).
3. `Total` padded on the right to 42 characters, then the sum of the converted amounts padded on the left to 12.
4. An empty line, `Balances in EUR`, then a header: `member` padded on the right to 10, then `paid`, `share` and `balance`, each padded on the left to 12.
5. One line per member, including those who left, in the order of members: the name padded on the right to 10, then the converted amounts the member paid, the sum of the member's shares, and the balance, each padded on the left to 12. A positive balance is written with a `+` in front; zero has no sign.
6. An empty line, `Transfers in EUR`, then one line per transfer of `settle(balances(ledger))`, `DEBTOR pays CREDITOR AMOUNT`, or the single line `nothing to settle` when there are none.

The lines are joined with `"\n"`, and the text ends with `"\n"`. For the example ledger:

```
Expenses in EUR
2026-03-01  alice             120.00 EUR        120.00  Dinner at Ramiro
2026-03-02  bob                4,500 JPY         27.64  Taxi
2026-03-03  carol             30.000 KWD         89.44  Hotel deposit for the...
2026-03-04  dave               50.00 USD         46.05  Tickets | museum
2026-03-05  alice             -20.00 EUR        -20.00  Refund
Total                                           263.13

Balances in EUR
member            paid       share     balance
alice           100.00       86.66      +13.34
bob              27.64       59.02      -31.38
carol            89.44       59.82      +29.62
dave             46.05       57.63      -11.58

Transfers in EUR
bob pays carol 29.62
dave pays alice 11.58
bob pays alice 1.76
```

The functions don't change their arguments.
