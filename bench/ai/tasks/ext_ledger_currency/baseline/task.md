# Add currencies to the ledger

The package below is a double-entry bookkeeping tool. It reads a journal from standard input and prints a balance report, an account register or statistics. Every amount is an `int` number of cents in one unnamed currency. A journal looks like this:

```
; comments start with `;`
account Assets:Cash
account Expenses:Food

2026-01-05 Market
    Expenses:Food   42.50
    Assets:Cash
```

`account` lines declare accounts, a line starting with a date begins a transaction, and the indented lines after it are its postings: an account and an amount, which one posting per transaction may leave out. The code is split across eleven modules:

- `money.py`: `parse_amount(text) -> int | None` and `format_amount(cents) -> str`.
- `accounts.py`: account names (`valid_account`, `depth`, `leaf`, `lineage`, `within`, `tree_key`).
- `dates.py`: `valid_date`.
- `journal.py`: the `Posting`, `Transaction` and `Journal` dataclasses.
- `errors.py`: the `Problem` exception (a `kind` string plus attributes), the `JournalError(line, problem)` exception and `explain(error) -> str`.
- `lines.py`: the line dataclasses, the `Line` union and `classify(text) -> Line`, which reads one line and raises `Problem`.
- `balancing.py`: `Draft` and `complete(drafts) -> list[Posting]`, which checks a transaction's postings, fills in an omitted amount and raises `Problem`.
- `parser.py`: `parse_journal(text) -> Journal`, which raises `JournalError`.
- `ledger.py`: `balances` and `rollup`.
- `report.py`: `balance_report(journal, root) -> str` and `register_report(journal, account) -> str`.
- `main.py`: `run(args, text) -> str`, which raises `ValueError(message)`, and the entry point.

Make the ledger handle several currencies.

## What to change

1. **Currencies.** The known currency codes are exactly `CAD`, `CHF`, `EUR`, `GBP` and `USD` (uppercase only). Amounts are written, parsed and formatted as now, with two decimals.
2. **`Money`.** Add a frozen dataclass `Money` with fields `cents: int` and `currency: str` to `money.py`. In `journal.py`, the field `cents: int` of `Posting` becomes `amount: Money`. In `balancing.py`, the field `cents: int | None` of `Draft` becomes `amount: Money | None` (still `None` when the posting line has no amount).
3. **`currency` lines.** A line that isn't indented and whose first word is `currency`, such as `currency EUR`, sets the default currency. An amount written without a code is in the default currency in effect at its line; before the first `currency` line, that is `USD`.
   - A `currency` line needs exactly one word after `currency`; otherwise it is `Problem("unexpected", text=...)` with the trimmed line, like a malformed `account` line.
   - A code that isn't known is a new problem kind, `Problem("unknown_currency", currency=CODE)`, holding the code as written. `Problem` gets a new attribute and keyword argument `currency` (default `None`).
   - Like an `account` line, a `currency` line ends the transaction before it.
4. **Amounts with a code.** A posting line may follow its amount with a currency code: `    Assets:Cash   12.50 EUR`. A posting line of four or more words is `"unexpected"`, as one of three words was before. A posting line's problems are checked in this order: too many words, the account name (`"bad_account"`), the amount (`"bad_amount"`), then the code (`"unknown_currency"`). An undeclared account is still reported after all of these. A code without an amount, as in `Assets:Cash EUR`, is an invalid amount (`Problem("bad_amount", text="EUR")`).
5. **Balancing.** `complete` keeps its first two checks: `"too_few_postings"`, then `"two_elided"`. Then:
   - If a posting omits its amount, the postings with amounts must all be in one currency, or it raises a new problem kind, `Problem("mixed_elision")` (even if each currency balances). The omitted amount is the negated sum of the others, in their currency, whatever the default currency is.
   - Otherwise the amounts in each currency must sum to zero. If they don't, it raises `Problem("unbalanced", cents=SUM, currency=CODE)` for the first currency, in order of first appearance among the postings, whose sum isn't zero. `"unbalanced"` problems now set `currency` as well as `cents`.
