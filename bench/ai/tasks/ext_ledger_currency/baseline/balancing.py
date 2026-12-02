from dataclasses import dataclass

from errors import Problem
from journal import Posting
from money import Money


@dataclass(frozen=True)
class Draft:
    """A posting as written: its amount is None when the line leaves it out."""
    account: str
    amount: Money | None


def complete(drafts: list[Draft]) -> list[Posting]:
    """Checks a transaction's postings and fills in the one left without an amount; raises Problem.

    A transaction needs at least two postings ("too_few_postings"), at most one may omit its amount
    ("two_elided"), and that one gets the negated sum of the others, which must all be in one
    currency ("mixed_elision"). Without one, the amounts in each currency must sum to zero
    ("unbalanced", with the sum and code of the first such currency in order of appearance).
    """
    if len(drafts) < 2:
        raise Problem("too_few_postings")
    if sum(1 for d in drafts if d.amount is None) > 1:
        raise Problem("two_elided")
    sums: dict[str, int] = {}
    for d in drafts:
        if d.amount is not None:
            sums[d.amount.currency] = sums.get(d.amount.currency, 0) + d.amount.cents
    if any(d.amount is None for d in drafts):
        if len(sums) > 1:
            raise Problem("mixed_elision")
        [(currency, total)] = sums.items()
        fill = Money(cents=-total, currency=currency)
        return [Posting(account=d.account, amount=fill if d.amount is None else d.amount) for d in drafts]
    for currency, total in sums.items():
        if total != 0:
            raise Problem("unbalanced", cents=total, currency=currency)
    return [Posting(account=d.account, amount=d.amount) for d in drafts]
