"""Expand calendar recurrence rules (a simplified iCalendar RRULE) for whole dates."""

import heapq
from dataclasses import dataclass
from datetime import date


class RuleError(Exception):
    """Why a rule couldn't be parsed.

    kind is "malformed", "unknown_part", "duplicate_part", "bad_value", "missing_freq",
    "count_and_until", "part_not_allowed" or "ordinal_not_allowed"; the spec says which other
    fields each kind sets.
    """

    def __init__(self, kind: str, index: int = 0, name: str = "", value: str = ""):
        super().__init__(kind, index, name, value)
        self.kind = kind
        self.index = index
        self.name = name
        self.value = value


WEEKDAYS = ["MO", "TU", "WE", "TH", "FR", "SA", "SU"]
FREQS = ["DAILY", "WEEKLY", "MONTHLY", "YEARLY"]
PARTS = [
    "FREQ",
    "INTERVAL",
    "COUNT",
    "UNTIL",
    "BYMONTH",
    "BYWEEKNO",
    "BYYEARDAY",
    "BYMONTHDAY",
    "BYDAY",
    "BYSETPOS",
    "WKST",
    "RDATE",
    "EXDATE",
]
FIRST_DAY = date(1, 1, 1).toordinal()
LAST_DAY = date(9999, 12, 31).toordinal()
EMPTY_PERIODS = 1000


@dataclass
class Rule:
    """A parsed rule. by_day holds (weekday, ordinal) pairs, weekday 0 = Monday, ordinal 0 = none."""

    freq: str
    interval: int = 1
    count: int | None = None
    until: date | None = None
    by_month: list[int] | None = None
    by_week_no: list[int] | None = None
    by_year_day: list[int] | None = None
    by_month_day: list[int] | None = None
    by_day: list[tuple[int, int]] | None = None
    by_set_pos: list[int] | None = None
    week_start: int = 0
    rdates: list[date] | None = None
    exdates: list[date] | None = None


def parse_date(text: str) -> date | None:
    """Parses YYYY-MM-DD; None unless the text is exactly that form and a real date."""
    if len(text) != 10 or text[4] != "-" or text[7] != "-":
        return None
    return _make_date(text[0:4], text[5:7], text[8:10])


def format_date(d: date) -> str:
    """Formats a date as YYYY-MM-DD, with a four-digit year."""
    return f"{d.year:04d}-{d.month:02d}-{d.day:02d}"


def _make_date(y: str, m: str, d: str) -> date | None:
    if not all(_is_digits(p) for p in (y, m, d)):
        return None
    try:
        return date(int(y), int(m), int(d))
    except ValueError:
        return None


def _compact_date(text: str) -> date | None:
    """A date written YYYYMMDD."""
    if len(text) != 8:
        return None
    return _make_date(text[0:4], text[4:6], text[6:8])


def _is_digits(text: str) -> bool:
    return text != "" and all(c in "0123456789" for c in text)


def _number(text: str, signed: bool, low: int, high: int) -> int | None:
    """The integer `text` if it is written correctly and its absolute value is in low..high."""
    body = text[1:] if signed and text[:1] in ("+", "-") else text
    if not _is_digits(body):
        return None
    value = int(body)
    if not low <= value <= high:
        return None
    return -value if text.startswith("-") else value


def _weekday_item(text: str) -> tuple[int, int] | None:
    if len(text) < 2 or text[-2:] not in WEEKDAYS:
        return None
    prefix = text[:-2]
    ordinal = 0
    if prefix:
        ordinal = _number(prefix, signed=True, low=1, high=53)
        if ordinal is None:
            return None
    return (WEEKDAYS.index(text[-2:]), ordinal)


def _parse_list(name: str, value: str, item):
    out = []
    for raw in value.split(","):
        parsed = item(raw)
        if parsed is None:
            raise RuleError("bad_value", name=name, value=raw)
        out.append(parsed)
    return out


