```python path=recurrence.py
import calendar
import heapq
from dataclasses import dataclass, field
from datetime import date
from itertools import islice, takewhile

MAX_ORDINAL = date.max.toordinal()
FREQS = ("DAILY", "WEEKLY", "MONTHLY", "YEARLY")
WEEKDAYS = ("MO", "TU", "WE", "TH", "FR", "SA", "SU")
NAMES = ("FREQ", "INTERVAL", "COUNT", "UNTIL", "BYMONTH", "BYWEEKNO", "BYYEARDAY",
         "BYMONTHDAY", "BYDAY", "BYSETPOS", "WKST", "RDATE", "EXDATE")


class RuleError(Exception):
    """Why a rule couldn't be parsed (see "Errors").

    kind is "malformed", "unknown_part", "duplicate_part", "bad_value", "missing_freq",
    "count_and_until", "part_not_allowed" or "ordinal_not_allowed".
    """

    def __init__(self, kind: str, index: int = 0, name: str = "", value: str = ""):
        super().__init__(kind, index, name, value)
        self.kind = kind
        self.index = index
        self.name = name
        self.value = value


@dataclass
class Rule:
    freq: str | None = None
    interval: int = 1
    count: int | None = None
    until: date | None = None
    bymonth: list[int] | None = None
    byweekno: list[int] | None = None
    byyearday: list[int] | None = None
    bymonthday: list[int] | None = None
    byday: list[tuple[int | None, int, str]] | None = None
    bysetpos: list[int] | None = None
    wkst: int = 0
    rdate: list[date] = field(default_factory=list)
    exdate: list[date] = field(default_factory=list)


@dataclass(frozen=True)
class _Filters:
    bymonth: list[int] | None
    bymonthday: list[int] | None
    byyearday: list[int] | None
    byweekno: list[int] | None
    byday: list[tuple[int | None, int, str]] | None


def parse_date(text: str) -> date | None:
    """Parses a date written YYYY-MM-DD."""
    if len(text) != 10 or text[4] != "-" or text[7] != "-":
        return None
    if not all(_is_digit(c) for i, c in enumerate(text) if i not in (4, 7)):
        return None
    return _make_date(int(text[0:4]), int(text[5:7]), int(text[8:10]))


def format_date(d: date) -> str:
    """Formats a date as YYYY-MM-DD."""
    return f"{d.year:04d}-{d.month:02d}-{d.day:02d}"


def parse_rule(text: str) -> Rule:
    """Parses a rule; raises RuleError."""
    rule = Rule()
    positions: dict[str, int] = {}
    for number, part in enumerate(text.split(";"), start=1):
        eq = part.find("=")
        if eq <= 0:
            raise RuleError("malformed", index=number)
        name, value = part[:eq], part[eq + 1:]
        if name not in NAMES:
            raise RuleError("unknown_part", name=name)
        if name in positions:
            raise RuleError("duplicate_part", name=name)
        positions[name] = number
        _set_part(rule, name, value)
    if rule.freq is None:
        raise RuleError("missing_freq")
    if rule.count is not None and rule.until is not None:
        raise RuleError("count_and_until")
    if rule.freq != "YEARLY":
        late = [name for name in ("BYWEEKNO", "BYYEARDAY") if name in positions]
        if late:
            raise RuleError("part_not_allowed", name=min(late, key=lambda n: positions[n]))
    if rule.freq in ("DAILY", "WEEKLY") or rule.byweekno is not None:
        for ordinal, _, raw in rule.byday or []:
            if ordinal is not None:
                raise RuleError("ordinal_not_allowed", value=raw)
    return rule


def occurrences(rule: Rule, start: date, limit: int) -> list[date]:
    """The first `limit` occurrences of `rule` from `start`, fewer if there are fewer."""
    return [date.fromordinal(o) for o in islice(_sequence(rule, start), limit)]


def between(rule: Rule, start: date, first: date, last: date) -> list[date]:
    """The occurrences of `rule` from `start` that fall from `first` to `last`, both included."""
    if first > last:
        return []
    low, high = first.toordinal(), last.toordinal()
    later = (o for o in _sequence(rule, start) if o >= low)
    return [date.fromordinal(o) for o in takewhile(lambda o: o <= high, later)]


# ---- rule text -------------------------------------------------------------

def _set_part(rule: Rule, name: str, value: str) -> None:
    if name == "FREQ":
        rule.freq = _scalar(name, value, value if value in FREQS else None)
    elif name == "INTERVAL":
        rule.interval = _scalar(name, value, _uint(value, 1, 1000))
    elif name == "COUNT":
        rule.count = _scalar(name, value, _uint(value, 1, 100000))
    elif name == "UNTIL":
        rule.until = _scalar(name, value, _compact(value))
    elif name == "BYMONTH":
        rule.bymonth = _list(name, value, lambda t: _uint(t, 1, 12))
    elif name == "BYWEEKNO":
        rule.byweekno = _list(name, value, lambda t: _sint(t, 53))
    elif name == "BYYEARDAY":
        rule.byyearday = _list(name, value, lambda t: _sint(t, 366))
    elif name == "BYMONTHDAY":
        rule.bymonthday = _list(name, value, lambda t: _sint(t, 31))
    elif name == "BYDAY":
        rule.byday = _byday(value)
    elif name == "BYSETPOS":
        rule.bysetpos = _list(name, value, lambda t: _sint(t, 366))
    elif name == "WKST":
        rule.wkst = _scalar(name, value, WEEKDAYS.index(value) if value in WEEKDAYS else None)
    elif name == "RDATE":
        rule.rdate = _list(name, value, _compact)
    elif name == "EXDATE":
        rule.exdate = _list(name, value, _compact)


def _scalar(name: str, value: str, parsed):
    if parsed is None:
        raise RuleError("bad_value", name=name, value=value)
    return parsed


def _list(name: str, value: str, parse) -> list:
    out = []
    for item in value.split(","):
        parsed = parse(item)
        if parsed is None:
            raise RuleError("bad_value", name=name, value=item)
        out.append(parsed)
    return out


def _byday(value: str) -> list[tuple[int | None, int, str]]:
    out = []
    for item in value.split(","):
        code = item[-2:]
        if len(item) < 2 or code not in WEEKDAYS:
            raise RuleError("bad_value", name="BYDAY", value=item)
        prefix = item[:-2]
        ordinal = None
        if prefix:
            ordinal = _sint(prefix, 53)
            if ordinal is None:
                raise RuleError("bad_value", name="BYDAY", value=item)
        out.append((ordinal, WEEKDAYS.index(code), item))
    return out


def _is_digit(c: str) -> bool:
    return "0" <= c <= "9"


def _unsigned_text(text: str) -> bool:
    return bool(text) and all(_is_digit(c) for c in text)


def _magnitude(digits: str) -> int:
    digits = digits.lstrip("0")
    if len(digits) > 9:
        return 10 ** 9
    return int(digits) if digits else 0


def _uint(text: str, low: int, high: int) -> int | None:
    if not _unsigned_text(text):
        return None
    n = _magnitude(text)
    return n if low <= n <= high else None


def _sint(text: str, high: int) -> int | None:
    body = text[1:] if text[:1] in ("+", "-") else text
    if not _unsigned_text(body):
        return None
    n = _magnitude(body)
    if not 1 <= n <= high:
        return None
    return -n if text.startswith("-") else n


def _compact(text: str) -> date | None:
    if len(text) != 8 or not _unsigned_text(text):
        return None
    return _make_date(int(text[0:4]), int(text[4:6]), int(text[6:8]))


def _make_date(year: int, month: int, day: int) -> date | None:
    try:
        return date(year, month, day)
    except ValueError:
        return None


# ---- calendar helpers (ordinals: day 1 is 0001-01-01) -----------------------

def _jan1(year: int) -> int:
    """The ordinal of January 1 of `year`; works for years 0 and 10000 too."""
    p = year - 1
    return p * 365 + p // 4 - p // 100 + p // 400 + 1


def _week(o: int, wkst: int) -> tuple[int, int]:
    """The week number of ordinal `o` in its week-numbering year, and how many weeks that year has."""
    year = date.fromordinal(o).year

    def first_day(n: int) -> int:
        jan4 = _jan1(n) + 3
        return jan4 - (jan4 + 6 - wkst) % 7

    if o >= first_day(year + 1):
        n = year + 1
    elif o >= first_day(year):
        n = year
    else:
        n = year - 1
    start = first_day(n)
    return (o - start) // 7 + 1, (first_day(n + 1) - start) // 7


def _filters(rule: Rule, start: date) -> _Filters:
    """The filters of the rule, with the defaults from `start` when it has no day filter (step 1)."""
    bymonth, bymonthday, byday = rule.bymonth, rule.bymonthday, rule.byday
    if not (byday or bymonthday or rule.byyearday or rule.byweekno):
        if rule.freq == "WEEKLY":
            byday = [(None, start.weekday(), "")]
        elif rule.freq == "MONTHLY":
            bymonthday = [start.day]
        elif rule.freq == "YEARLY":
            bymonthday = [start.day]
            if bymonth is None:
                bymonth = [start.month]
    return _Filters(bymonth, bymonthday, rule.byyearday, rule.byweekno, byday)


def _matches(o: int, flt: _Filters, scope_year: bool, wkst: int) -> bool:
    d = date.fromordinal(o)
    if flt.bymonth is not None and d.month not in flt.bymonth:
        return False
    jan1 = _jan1(d.year)
    yday = o - jan1 + 1
    ylen = _jan1(d.year + 1) - jan1
    dim = calendar.monthrange(d.year, d.month)[1]
    if flt.byyearday is not None and not any(yday == (n if n > 0 else ylen + n + 1) for n in flt.byyearday):
        return False
    if flt.bymonthday is not None and not any(d.day == (n if n > 0 else dim + n + 1) for n in flt.bymonthday):
        return False
    if flt.byweekno is not None:
        week, weeks = _week(o, wkst)
        if not any(week == (n if n > 0 else weeks + n + 1) for n in flt.byweekno):
            return False
    if flt.byday is not None:
        wd = (o + 6) % 7
        found = False
        for ordinal, weekday, _ in flt.byday:
            if weekday != wd:
                continue
            if ordinal is None:
                found = True
                break
            if scope_year:
                pos, back = (yday - 1) // 7 + 1, (ylen - yday) // 7 + 1
            else:
                pos, back = (d.day - 1) // 7 + 1, (dim - d.day) // 7 + 1
            if (ordinal > 0 and pos == ordinal) or (ordinal < 0 and back == -ordinal):
                found = True
                break
        if not found:
            return False
    return True


def _select(candidates: list[int], positions: list[int]) -> list[int]:
    n = len(candidates)
    picked = set()
    for p in positions:
        if 0 < p <= n:
            picked.add(candidates[p - 1])
        elif -n <= p < 0:
            picked.add(candidates[n + p])
    return sorted(picked)


def _rule_dates(rule: Rule, start: date):
    """The rule dates (steps 1 to 4), as ordinals in increasing order."""
    flt = _filters(rule, start)
    scope_year = rule.freq == "YEARLY" and flt.bymonth is None
    start_o = start.toordinal()
    until_o = rule.until.toordinal() if rule.until is not None else None
    first_week = start_o - (start.weekday() - rule.wkst) % 7
    first_month = start.year * 12 + start.month - 1
    produced = idle = k = 0
    while True:
        step = rule.interval * k
        if rule.freq == "DAILY":
            first = start_o + step
            last = first
        elif rule.freq == "WEEKLY":
            first = first_week + 7 * step
            last = first + 6
        elif rule.freq == "MONTHLY":
            year, month = divmod(first_month + step, 12)
            if year > 9999:
                return
            month += 1
            first = date(year, month, 1).toordinal()
            last = first + calendar.monthrange(year, month)[1] - 1
        else:
            year = start.year + step
            if year > 9999:
                return
            first = date(year, 1, 1).toordinal()
            last = date(year, 12, 31).toordinal()
        if first > MAX_ORDINAL or (until_o is not None and first > until_o):
            return
        k += 1
        candidates = [o for o in range(max(first, 1), min(last, MAX_ORDINAL) + 1)
                      if _matches(o, flt, scope_year, rule.wkst)]
        if rule.bysetpos is not None:
            candidates = _select(candidates, rule.bysetpos)
        added = [o for o in candidates if o >= start_o and (until_o is None or o <= until_o)]
        for o in added:
            yield o
            produced += 1
            if produced == rule.count:
                return
        idle = 0 if added else idle + 1
        if idle == 1000:
            return


def _sequence(rule: Rule, start: date):
    """The occurrences as ordinals (step 5): rule dates plus RDATE, minus EXDATE, each once."""
    start_o = start.toordinal()
    rdates = sorted({d.toordinal() for d in rule.rdate if d.toordinal() >= start_o})
    exdates = {d.toordinal() for d in rule.exdate}
    last = None
    for o in heapq.merge(_rule_dates(rule, start), rdates):
        if o == last:
            continue
        last = o
        if o not in exdates:
            yield o
```


