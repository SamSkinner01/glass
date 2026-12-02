```python path=recurrence.py
from dataclasses import dataclass, field
from datetime import date

_MAXORD = date.max.toordinal()
_WD = {"MO": 0, "TU": 1, "WE": 2, "TH": 3, "FR": 4, "SA": 5, "SU": 6}
_PARTS = ("FREQ", "INTERVAL", "COUNT", "UNTIL", "BYMONTH", "BYWEEKNO", "BYYEARDAY", "BYMONTHDAY",
          "BYDAY", "BYSETPOS", "WKST", "RDATE", "EXDATE")
_DIGITS = "0123456789"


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
    freq: str = "DAILY"
    interval: int = 1
    count: int | None = None
    until: int | None = None  # ordinal
    bymonth: list | None = None
    byweekno: list | None = None
    byyearday: list | None = None
    bymonthday: list | None = None
    byday: list | None = None  # (ordinal or None, weekday)
    bysetpos: list | None = None
    wkst: int = 0
    rdate: list = field(default_factory=list)  # ordinals
    exdate: set = field(default_factory=set)  # ordinals
    names: list = field(default_factory=list)


def _all_digits(s: str) -> bool:
    return s != "" and all(c in _DIGITS for c in s)


def _uint(s: str):
    return int(s) if _all_digits(s) else None


def _sint(s: str):
    if s[:1] in ("+", "-"):
        body = s[1:]
        if not _all_digits(body):
            return None
        n = int(body)
        return -n if s[0] == "-" else n
    return int(s) if _all_digits(s) else None


def parse_date(text: str) -> date | None:
    """Parses a date written YYYY-MM-DD."""
    if len(text) != 10 or text[4] != "-" or text[7] != "-":
        return None
    digits = text[:4] + text[5:7] + text[8:]
    if not _all_digits(digits):
        return None
    try:
        return date(int(text[:4]), int(text[5:7]), int(text[8:]))
    except ValueError:
        return None


def format_date(d: date) -> str:
    """Formats a date as YYYY-MM-DD."""
    return f"{d.year:04d}-{d.month:02d}-{d.day:02d}"


def _compact(s: str):
    if len(s) != 8 or not _all_digits(s):
        return None
    try:
        return date(int(s[:4]), int(s[4:6]), int(s[6:])).toordinal()
    except ValueError:
        return None


def _ranged(lo: int, hi: int, signed: bool):
    def f(item: str):
        n = _sint(item) if signed else _uint(item)
        if n is None:
            return None
        if signed:
            if n == 0 or n < -hi or n > hi:
                return None
        elif n < lo or n > hi:
            return None
        return n
    return f


def _byday_item(item: str):
    if len(item) < 2 or item[-2:] not in _WD:
        return None
    wd = _WD[item[-2:]]
    pre = item[:-2]
    if pre == "":
        return (None, wd)
    n = _sint(pre)
    if n is None or n == 0 or n < -53 or n > 53:
        return None
    return (n, wd)


def _list(value: str, fn):
    """Returns (parsed list, None) or (None, first bad item)."""
    out = []
    for item in value.split(","):
        v = fn(item) if item != "" else None
        if v is None:
            return None, item
        out.append(v)
    return out, None


def parse_rule(text: str) -> Rule:
    """Parses a rule; raises RuleError."""
    rule = Rule()
    seen: dict[str, str] = {}
    have_freq = False
    for i, part in enumerate(text.split(";"), 1):
        if "=" not in part or part.startswith("="):
            raise RuleError("malformed", index=i)
        name, value = part.split("=", 1)
        if name not in _PARTS:
            raise RuleError("unknown_part", name=name)
        if name in seen:
            raise RuleError("duplicate_part", name=name)
        seen[name] = value
        rule.names.append(name)

        def bad():
            return RuleError("bad_value", name=name, value=value)

        if name == "FREQ":
            if value not in ("DAILY", "WEEKLY", "MONTHLY", "YEARLY"):
                raise bad()
            rule.freq = value
            have_freq = True
        elif name == "INTERVAL":
            n = _uint(value)
            if n is None or n < 1 or n > 1000:
                raise bad()
            rule.interval = n
        elif name == "COUNT":
            n = _uint(value)
            if n is None or n < 1 or n > 100000:
                raise bad()
            rule.count = n
        elif name == "UNTIL":
            o = _compact(value)
            if o is None:
                raise bad()
            rule.until = o
        elif name == "WKST":
            if value not in _WD:
                raise bad()
            rule.wkst = _WD[value]
        elif name in ("RDATE", "EXDATE"):
            lst, badi = _list(value, _compact)
            if lst is None:
                raise RuleError("bad_value", name=name, value=badi)
            if name == "RDATE":
                rule.rdate = lst
            else:
                rule.exdate = set(lst)
        else:
            if name == "BYMONTH":
                fn, attr = _ranged(1, 12, False), "bymonth"
            elif name == "BYWEEKNO":
                fn, attr = _ranged(1, 53, True), "byweekno"
            elif name == "BYYEARDAY":
                fn, attr = _ranged(1, 366, True), "byyearday"
            elif name == "BYMONTHDAY":
                fn, attr = _ranged(1, 31, True), "bymonthday"
            elif name == "BYSETPOS":
                fn, attr = _ranged(1, 366, True), "bysetpos"
            else:
                fn, attr = _byday_item, "byday"
            lst, badi = _list(value, fn)
            if lst is None:
                raise RuleError("bad_value", name=name, value=badi)
            setattr(rule, attr, lst)
    if not have_freq:
        raise RuleError("missing_freq")
    if rule.count is not None and rule.until is not None:
        raise RuleError("count_and_until")
    if rule.freq != "YEARLY":
        for n in rule.names:
            if n in ("BYWEEKNO", "BYYEARDAY"):
                raise RuleError("part_not_allowed", name=n)
    if rule.byday is not None and (rule.freq in ("DAILY", "WEEKLY") or rule.byweekno is not None):
        for item in seen["BYDAY"].split(","):
            if len(item) > 2:
                raise RuleError("ordinal_not_allowed", value=item)
    return rule


def _before_year(y: int) -> int:
    y1 = y - 1
    return y1 * 365 + y1 // 4 - y1 // 100 + y1 // 400


def _leap(y: int) -> bool:
    return y % 4 == 0 and (y % 100 != 0 or y % 400 == 0)


def _dim(y: int, m: int) -> int:
    if m == 2:
        return 29 if _leap(y) else 28
    return 30 if m in (4, 6, 9, 11) else 31


def _wd_of(o: int) -> int:
    return (o + 6) % 7


def _week1(y: int, wkst: int) -> int:
    j4 = _before_year(y) + 4
    return j4 - (_wd_of(j4) - wkst) % 7


def _weekinfo(o: int, wkst: int):
    y = date.fromordinal(o).year
    if o < _week1(y, wkst):
        y -= 1
    elif o >= _week1(y + 1, wkst):
        y += 1
    w1 = _week1(y, wkst)
    return (o - w1) // 7 + 1, (_week1(y + 1, wkst) - w1) // 7


def _rule_dates(rule: Rule, start: date):
    so = start.toordinal()
    freq = rule.freq
    bymonth = set(rule.bymonth) if rule.bymonth is not None else None
    byweekno = rule.byweekno
    byyearday = rule.byyearday
    bymonthday = rule.bymonthday
    byday = rule.byday
    if byday is None and bymonthday is None and byyearday is None and byweekno is None:
        if freq == "WEEKLY":
            byday = [(None, start.weekday())]
        elif freq == "MONTHLY":
            bymonthday = [start.day]
        elif freq == "YEARLY":
            bymonthday = [start.day]
            if bymonth is None:
                bymonth = {start.month}
    month_scope = freq == "MONTHLY" or (freq == "YEARLY" and rule.bymonth is not None)
    wkst = rule.wkst
    wcache: dict[int, tuple] = {}

    def passes(o: int) -> bool:
        d = date.fromordinal(o)
        y, m, dd = d.year, d.month, d.day
        if bymonth is not None and m not in bymonth:
            return False
        diy = 366 if _leap(y) else 365
        doy = o - _before_year(y)
        if byyearday is not None:
            if not any((doy == n) if n > 0 else (doy == diy + 1 + n) for n in byyearday):
                return False
        if byweekno is not None:
            ws = o - (_wd_of(o) - wkst) % 7
            info = wcache.get(ws)
            if info is None:
                info = _weekinfo(o, wkst)
                wcache[ws] = info
            wk, weeks = info
            if not any((wk == n) if n > 0 else (wk == weeks + 1 + n) for n in byweekno):
                return False
        dim = _dim(y, m)
        if bymonthday is not None:
            if not any((dd == n) if n > 0 else (dd == dim + 1 + n) for n in bymonthday):
                return False
        if byday is not None:
            wd = _wd_of(o)
            ok = False
            for n, w in byday:
                if w != wd:
                    continue
                if n is None:
                    ok = True
                    break
                if month_scope:
                    pos, rev = (dd - 1) // 7 + 1, (dim - dd) // 7 + 1
                else:
                    pos, rev = (doy - 1) // 7 + 1, (diy - doy) // 7 + 1
                if (n > 0 and pos == n) or (n < 0 and rev == -n):
                    ok = True
                    break
            if not ok:
                return False
        return True

    week0 = so - (_wd_of(so) - wkst) % 7
    until = rule.until
    produced = 0
    empty = 0
    k = 0
    while True:
        step = k * rule.interval
        if freq == "DAILY":
            begin = end = so + step
        elif freq == "WEEKLY":
            begin = week0 + 7 * step
            end = begin + 6
        elif freq == "MONTHLY":
            mi = start.month - 1 + step
            y, m = start.year + mi // 12, mi % 12 + 1
            if y > 9999:
                return
            begin = date(y, m, 1).toordinal()
            end = begin + _dim(y, m) - 1
        else:
            y = start.year + step
            if y > 9999:
                return
            begin = date(y, 1, 1).toordinal()
            end = date(y, 12, 31).toordinal()
        if begin > _MAXORD or (until is not None and begin > until):
            return
        cands = [o for o in range(max(begin, 1), min(end, _MAXORD) + 1) if passes(o)]
        if rule.bysetpos is not None:
            chosen = set()
            n_c = len(cands)
            for p in rule.bysetpos:
                idx = p - 1 if p > 0 else n_c + p
                if 0 <= idx < n_c:
                    chosen.add(cands[idx])
            cands = sorted(chosen)
        dates = [o for o in cands if o >= so and (until is None or o <= until)]
        if dates:
            empty = 0
            for o in dates:
                yield o
                produced += 1
                if rule.count is not None and produced >= rule.count:
                    return
        else:
            empty += 1
            if empty >= 1000:
                return
        k += 1


def _sequence(rule: Rule, start: date):
    so = start.toordinal()
    rd = _rule_dates(rule, start)
    extra = sorted(x for x in set(rule.rdate) if x >= so)
    ex = rule.exdate
    i = 0
    nxt = next(rd, None)
    while nxt is not None or i < len(extra):
        if i < len(extra) and (nxt is None or extra[i] <= nxt):
            v = extra[i]
            i += 1
            if nxt is not None and nxt == v:
                nxt = next(rd, None)
        else:
            v = nxt
            nxt = next(rd, None)
        if v in ex:
            continue
        yield v


def occurrences(rule: Rule, start: date, limit: int) -> list[date]:
    """The first `limit` occurrences of `rule` from `start`, fewer if there are fewer."""
    out: list[date] = []
    if limit <= 0:
        return out
    for o in _sequence(rule, start):
        out.append(date.fromordinal(o))
        if len(out) >= limit:
            break
    return out


def between(rule: Rule, start: date, first: date, last: date) -> list[date]:
    """The occurrences of `rule` from `start` that fall from `first` to `last`, both included."""
    out: list[date] = []
    if first > last:
        return out
    fo, lo = first.toordinal(), last.toordinal()
    for o in _sequence(rule, start):
        if o > lo:
            break
        if o >= fo:
            out.append(date.fromordinal(o))
    return out
```
