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