6. **Messages.** After the `"line N: "` prefix, `explain` gives:
   - ``"unknown currency `XYZ`"`` for `Problem("unknown_currency", currency="XYZ")`;
   - `"can't infer an amount from more than one currency"` for `Problem("mixed_elision")`;
   - `"transaction is off by -1,234.56 EUR"` for `Problem("unbalanced", cents=-123456, currency="EUR")`: the sum as `format_amount` writes it, a space and the code.
7. **Balances.** In `ledger.py`:
   - `balances(journal) -> dict[str, dict[str, int]]` maps every declared account to a dict from currency code to the sum of its postings' cents in that currency. It has an entry for every currency the account has a posting in, even if they sum to zero; an account without postings maps to an empty dict.
   - `rollup(balances: dict[str, dict[str, int]]) -> dict[str, dict[str, int]]` maps every account in `balances` and every ancestor of one to the per-currency sums of its own balances and those of all accounts below it, with an entry for every currency any of them has.
8. **Balance report.** Accounts are selected, ordered and indented as now, but each account gets one row per currency whose rolled-up balance isn't zero, in alphabetical order of code. An account with no such currency gets no row. Only the account's first row shows its name; on its other rows the name column is blank (spaces). Every row ends with a space and the currency code. The line of dashes doesn't change. The `Total` row becomes one row per currency of the total — the rolled-up balances of `root`, or the per-currency sums over the top-level accounts when `root` is `""` — in alphabetical order of code and including currencies whose total is zero, with `Total` on the first of these rows only.
9. **Register.** The running balance is kept per currency: each row's balance column is the running total, in that posting's currency, of the selected postings so far. The amount and the balance are each followed by a space and the code.

For example, with this journal:

```
account Assets:Cash
account Equity:Opening
account Expenses:Food
account Expenses:Travel
currency EUR

2026-01-01 Opening
    Assets:Cash        200.00
    Assets:Cash         50.00 USD
    Equity:Opening    -200.00
    Equity:Opening     -50.00 USD

2026-01-05 Market
    Expenses:Food       42.50
    Assets:Cash

2026-01-22 Lunch in Boston
    Expenses:Food       18.40 USD
    Assets:Cash
```

`balance_report(journal, "")` is

```
Assets                              157.50 EUR
                                     31.60 USD
  Cash                              157.50 EUR
                                     31.60 USD
Equity                             -200.00 EUR
                                    -50.00 USD
  Opening                          -200.00 EUR
                                    -50.00 USD
Expenses                             42.50 EUR
                                     18.40 USD
  Food                               42.50 EUR
                                     18.40 USD
------------------------------------------
Total                                 0.00 EUR
                                      0.00 USD
```

and `register_report(journal, "Assets:Cash")` is

```
2026-01-01  Opening               Assets:Cash               200.00 EUR      200.00 EUR
2026-01-01  Opening               Assets:Cash                50.00 USD       50.00 USD
2026-01-05  Market                Assets:Cash               -42.50 EUR      157.50 EUR
2026-01-22  Lunch in Boston       Assets:Cash               -18.40 USD       31.60 USD
```

Keep every other behavior and signature as it is: the other problems and the order they are found in, line numbers, `stats`, the usage and unknown-account messages of `run`, column widths and `"no postings"`. Functions still return new values and never change their arguments. The hidden tests call `parse_amount`, `format_amount`, `parse_journal`, `complete`, `explain`, `balances`, `rollup`, `balance_report`, `register_report` and `run`, and import `Money` from `money`, `Posting`, `Transaction` and `Journal` from `journal`, `Draft` and `complete` from `balancing`, and `Problem`, `JournalError` and `explain` from `errors`.

Reply with every file you change, in full.
