from dataclasses import dataclass

from errors import Problem
from journal import Posting


@dataclass(frozen=True)
class Draft:
    """A posting as written: its amount is None when the line leaves it out."""
    account: str
    cents: int | None


def complete(drafts: list[Draft]) -> list[Posting]:
    """Checks a transaction's postings and fills in the one left without an amount; raises Problem.

    A transaction needs at least two postings ("too_few_postings"), at most one may omit its amount
    ("two_elided"), and that one gets the negated sum of the others. Without one, the amounts must
    sum to zero ("unbalanced", with the sum).
    """
    if len(drafts) < 2:
        raise Problem("too_few_postings")
    if sum(1 for d in drafts if d.cents is None) > 1:
        raise Problem("two_elided")
    total = sum(d.cents for d in drafts if d.cents is not None)
    elided = any(d.cents is None for d in drafts)
    if not elided and total != 0:
        raise Problem("unbalanced", cents=total)
    return [Posting(account=d.account, cents=-total if d.cents is None else d.cents) for d in drafts]
