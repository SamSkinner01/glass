from dataclasses import dataclass, field


@dataclass(frozen=True)
class Posting:
    """One leg of a transaction: an amount in cents moved into an account (negative: out of it)."""
    account: str
    cents: int


@dataclass
class Transaction:
    """A dated transaction whose postings sum to zero. `line` is the line number of its header."""
    line: int
    date: str
    description: str
    postings: list[Posting] = field(default_factory=list)


@dataclass
class Journal:
    """A parsed journal: the declared accounts in declaration order and the transactions in file order."""
    accounts: list[str] = field(default_factory=list)
    transactions: list[Transaction] = field(default_factory=list)
