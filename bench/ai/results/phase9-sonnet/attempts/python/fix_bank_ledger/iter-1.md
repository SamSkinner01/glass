Three bugs fixed: transfer debited the target and credited the source, interest used floor division instead of round-half-up, and `summarize` skipped the first line.

```python path=accounts.py
from ledger import Deposit, Interest, LedgerError, Transaction, Transfer, Withdraw, interest_cents


def apply(balances: dict[str, int], tx: Transaction) -> dict[str, int]:
    """Applies one transaction to `balances` (account id to balance in cents).

    Returns a new dict; `balances` is not changed. Raises LedgerError.
    """
    match tx:
        case Deposit(account=a, cents=c):
            _check_amount(c)
            return _credit(balances, a, c)
        case Withdraw(account=a, cents=c):
            _check_amount(c)
            return _debit(balances, a, c)
        case Transfer(source=s, target=t, cents=c):
            _check_amount(c)
            after = _debit(balances, s, c)
            return _credit(after, t, c)
        case Interest(account=a, basis_points=bp):
            if bp < 0:
                raise LedgerError("invalid_rate", basis_points=bp)
            balance = _balance(balances, a)
            return _credit(balances, a, interest_cents(balance, bp))
    raise TypeError(f"not a transaction: {tx!r}")


def apply_all(balances: dict[str, int], txs: list[Transaction]) -> dict[str, int]:
    """Applies `txs` in order and stops at the first one that fails."""
    current = balances
    for tx in txs:
        current = apply(current, tx)
    return current


def _check_amount(cents: int) -> None:
    if cents <= 0:
        raise LedgerError("invalid_amount", cents=cents)


def _balance(balances: dict[str, int], account: str) -> int:
    if account not in balances:
        raise LedgerError("unknown_account", account=account)
    return balances[account]


def _credit(balances: dict[str, int], account: str, cents: int) -> dict[str, int]:
    balance = _balance(balances, account)
    out = dict(balances)
    out[account] = balance + cents
    return out


def _debit(balances: dict[str, int], account: str, cents: int) -> dict[str, int]:
    balance = _balance(balances, account)
    if balance < cents:
        raise LedgerError("overdraft", account=account, balance_cents=balance, needed_cents=cents)
    out = dict(balances)
    out[account] = balance - cents
    return out
```

```python path=ledger.py
from dataclasses import dataclass


@dataclass(frozen=True)
class Deposit:
    account: str
    cents: int


@dataclass(frozen=True)
class Withdraw:
    account: str
    cents: int


@dataclass(frozen=True)
class Transfer:
    source: str
    target: str
    cents: int


@dataclass(frozen=True)
class Interest:
    account: str
    basis_points: int


Transaction = Deposit | Withdraw | Transfer | Interest


class LedgerError(Exception):
    """Why a transaction couldn't be applied.

    kind is "unknown_account" (account is set), "invalid_amount" (cents is set),
    "invalid_rate" (basis_points is set) or "overdraft" (account, balance_cents
    and needed_cents are set).
    """

    def __init__(self, kind: str, account: str | None = None, cents: int | None = None,
                 basis_points: int | None = None, balance_cents: int | None = None,
                 needed_cents: int | None = None):
        super().__init__(kind, account, cents, basis_points, balance_cents, needed_cents)
        self.kind = kind
        self.account = account
        self.cents = cents
        self.basis_points = basis_points
        self.balance_cents = balance_cents
        self.needed_cents = needed_cents


def describe(tx: Transaction) -> str:
    """A short description of a transaction for statements."""
    match tx:
        case Deposit(account=a, cents=c):
            return f"deposit {c} to {a}"
        case Withdraw(account=a, cents=c):
            return f"withdraw {c} from {a}"
        case Transfer(source=s, target=t, cents=c):
            return f"transfer {c} from {s} to {t}"
        case Interest(account=a, basis_points=bp):
            return f"interest {bp}bp on {a}"
    raise TypeError(f"not a transaction: {tx!r}")


def accounts_of(tx: Transaction) -> list[str]:
    """The accounts a transaction names, in order."""
    match tx:
        case Deposit(account=a) | Withdraw(account=a) | Interest(account=a):
            return [a]
        case Transfer(source=s, target=t):
            return [s, t]
    raise TypeError(f"not a transaction: {tx!r}")


def interest_cents(balance_cents: int, basis_points: int) -> int:
    """The interest on `balance_cents` at `basis_points` (hundredths of a percent),
    rounded to the nearest cent, halves up. Both arguments are >= 0."""
    return (balance_cents * basis_points * 2 + 10000) // 20000
```

```python path=report.py
from dataclasses import dataclass

from accounts import apply
from ledger import LedgerError, Transaction, accounts_of, describe


@dataclass(frozen=True)
class StatementLine:
    """One line of an account statement."""
    description: str
    change_cents: int
    balance_cents: int


@dataclass(frozen=True)
class Summary:
    """Money in, money out (both positive) and the closing balance of a statement."""
    credits_cents: int
    debits_cents: int
    closing_cents: int


def statement(balances: dict[str, int], account: str, txs: list[Transaction]) -> list[StatementLine]:
    """Applies `txs` in order and lists the ones that name `account`, with the change
    to its balance and its balance afterwards. Raises LedgerError."""
    if account not in balances:
        raise LedgerError("unknown_account", account=account)
    current = balances
    balance = balances[account]
    lines = []
    for tx in txs:
        current = apply(current, tx)
        if account in accounts_of(tx):
            after = current[account]
            lines.append(StatementLine(description=describe(tx), change_cents=after - balance, balance_cents=after))
            balance = after
    return lines


def summarize(opening_cents: int, lines: list[StatementLine]) -> Summary:
    """Adds up a statement that started at `opening_cents`."""
    credits = 0
    debits = 0
    for line in lines:
        change = line.change_cents
        if change > 0:
            credits += change
        elif change < 0:
            debits -= change
    return Summary(credits_cents=credits, debits_cents=debits, closing_cents=opening_cents + credits - debits)
```
