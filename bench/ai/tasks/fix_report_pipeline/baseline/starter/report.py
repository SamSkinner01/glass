from pages import paginate
from stats import Group

WIDTH = 54
"""The width of every line of the table."""

REGION_WIDTH = 16
"""The longest region name shown in full."""

_WIDTHS = [REGION_WIDTH, 6, 6, 12, 10]


def render(groups: list[Group], overall: Group, page_size: int, skipped: list[int]) -> str:
    """The report: one page per `page_size` groups, each page a title line with "page N of M",
    the column headings and a rule, then its rows; pages are separated by an empty line. After
    the last page come a rule, the `overall` row and, if any rows were skipped,
    "Skipped lines: 4, 9" with their line numbers."""
    pages = paginate(groups, page_size)
    lines = []
    for i, page in enumerate(pages):
        if i > 0:
            lines.append("")
        lines.append("Sales by region" + f"page {i + 1} of {len(pages)}".rjust(WIDTH - 15))
        lines.append(_columns(["Region", "Orders", "Units", "Total", "Average"]))
        lines.append(_rule())
        for group in page:
            lines.append(row(group))
    lines.append(_rule())
    lines.append(row(overall))
    if skipped:
        lines.append("Skipped lines: " + ", ".join(str(n) for n in skipped))
    return "\n".join(lines)


def row(group: Group) -> str:
    """A group's row: the region (cut to 15 characters and `~` if it is longer than
    REGION_WIDTH), orders, units, total and average."""
    region = group.region
    if len(region) > REGION_WIDTH:
        region = region[: REGION_WIDTH - 1] + "~"
    return _columns([
        region,
        str(group.orders),
        str(group.units),
        format_cents(group.total_cents),
        format_cents(group.average_cents),
    ])


def format_cents(cents: int) -> str:
    """Cents with thousands separators and two decimals: 123456 is "1,234.56"."""
    return f"{cents // 100:,}.{cents % 100:02d}"


def _columns(cells: list[str]) -> str:
    """The five cells padded to their columns (the first left-aligned, the others
    right-aligned) and joined with single spaces."""
    return " ".join([cells[0].ljust(_WIDTHS[0])] + [c.rjust(w) for c, w in zip(cells[1:], _WIDTHS[1:])])


def _rule() -> str:
    return " ".join("-" * w for w in _WIDTHS)