def parse_rule(text: str) -> Rule:
    """Parses a rule; raises RuleError."""
    seen: dict[str, str] = {}
    for index, part in enumerate(text.split(";"), start=1):
        name, eq, value = part.partition("=")
        if not eq or not name:
            raise RuleError("malformed", index=index)
        if name not in PARTS:
            raise RuleError("unknown_part", name=name)
        if name in seen:
            raise RuleError("duplicate_part", name=name)
        seen[name] = value
        _check_value(name, value)
    if "FREQ" not in seen:
        raise RuleError("missing_freq")
    if "COUNT" in seen and "UNTIL" in seen:
        raise RuleError("count_and_until")
    if seen["FREQ"] != "YEARLY":
        for name in seen:
            if name in ("BYWEEKNO", "BYYEARDAY"):
                raise RuleError("part_not_allowed", name=name)
    rule = Rule(freq=seen["FREQ"])
    for name, value in seen.items():
        _apply(rule, name, value)
    if (rule.freq in ("DAILY", "WEEKLY") or rule.by_week_no) and rule.by_day:
        for raw, (_, ordinal) in zip(seen["BYDAY"].split(","), rule.by_day):
            if ordinal != 0:
                raise RuleError("ordinal_not_allowed", value=raw)
    return rule


def _check_value(name: str, value: str) -> None:
    rule = Rule(freq="DAILY")
    _apply(rule, name, value)


def _apply(rule: Rule, name: str, value: str) -> None:
    def single(parsed):
        if parsed is None:
            raise RuleError("bad_value", name=name, value=value)
        return parsed

    if name == "FREQ":
        rule.freq = single(value if value in FREQS else None)
    elif name == "INTERVAL":
        rule.interval = single(_number(value, signed=False, low=1, high=1000))
    elif name == "COUNT":
        rule.count = single(_number(value, signed=False, low=1, high=100000))
    elif name == "UNTIL":
        rule.until = single(_compact_date(value))
    elif name == "RDATE":
        rule.rdates = _parse_list(name, value, _compact_date)
    elif name == "EXDATE":
        rule.exdates = _parse_list(name, value, _compact_date)
    elif name == "BYWEEKNO":
        rule.by_week_no = _parse_list(name, value, lambda t: _number(t, signed=True, low=1, high=53))
    elif name == "BYYEARDAY":
        rule.by_year_day = _parse_list(name, value, lambda t: _number(t, signed=True, low=1, high=366))
    elif name == "WKST":
        rule.week_start = single(WEEKDAYS.index(value) if value in WEEKDAYS else None)
    elif name == "BYMONTH":
        rule.by_month = _parse_list(name, value, lambda t: _number(t, signed=False, low=1, high=12))
    elif name == "BYMONTHDAY":
        rule.by_month_day = _parse_list(name, value, lambda t: _number(t, signed=True, low=1, high=31))
    elif name == "BYDAY":
        rule.by_day = _parse_list(name, value, _weekday_item)
    elif name == "BYSETPOS":
        rule.by_set_pos = _parse_list(name, value, lambda t: _number(t, signed=True, low=1, high=366))


def _days_in_month(year: int, month: int) -> int:
    if month == 12:
        return 31
    return (date(year, month + 1, 1) - date(year, month, 1)).days


def _days_in_year(year: int) -> int:
    return 366 if year % 4 == 0 and (year % 100 != 0 or year % 400 == 0) else 365


def _year_start(year: int) -> int:
    """The ordinal of January 1 of `year`, for any year (year 0 and 10000 included)."""
    y = year - 1
    return y * 365 + y // 4 - y // 100 + y // 400 + 1


def _week1_start(year: int, week_start: int) -> int:
    """The ordinal of the first day of week 1 of `year`: the week containing January 4."""
    jan4 = _year_start(year) + 3
    return jan4 - ((jan4 - 1) % 7 - week_start) % 7


def _week_number(o: int, week_start: int) -> tuple[int, int]:
    """The day's week number in its own week-numbering year, and that year's number of weeks."""
    first = o - ((o - 1) % 7 - week_start) % 7
    fourth = first + 3
    if fourth < FIRST_DAY:
        wy = 0
    elif fourth > LAST_DAY:
        wy = 10000
    else:
        wy = date.fromordinal(fourth).year
    start = _week1_start(wy, week_start)
    weeks = (_week1_start(wy + 1, week_start) - start) // 7
    return (first - start) // 7 + 1, weeks


