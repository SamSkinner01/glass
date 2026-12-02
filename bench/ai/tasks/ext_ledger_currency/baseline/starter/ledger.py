from accounts import lineage
from journal import Journal


def balances(journal: Journal) -> dict[str, int]:
    """The balance in cents of every declared account, in declaration order. Unused accounts have 0."""
    out = {name: 0 for name in journal.accounts}
    for t in journal.transactions:
        for p in t.postings:
            out[p.account] += p.cents
    return out


def rollup(balances: dict[str, int]) -> dict[str, int]:
    """The balances with every ancestor account added: each account in `balances` and each of its
    ancestors maps to the sum of its own balance and the balances of all accounts below it."""
    out: dict[str, int] = {}
    for account, cents in balances.items():
        for name in lineage(account):
            out[name] = out.get(name, 0) + cents
    return out
