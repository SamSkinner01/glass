# Add currencies to the ledger

The package below is a double-entry bookkeeping tool. It reads a journal from standard input and prints a balance report, an account register or statistics. Every amount is an `Int` number of cents in one unnamed currency. A journal looks like this:

```
; comments start with `;`
account Assets:Cash
account Expenses:Food

2026-01-05 Market
    Expenses:Food   42.50
    Assets:Cash
```

`account` lines declare accounts, a line starting with a date begins a transaction, and the indented lines after it are its postings: an account and an amount, which one posting per transaction may leave out. The code is split across eleven modules:

- `src/money.gls`: `parse_amount(text: String) -> Option[Int]` and `format_amount(cents: Int) -> String`.
- `src/accounts.gls`: account names (`valid_account`, `depth`, `leaf`, `lineage`, `within`, `tree_key`).
- `src/dates.gls`: `valid_date`.
- `src/journal.gls`: the `Posting`, `Transaction` and `Journal` structs.
- `src/errors.gls`: the `Problem` enum, `JournalError { line: Int, problem: Problem }` and `explain(error: JournalError) -> String`.
- `src/lines.gls`: the `Line` enum and `classify(text: String) -> Result[Line, Problem]`, which reads one line.
- `src/balancing.gls`: `Draft` and `complete(drafts: List[Draft]) -> Result[List[Posting], Problem]`, which checks a transaction's postings and fills in an omitted amount.
- `src/parser.gls`: `parse_journal(text: String) -> Result[Journal, JournalError]`.
- `src/ledger.gls`: `balances` and `rollup`.
- `src/report.gls`: `balance_report(journal: Journal, root: String) -> String` and `register_report(journal: Journal, account: String) -> String`.
- `src/main.gls`: `run(args: List[String], text: String) -> Result[String, String]` and the entry point.

Make the ledger handle several currencies.

## What to change

1. **Currencies.** The known currency codes are exactly `CAD`, `CHF`, `EUR`, `GBP` and `USD` (uppercase only). Amounts are written, parsed and formatted as now, with two decimals.
2. **`Money`.** Add `pub struct Money { cents: Int, currency: String }` to `src/money.gls`. In `src/journal.gls`, the field `cents: Int` of `Posting` becomes `amount: Money`. In `src/balancing.gls`, the field `cents: Option[Int]` of `Draft` becomes `amount: Option[Money]` (still `None` when the posting line has no amount).
3. **`currency` lines.** A line that isn't indented and whose first word is `currency`, such as `currency EUR`, sets the default currency. An amount written without a code is in the default currency in effect at its line; before the first `currency` line, that is `USD`.
   - A `currency` line needs exactly one word after `currency`; otherwise it is `Problem.Unexpected(text: ...)` with the trimmed line, like a malformed `account` line.
   - A code that isn't known is the new variant `Problem.UnknownCurrency(currency: String)`, holding the code as written.
   - Like an `account` line, a `currency` line ends the transaction before it.
4. **Amounts with a code.** A posting line may follow its amount with a currency code: `    Assets:Cash   12.50 EUR`. A posting line of four or more words is `Unexpected`, as one of three words was before. A posting line's problems are checked in this order: too many words, the account name (`BadAccount`), the amount (`BadAmount`), then the code (`UnknownCurrency`). An undeclared account is still reported after all of these. A code without an amount, as in `Assets:Cash EUR`, is an invalid amount (`BadAmount(text: "EUR")`).
5. **Balancing.** `complete` keeps its first two checks: `TooFewPostings`, then `TwoElided`. Then:
   - If a posting omits its amount, the postings with amounts must all be in one currency, or the result is the new variant `Problem.MixedElision` (even if each currency balances). The omitted amount is the negated sum of the others, in their currency, whatever the default currency is.
   - Otherwise the amounts in each currency must sum to zero. If they don't, the result is `Problem.Unbalanced(cents: SUM, currency: CODE)` for the first currency, in order of first appearance among the postings, whose sum isn't zero. `Unbalanced` gets the new field `currency: String` after `cents`.
6. **Messages.** After the `"line N: "` prefix, `explain` gives:
   - ``"unknown currency `XYZ`"`` for `UnknownCurrency(currency: "XYZ")`;
   - `"can't infer an amount from more than one currency"` for `MixedElision`;
   - `"transaction is off by -1,234.56 EUR"` for `Unbalanced(cents: -123456, currency: "EUR")`: the sum as `format_amount` writes it, a space and the code.
7. **Balances.** In `src/ledger.gls`:
   - `balances(journal: Journal) -> Map[String, Map[String, Int]]` maps every declared account to a map from currency code to the sum of its postings' cents in that currency. It has an entry for every currency the account has a posting in, even if they sum to zero; an account without postings maps to an empty map.
   - `rollup(balances: Map[String, Map[String, Int]]) -> Map[String, Map[String, Int]]` maps every account in `balances` and every ancestor of one to the per-currency sums of its own balances and those of all accounts below it, with an entry for every currency any of them has.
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

`balance_report(journal, root: "")` is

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

and `register_report(journal, account: "Assets:Cash")` is

```
2026-01-01  Opening               Assets:Cash               200.00 EUR      200.00 EUR
2026-01-01  Opening               Assets:Cash                50.00 USD       50.00 USD
2026-01-05  Market                Assets:Cash               -42.50 EUR      157.50 EUR
2026-01-22  Lunch in Boston       Assets:Cash               -18.40 USD       31.60 USD
```

Keep every other behavior and signature as it is: the other problems and the order they are found in, line numbers, `stats`, the usage and unknown-account messages of `run`, column widths and `"no postings"`. The hidden tests call `parse_amount`, `format_amount`, `parse_journal`, `complete`, `explain`, `balances`, `rollup`, `balance_report`, `register_report` and `run`, and build `Money`, `Posting`, `Transaction`, `Journal`, `Draft`, `JournalError` and `Problem` values. No capabilities are needed beyond `io`, which `main` already declares.

Reply with every file you change, in full.
