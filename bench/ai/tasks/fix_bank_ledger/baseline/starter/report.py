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
    for i in range(1, len(lines)):
        change = lines[i].change_cents
        if change > 0:
            credits += change
        else:
            debits -= change
    return Summary(credits_cents=credits, debits_cents=debits, closing_cents=opening_cents + credits - debits)
