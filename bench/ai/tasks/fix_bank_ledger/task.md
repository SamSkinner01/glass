# Fix the bank ledger

The package below keeps account balances in cents. Users have reported wrong results. Find and fix the bugs so that every function behaves as described here. Keep all signatures as they are.

The code is split across three modules: `src/ledger.gls` (the `Transaction` and `LedgerError` enums, `describe`, `accounts_of`, `interest_cents`), `src/accounts.gls` (`apply` and `apply_all`) and `src/report.gls` (`statement` and `summarize`). Balances are a `Map[String, Int]` from account id to balance in cents.

## Intended behavior

- `apply(balances, tx)` returns the new balances, or the first problem as a `LedgerError`:
  - Every amount (`cents`) must be positive, or the result is `InvalidAmount(cents: ...)`. This is checked first.
  - `Deposit(account, cents)` adds `cents` to the account; `Withdraw(account, cents)` takes `cents` out of it.
  - `Transfer(source, target, cents)` takes `cents` out of `source` and then puts them into `target`.
  - Taking money out of an account that doesn't have enough is `Overdraft(account, balance_cents, needed_cents)`, naming that account, its balance and the amount needed. Emptying an account exactly is allowed.
  - An account that isn't in `balances` is `UnknownAccount(account)`. For a transfer, `source` is checked (existence, then funds) before `target`.
  - `Interest(account, basis_points)` adds `interest_cents(balance_cents: balance, basis_points: basis_points)` to the account. A negative `basis_points` is `InvalidRate(basis_points)`, checked before the account.
- `apply_all(balances, txs)` applies the transactions in order and returns the first error, if any.
- `interest_cents(balance_cents, basis_points)` is `balance_cents × basis_points / 10000`, rounded to the nearest cent, with halves rounded up. For example 1999 cents at 125 basis points is 24.9875 cents, which rounds to 25.
- `describe(tx)` gives `"deposit 500 to bob"`, `"withdraw 200 from alice"`, `"transfer 75 from alice to bob"` or `"interest 125bp on alice"`.
- `statement(balances, account, txs)` applies `txs` in order (failing like `apply_all`, or with `UnknownAccount` if `account` isn't in `balances`) and returns one `StatementLine` for each transaction that names `account` (see `accounts_of`): its description, the change to the account's balance, and the balance afterwards.
- `summarize(opening_cents, lines)` adds up a statement: `credits_cents` is the sum of the positive changes, `debits_cents` the sum of the negative changes as a positive number, and `closing_cents` is `opening_cents + credits_cents - debits_cents`.

## Reported problems

1. Transferring 2500 cents from `alice` (balance 10000) to `bob` (balance 0) fails with `LedgerError.Overdraft(account: "bob", balance_cents: 0, needed_cents: 2500)`.
2. `interest_cents(balance_cents: 1999, basis_points: 125)` returns 24.
3. For a statement starting at 10000 cents whose lines change the balance by +500, -200 and +1000, `summarize` returns credits 1000, debits 200 and closing balance 10800.

There may be more than one bug behind these reports, and the reports may not show every bug. No capabilities are needed. Reply with every file you change, in full.
