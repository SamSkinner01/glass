from dataclasses import replace

from balancing import Draft, complete
from errors import JournalError, Problem
from journal import Journal, Transaction
from lines import AccountLine, Blank, Comment, CurrencyLine, HeaderLine, Line, PostingLine, classify
from money import DEFAULT_CURRENCY, Money


def parse_journal(text: str) -> Journal:
    """Parses a journal; raises JournalError for the first error found.

    Accounts must be declared before a posting names them, transactions must be in date order,
    amounts without a code are in the currency of the last `currency` line before them
    (DEFAULT_CURRENCY if there is none), and each transaction is checked with `complete` when it ends: at a blank line, the next
    directive or header, or the end of the text.
    """
    builder = _Builder()
    for i, raw in enumerate(text.splitlines()):
        number = i + 1
        try:
            line = classify(raw)
        except Problem as p:
            raise JournalError(number, p) from None
        builder.take(line, number)
    builder.finish()
    return Journal(accounts=builder.accounts, transactions=builder.transactions)


class _Builder:
    """The state of a parse: what has been read so far, and the transaction being read."""

    def __init__(self):
        self.accounts: list[str] = []
        self.transactions: list[Transaction] = []
        self.open: Transaction | None = None
        self.drafts: list[Draft] = []
        self.last_date = ""
        self.currency = DEFAULT_CURRENCY

    def take(self, line: Line, number: int) -> None:
        """Handles the line numbered `number`."""
        match line:
            case Comment():
                pass
            case Blank():
                self.finish()
            case AccountLine(name=name):
                self.finish()
                if name in self.accounts:
                    raise JournalError(number, Problem("duplicate", text=name))
                self.accounts.append(name)
            case CurrencyLine(code=code):
                self.finish()
                self.currency = code
            case HeaderLine(date=date, description=description):
                self.finish()
                if date < self.last_date:
                    raise JournalError(number, Problem("out_of_order", text=date))
                self.last_date = date
                self.open = Transaction(line=number, date=date, description=description, postings=[])
            case PostingLine(account=account, cents=cents, currency=currency):
                if self.open is None:
                    raise JournalError(number, Problem("orphan"))
                if account not in self.accounts:
                    raise JournalError(number, Problem("unknown_account", text=account))
                amount = None if cents is None else Money(cents=cents, currency=currency or self.currency)
                self.drafts.append(Draft(account=account, amount=amount))
            case _:
                raise TypeError(f"not a line: {line!r}")

    def finish(self) -> None:
        """Checks and stores the open transaction, if there is one."""
        if self.open is not None:
            try:
                postings = complete(self.drafts)
            except Problem as p:
                raise JournalError(self.open.line, p) from None
            self.transactions.append(replace(self.open, postings=postings))
        self.open = None
        self.drafts = []
