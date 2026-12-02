from accounts import depth, leaf, tree_key, within
from journal import Journal
from ledger import balances, rollup
from money import format_amount

NAME_WIDTH = 28
"""Width of the account column in the balance report."""

AMOUNT_WIDTH = 14
"""Width of the amount column in the balance report."""


def balance_report(journal: Journal, root: str) -> str:
    """The balances of `root` and every account below it, or of all accounts when `root` is "".

    One row per account and currency with a non-zero rolled-up balance, ordered so each account
    follows its parent and its currencies are in alphabetical order: the leaf name (on the
    account's first row only) indented two spaces per level and padded to NAME_WIDTH, the amount
    right-aligned in AMOUNT_WIDTH, a space and the currency code. Then a line of dashes, and
    `Total` rows the same way: the balances of `root`, or the sum of the top-level accounts, in
    every currency they have, zero or not. "no postings" when no posting is to a selected account.
    """
    posted = any(_selected(p.account, root) for t in journal.transactions for p in t.postings)
    if not posted:
        return "no postings"
    totals = rollup(balances(journal))
    names = sorted((n for n in totals if _selected(n, root)), key=tree_key)
    rows = []
    for name in names:
        non_zero = {c: cents for c, cents in totals[name].items() if cents != 0}
        rows += _rows_for("  " * depth(name) + leaf(name), non_zero)
    rows.append("-" * (NAME_WIDTH + AMOUNT_WIDTH))
    if root == "":
        total: dict[str, int] = {}
        for name in names:
            if depth(name) == 0:
                for currency, cents in totals[name].items():
                    total[currency] = total.get(currency, 0) + cents
    else:
        total = totals[root]
    rows += _rows_for("Total", total)
    return "\n".join(rows)


def register_report(journal: Journal, account: str) -> str:
    """Every posting to `account` or an account below it, in journal order: the date, the
    description and the posting's account (each cut to 20 characters by `_fit`), the amount and
    the running balance in the posting's currency, both right-aligned in 12 characters and
    followed by a space and the currency code. "no postings" when there are none."""
    rows = []
    running: dict[str, int] = {}
    for t in journal.transactions:
        for p in t.postings:
            if within(p.account, account):
                code = p.amount.currency
                running[code] = running.get(code, 0) + p.amount.cents
                amount = format_amount(p.amount.cents).rjust(12)
                balance = format_amount(running[code]).rjust(12)
                what = f"{_fit(t.description, 20)}  {_fit(p.account, 20)}"
                rows.append(f"{t.date}  {what}{amount} {code}{balance} {code}")
    if not rows:
        return "no postings"
    return "\n".join(rows)


def _selected(name: str, root: str) -> bool:
    return root == "" or within(name, root)


def _row(label: str, cents: int) -> str:
    return label.ljust(NAME_WIDTH) + format_amount(cents).rjust(AMOUNT_WIDTH)


def _rows_for(label: str, amounts: dict[str, int]) -> list[str]:
    """One row per currency in alphabetical order, with `label` on the first."""
    return [_row(label if i == 0 else "", amounts[code]) + " " + code
            for i, code in enumerate(sorted(amounts))]


def _fit(text: str, width: int) -> str:
    """`text` padded to `width`, or cut to `width - 2` characters and ".." when it is longer."""
    if len(text) > width:
        return text[: width - 2] + ".."
    return text.ljust(width)
