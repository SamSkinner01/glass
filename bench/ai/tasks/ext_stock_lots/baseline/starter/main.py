import sys

from audit_log import format_entry
from products import parse_catalog
from reports import activity_report, reorder_report, stock_report
from session import run


def main() -> int:
    """Reads the catalog, a line `---`, then the journal from standard input, and prints the
    audit log, the stock report, the reorder report and the activity report, each under a
    heading."""
    lines = sys.stdin.read().splitlines()
    try:
        if "---" not in lines:
            raise ValueError("expected a line `---` after the catalog")
        split = lines.index("---")
        catalog = parse_catalog(lines[:split])
        session = run(catalog, lines[split + 1:])
    except ValueError as e:
        print(f"error: {e}", file=sys.stderr)
        return 1
    print("# audit")
    for entry in session.audit:
        print(format_entry(entry))
    print("# stock")
    for line in stock_report(session.stock, catalog):
        print(line)
    print("# reorder")
    for line in reorder_report(session.stock, catalog):
        print(line)
    print("# activity")
    for line in activity_report(session.audit):
        print(line)
    return 0


if __name__ == "__main__":
    sys.exit(main())
