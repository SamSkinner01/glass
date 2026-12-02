from accounts import lineage
from journal import Journal


def balances(journal: Journal) -> dict[str, dict[str, int]]:
    """The balances of every declared account, in declaration order: currency code to cents, for
    each currency the account has a posting in, even if they sum to zero. Unused accounts map to {}."""
    out: dict[str, dict[str, int]] = {name: {} for name in journal.accounts}
    for t in journal.transactions:
        for p in t.postings:
            by_currency = out[p.account]
            by_currency[p.amount.currency] = by_currency.get(p.amount.currency, 0) + p.amount.cents
    return out


def rollup(balances: dict[str, dict[str, int]]) -> dict[str, dict[str, int]]:
    """The balances with every ancestor account added: each account in `balances` and each of its
    ancestors maps to the sum, per currency, of its own balances and those of all accounts below it."""
    out: dict[str, dict[str, int]] = {}
    for account, by_currency in balances.items():
        for name in lineage(account):
            sums = out.setdefault(name, {})
            for currency, cents in by_currency.items():
                sums[currency] = sums.get(currency, 0) + cents
    return out
