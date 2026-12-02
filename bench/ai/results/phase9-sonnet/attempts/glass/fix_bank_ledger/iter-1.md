Three bugs: transfer credited the source and debited the target, interest was truncated instead of rounded half up, and `summarize` skipped the first line.

```glass path=src/accounts.gls
use ledger.{LedgerError, Transaction, interest_cents}

/// Applies one transaction to `balances` (account id to balance in cents).
pub fn apply(balances: Map[String, Int], tx: Transaction) -> Result[Map[String, Int], LedgerError] {
    match tx {
        Transaction.Deposit(account, cents) => {
            check_amount(cents)?
            credit(balances, account: account, cents: cents)
        },
        Transaction.Withdraw(account, cents) => {
            check_amount(cents)?
            debit(balances, account: account, cents: cents)
        },
        Transaction.Transfer(source, target, cents) => {
            check_amount(cents)?
            let after = debit(balances, account: source, cents: cents)?
            credit(after, account: target, cents: cents)
        },
        Transaction.Interest(account, basis_points) => {
            if basis_points < 0 {
                return Err(LedgerError.InvalidRate(basis_points: basis_points))
            }
            let balance = balance_of(balances, account: account)?
            let interest = interest_cents(balance_cents: balance, basis_points: basis_points)
            credit(balances, account: account, cents: interest)
        },
    }
}

/// Applies `txs` in order and stops at the first one that fails.
pub fn apply_all(
    balances: Map[String, Int],
    txs: List[Transaction],
) -> Result[Map[String, Int], LedgerError] {
    var current = balances
    for tx in txs {
        current = apply(current, tx)?
    }
    Ok(current)
}

fn check_amount(cents: Int) -> Result[(), LedgerError] {
    if cents <= 0 {
        return Err(LedgerError.InvalidAmount(cents: cents))
    }
    Ok(())
}

fn balance_of(balances: Map[String, Int], account: String) -> Result[Int, LedgerError] {
    balances.get(account).ok_or(LedgerError.UnknownAccount(account: account))
}

fn credit(
    balances: Map[String, Int],
    account: String,
    cents: Int,
) -> Result[Map[String, Int], LedgerError] {
    let balance = balance_of(balances, account: account)?
    var out = balances
    out[account] = balance + cents
    Ok(out)
}

fn debit(
    balances: Map[String, Int],
    account: String,
    cents: Int,
) -> Result[Map[String, Int], LedgerError] {
    let balance = balance_of(balances, account: account)?
    if balance < cents {
        return Err(
            LedgerError.Overdraft(account: account, balance_cents: balance, needed_cents: cents),
        )
    }
    var out = balances
    out[account] = balance - cents
    Ok(out)
}
```

```glass path=src/ledger.gls
/// Something that happens to the accounts. Amounts are in cents.
pub enum Transaction {
    Deposit(account: String, cents: Int),
    Withdraw(account: String, cents: Int),
    Transfer(source: String, target: String, cents: Int),
    Interest(account: String, basis_points: Int),
}

/// Why a transaction couldn't be applied.
pub enum LedgerError {
    UnknownAccount(account: String),
    InvalidAmount(cents: Int),
    InvalidRate(basis_points: Int),
    Overdraft(account: String, balance_cents: Int, needed_cents: Int),
}

/// A short description of a transaction for statements.
pub fn describe(tx: Transaction) -> String {
    match tx {
        Transaction.Deposit(account, cents) => "deposit ${cents} to ${account}",
        Transaction.Withdraw(account, cents) => "withdraw ${cents} from ${account}",
        Transaction.Transfer(source, target, cents) => "transfer ${cents} from ${source} to ${target}",
        Transaction.Interest(account, basis_points) => "interest ${basis_points}bp on ${account}",
    }
}

/// The accounts a transaction names, in order.
pub fn accounts_of(tx: Transaction) -> List[String] {
    match tx {
        Transaction.Deposit(account, ..) => [account],
        Transaction.Withdraw(account, ..) => [account],
        Transaction.Transfer(source, target, ..) => [source, target],
        Transaction.Interest(account, ..) => [account],
    }
}

/// The interest on `balance_cents` at `basis_points` (hundredths of a percent),
/// rounded to the nearest cent, halves up.
pub fn interest_cents(balance_cents: Int, basis_points: Int) -> Int
    requires balance_cents >= 0, basis_points >= 0
{
    (balance_cents * basis_points + 5000) / 10000
}
```

```glass path=src/report.gls
use accounts.{apply}
use ledger.{LedgerError, Transaction, accounts_of, describe}

/// One line of an account statement.
pub struct StatementLine {
    description: String,
    change_cents: Int,
    balance_cents: Int,
}

/// Money in, money out (both positive) and the closing balance of a statement.
pub struct Summary {
    credits_cents: Int,
    debits_cents: Int,
    closing_cents: Int,
}

/// Applies `txs` in order and lists the ones that name `account`, with the change
/// to its balance and its balance afterwards.
pub fn statement(
    balances: Map[String, Int],
    account: String,
    txs: List[Transaction],
) -> Result[List[StatementLine], LedgerError] {
    var balance = balances.get(account).ok_or(LedgerError.UnknownAccount(account: account))?
    var current = balances
    var lines: List[StatementLine] = []
    for tx in txs {
        current = apply(current, tx)?
        if accounts_of(tx).contains(account) {
            let after = current[account]
            lines.push(
                StatementLine {
                    description: describe(tx),
                    change_cents: after - balance,
                    balance_cents: after,
                },
            )
            balance = after
        }
    }
    Ok(lines)
}

/// Adds up a statement that started at `opening_cents`.
pub fn summarize(opening_cents: Int, lines: List[StatementLine]) -> Summary {
    var credits = 0
    var debits = 0
    for i in 0..lines.len() {
        let change = lines[i].change_cents
        if change > 0 {
            credits += change
        } else {
            debits -= change
        }
    }
    Summary {
        credits_cents: credits,
        debits_cents: debits,
        closing_cents: opening_cents + credits - debits,
    }
}
```
