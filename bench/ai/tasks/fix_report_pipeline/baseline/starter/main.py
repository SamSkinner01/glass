import sys
from dataclasses import dataclass, field

from clean import clean, find_columns
from csv_reader import CsvError, parse_csv
from filters import SortBy, only_regions, sort_by, sort_groups
from report import render
from stats import overall, summarize


@dataclass
class Options:
    """What the report shows: groups per page, their order, and the regions to keep (all if empty)."""
    page_size: int = 5
    sort: SortBy = SortBy.TOTAL
    only: list[str] = field(default_factory=list)


def build_report(text: str, options: Options) -> str:
    """The report for the sales CSV `text`; raises ValueError(message).

    The header row's columns are found, invalid rows are skipped, the sales are restricted to
    `options.only`, grouped by region, sorted and rendered. Errors: "line N: REASON" for
    malformed CSV, "no header row" when every line is blank, and the missing-column message.
    """
    try:
        records = parse_csv(text)
    except CsvError as e:
        raise ValueError(f"line {e.line}: {e.reason}") from None
    if not records:
        raise ValueError("no header row")
    columns = find_columns(records[0].fields)
    cleaned = clean(records[1:], columns)
    sales = only_regions(cleaned.sales, options.only)
    groups = sort_groups(summarize(sales), options.sort)
    return render(groups, overall(sales), options.page_size, cleaned.skipped)


def parse_args(args: list[str]) -> Options:
    """Reads `--page-size N` (1 to 100, default 5), `--sort total|orders|average|region`
    (default total) and `--only REGION`, which may be repeated (default: every region).
    Raises ValueError."""
    options = Options()
    i = 0
    while i < len(args):
        value = args[i + 1] if i + 1 < len(args) else None
        match args[i]:
            case "--page-size":
                size = int(value) if value is not None and _is_int(value) else 0
                if size < 1 or size > 100:
                    raise ValueError("`--page-size` needs a whole number from 1 to 100")
                options.page_size = size
            case "--sort":
                order = sort_by(value or "")
                if order is None:
                    raise ValueError("`--sort` must be total, orders, average or region")
                options.sort = order
            case "--only":
                if value is None:
                    raise ValueError("`--only` needs a region")
                options.only.append(value)
            case other:
                raise ValueError(f"unknown option `{other}`")
        i += 2
    return options


def main() -> int:
    """Reads sales CSV from standard input and prints the report."""
    try:
        options = parse_args(sys.argv[1:])
        print(build_report(sys.stdin.read(), options))
    except ValueError as e:
        print(f"error: {e}", file=sys.stderr)
        return 1
    return 0


def _is_int(text: str) -> bool:
    body = text[1:] if text[:1] in ("+", "-") else text
    return body != "" and all("0" <= c <= "9" for c in body)


if __name__ == "__main__":
    sys.exit(main())
