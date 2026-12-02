from dataclasses import dataclass, field

from audit_log import AuditEntry
from engine import apply
from parse import parse_line
from products import Catalog
from stock import Stock, StockError, explain


@dataclass
class Session:
    """The stock after running a journal, and every audit entry in order."""
    stock: Stock = field(default_factory=Stock.empty)
    audit: list[AuditEntry] = field(default_factory=list)


def run(catalog: Catalog, lines: list[str]) -> Session:
    """Runs journal lines in order, starting from an empty stock. Blank lines are skipped.

    The first line that fails raises ValueError("line N: message"), where N counts every line
    from 1 and message is the parse_line error, "date D comes before D0" when the line's date D
    is earlier than the date of the previous journal line D0, or explain() of the StockError.
    """
    stock = Stock.empty()
    audit: list[AuditEntry] = []
    last = None
    for i, text in enumerate(lines):
        if not text.strip():
            continue
        at = f"line {i + 1}"
        try:
            line = parse_line(text)
        except ValueError as e:
            raise ValueError(f"{at}: {e}") from None
        if last is not None and line.date.is_before(last):
            raise ValueError(f"{at}: date {line.date.iso()} comes before {last.iso()}")
        try:
            stock, entries = apply(stock, catalog, line)
        except StockError as e:
            raise ValueError(f"{at}: {explain(e)}") from None
        audit.extend(entries)
        last = line.date
    return Session(stock=stock, audit=audit)
