from money import format_amount


class Problem(Exception):
    """What is wrong with a line of a journal.

    kind is one of:
    - "bad_date", "bad_amount", "unexpected": `text` is the date, the amount or the trimmed line;
    - "bad_account", "unknown_account", "duplicate": `text` is the account name;
    - "out_of_order": `text` is the date;
    - "unbalanced": `cents` is the sum of the amounts in `currency`;
    - "unknown_currency": `currency` is the code;
    - "orphan", "too_few_postings", "two_elided", "mixed_elision": nothing else is set.
    """

    def __init__(self, kind: str, text: str | None = None, cents: int | None = None,
                 currency: str | None = None):
        super().__init__(kind, text, cents, currency)
        self.kind = kind
        self.text = text
        self.cents = cents
        self.currency = currency


class JournalError(Exception):
    """A problem and the line, counting from 1, where it was found. Problems with a whole
    transaction are reported on the line of its header."""

    def __init__(self, line: int, problem: Problem):
        super().__init__(line, problem)
        self.line = line
        self.problem = problem


def explain(error: JournalError) -> str:
    """A message for people, such as "line 4: transaction is off by 1.00 EUR"."""
    p = error.problem
    match p.kind:
        case "bad_date":
            message = f"invalid date `{p.text}`"
        case "bad_amount":
            message = f"invalid amount `{p.text}`"
        case "bad_account":
            message = f"invalid account name `{p.text}`"
        case "unknown_account":
            message = f"unknown account `{p.text}`"
        case "duplicate":
            message = f"account `{p.text}` is declared twice"
        case "unexpected":
            message = f"unexpected line `{p.text}`"
        case "orphan":
            message = "posting outside a transaction"
        case "too_few_postings":
            message = "a transaction needs at least two postings"
        case "two_elided":
            message = "only one posting may omit its amount"
        case "unbalanced":
            message = f"transaction is off by {format_amount(p.cents)} {p.currency}"
        case "out_of_order":
            message = f"date {p.text} is earlier than the previous transaction"
        case "unknown_currency":
            message = f"unknown currency `{p.currency}`"
        case "mixed_elision":
            message = "can't infer an amount from more than one currency"
        case _:
            raise ValueError(f"unknown problem kind {p.kind!r}")
    return f"line {error.line}: {message}"
