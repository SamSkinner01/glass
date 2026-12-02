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

    One row per account with a non-zero rolled-up balance, ordered so each account follows its
    parent: the leaf name indented two spaces per level and padded to NAME_WIDTH, then the amount
    right-aligned in AMOUNT_WIDTH. Then a line of dashes, and a `Total` row: the balance of `root`,
    or the sum of the top-level accounts. "no postings" when no posting is to a selected account.
    """
    posted = any(_selected(p.account, root) for t in journal.transactions for p in t.postings)
    if not posted:
        return "no postings"
    totals = rollup(balances(journal))
    names = sorted((n for n in totals if _selected(n, root)), key=tree_key)
    rows = []
    for name in names:
        if totals[name] != 0:
            rows.append(_row("  " * depth(name) + leaf(name), totals[name]))
    rows.append("-" * (NAME_WIDTH + AMOUNT_WIDTH))
    if root == "":
        total = sum(totals[n] for n in names if depth(n) == 0)
    else:
        total = totals[root]
    rows.append(_row("Total", total))
    return "\n".join(rows)


def register_report(journal: Journal, account: str) -> str:
    """Every posting to `account` or an account below it, in journal order: the date, the
    description and the posting's account (each cut to 20 characters by `_fit`), the amount and
    the running balance, both right-aligned in 12 characters. "no postings" when there are none."""
    rows = []
    running = 0
    for t in journal.transactions:
        for p in t.postings:
            if within(p.account, account):
                running += p.cents
                amount = format_amount(p.cents).rjust(12)
                balance = format_amount(running).rjust(12)
                what = f"{_fit(t.description, 20)}  {_fit(p.account, 20)}"
                rows.append(f"{t.date}  {what}{amount}{balance}")
    if not rows:
        return "no postings"
    return "\n".join(rows)


def _selected(name: str, root: str) -> bool:
    return root == "" or within(name, root)


def _row(label: str, cents: int) -> str:
    return label.ljust(NAME_WIDTH) + format_amount(cents).rjust(AMOUNT_WIDTH)


def _fit(text: str, width: int) -> str:
    """`text` padded to `width`, or cut to `width - 2` characters and ".." when it is longer."""
    if len(text) > width:
        return text[: width - 2] + ".."
    return text.ljust(width)