def _rule_dates(rule: Rule, start: date):
    """Yields the ordinals (date.toordinal()) of the rule dates, in order."""
    by_month, by_month_day, by_day = rule.by_month, rule.by_month_day, rule.by_day
    if not by_day and not by_month_day and not rule.by_week_no and not rule.by_year_day:
        if rule.freq == "WEEKLY":
            by_day = [(start.weekday(), 0)]
        elif rule.freq == "MONTHLY":
            by_month_day = [start.day]
        elif rule.freq == "YEARLY":
            by_month_day = [start.day]
            if not by_month:
                by_month = [start.month]
    in_month = rule.freq == "MONTHLY" or (rule.freq == "YEARLY" and bool(by_month))

    def matches(o: int) -> bool:
        d = date.fromordinal(o)
        if by_month and d.month not in by_month:
            return False
        if rule.by_year_day:
            doy, diy = o - _year_start(d.year) + 1, _days_in_year(d.year)
            if not any(n == doy or n == doy - diy - 1 for n in rule.by_year_day):
                return False
        if rule.by_week_no:
            week, weeks = _week_number(o, rule.week_start)
            if not any(n == week or n == week - weeks - 1 for n in rule.by_week_no):
                return False
        dim = _days_in_month(d.year, d.month)
        if by_month_day and not any(n == d.day or n == d.day - dim - 1 for n in by_month_day):
            return False
        if by_day:
            if in_month:
                pos, size = d.day, dim
            else:
                pos, size = o - date(d.year, 1, 1).toordinal() + 1, _days_in_year(d.year)
            forward, backward = (pos - 1) // 7 + 1, (size - pos) // 7 + 1
            if not any(
                w == d.weekday() and (n == 0 or n == forward or n == -backward) for w, n in by_day
            ):
                return False
        return True

    s = start.toordinal()
    until = rule.until.toordinal() if rule.until else LAST_DAY
    week0 = s - (start.weekday() - rule.week_start) % 7
    produced, empty, k = 0, 0, 0
    while True:
        step = k * rule.interval
        if rule.freq == "DAILY":
            first, size = s + step, 1
        elif rule.freq == "WEEKLY":
            first, size = week0 + 7 * step, 7
        elif rule.freq == "MONTHLY":
            year, month0 = divmod(start.year * 12 + start.month - 1 + step, 12)
            if year > 9999:
                return
            first, size = date(year, month0 + 1, 1).toordinal(), _days_in_month(year, month0 + 1)
        else:
            year = start.year + step
            if year > 9999:
                return
            first, size = date(year, 1, 1).toordinal(), _days_in_year(year)
        if first > LAST_DAY or first > until:
            return
        days = [o for o in range(first, first + size) if FIRST_DAY <= o <= LAST_DAY and matches(o)]
        if rule.by_set_pos:
            picked = set()
            for n in rule.by_set_pos:
                i = n - 1 if n > 0 else len(days) + n
                if 0 <= i < len(days):
                    picked.add(days[i])
            days = sorted(picked)
        here = 0
        for o in days:
            if s <= o <= until:
                yield o
                here += 1
                produced += 1
                if rule.count is not None and produced == rule.count:
                    return
        empty = 0 if here else empty + 1
        if empty == EMPTY_PERIODS:
            return
        k += 1


def _sequence(rule: Rule, start: date):
    """Yields the ordinals of the occurrences: rule dates plus RDATE, minus EXDATE."""
    s = start.toordinal()
    excluded = {d.toordinal() for d in rule.exdates or []}
    extra = sorted({d.toordinal() for d in rule.rdates or [] if d.toordinal() >= s})
    previous = 0
    for o in heapq.merge(_rule_dates(rule, start), extra):
        if o != previous and o not in excluded:
            yield o
        previous = o


def occurrences(rule: Rule, start: date, limit: int) -> list[date]:
    """The first `limit` occurrences of `rule` starting at `start` (fewer if the rule ends first)."""
    out: list[date] = []
    if limit <= 0:
        return out
    for o in _sequence(rule, start):
        out.append(date.fromordinal(o))
        if len(out) == limit:
            break
    return out


def between(rule: Rule, start: date, first: date, last: date) -> list[date]:
    """The occurrences of `rule` starting at `start` from `first` to `last`, both included."""
    lo, hi = first.toordinal(), last.toordinal()
    out: list[date] = []
    for o in _sequence(rule, start):
        if o > hi:
            break
        if o >= lo:
            out.append(date.fromordinal(o))
    return out
