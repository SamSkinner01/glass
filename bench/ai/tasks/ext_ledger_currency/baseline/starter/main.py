import sys

from errors import JournalError, explain
from journal import Journal
from ledger import balances, rollup
from parser import parse_journal
from report import balance_report, register_report

USAGE = "usage: ledger balance [ACCOUNT] | register ACCOUNT | stats"
"""The message for arguments `run` doesn't understand."""


def run(args: list[str], text: str) -> str:
    """Parses the journal `text` and runs the command in `args`; raises ValueError(message).

    `balance` or `balance ACCOUNT` (balance_report), `register ACCOUNT` (register_report) or
    `stats`. A journal error gives its `explain` message, other arguments give USAGE, and an
    account that is neither declared nor an ancestor of a declared one gives "unknown account `X`".
    """
    try:
        journal = parse_journal(text)
    except JournalError as e:
        raise ValueError(explain(e)) from None
    command = args[0] if args else ""
    if command == "balance" and len(args) == 1:
        return balance_report(journal, "")
    if command == "balance" and len(args) == 2:
        _known(journal, args[1])
        return balance_report(journal, args[1])
    if command == "register" and len(args) == 2:
        _known(journal, args[1])
        return register_report(journal, args[1])
    if command == "stats" and len(args) == 1:
        return _stats(journal)
    raise ValueError(USAGE)


def main() -> int:
    """Reads a journal from standard input and prints what the arguments ask for."""
    try:
        print(run(sys.argv[1:], sys.stdin.read()))
    except ValueError as e:
        print(f"error: {e}", file=sys.stderr)
        return 1
    return 0


def _known(journal: Journal, account: str) -> None:
    if account not in rollup(balances(journal)):
        raise ValueError(f"unknown account `{account}`")


def _stats(journal: Journal) -> str:
    """"3 transactions, 7 postings, 5 accounts", then "from DATE to DATE" if there are transactions."""
    postings = sum(len(t.postings) for t in journal.transactions)
    counts = [
        _count(len(journal.transactions), "transaction"),
        _count(postings, "posting"),
        _count(len(journal.accounts), "account"),
    ]
    summary = ", ".join(counts)
    if journal.transactions:
        return f"{summary}\nfrom {journal.transactions[0].date} to {journal.transactions[-1].date}"
    return summary


def _count(n: int, noun: str) -> str:
    return f"1 {noun}" if n == 1 else f"{n} {noun}s"


if __name__ == "__main__":
    sys.exit(main())
