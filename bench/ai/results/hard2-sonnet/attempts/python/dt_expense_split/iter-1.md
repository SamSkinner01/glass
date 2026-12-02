```python path=money.py
_DECIMALS = {"USD": 2, "EUR": 2, "GBP": 2, "CHF": 2, "JPY": 0, "KWD": 3}
_DIGITS = "0123456789"


class AmountError(Exception):
    """Why an amount couldn't be parsed.

    kind is "malformed", "grouping", "leading_zero", "too_many_decimals" or "too_large";
    allowed is the number of decimals the currency allows, set only for "too_many_decimals".
    """

    def __init__(self, kind: str, allowed: int | None = None):
        super().__init__(kind, allowed)
        self.kind = kind
        self.allowed = allowed


def decimals_of(code: str) -> int | None:
    """The number of decimals of the currency `code`, or None if the code isn't known."""
    return _DECIMALS.get(code)


def _digits(s: str) -> bool:
    return all(c in _DIGITS for c in s)


def parse_amount(text: str, decimals: int) -> int:
    """Parses an amount with at most `decimals` decimals into minor units; raises AmountError."""
    negative = text[:1] == "-"
    body = text[1:] if text[:1] in ("+", "-") else text
    if body == "" or any(c not in _DIGITS and c not in ",." for c in body) or body.count(".") > 1:
        raise AmountError("malformed")
    if "." in body:
        int_part, frac = body.split(".")
        if frac == "" or "," in frac:
            raise AmountError("malformed")
    else:
        int_part, frac = body, ""
    if int_part == "":
        raise AmountError("malformed")
    if "," in int_part:
        groups = int_part.split(",")
        if not (1 <= len(groups[0]) <= 3) or any(len(g) != 3 for g in groups[1:]):
            raise AmountError("grouping")
    digits = int_part.replace(",", "")
    if len(digits) > 1 and digits[0] == "0":
        raise AmountError("leading_zero")
    if len(frac) > decimals:
        raise AmountError("too_many_decimals", allowed=decimals)
    if len(digits) > 9:
        raise AmountError("too_large")
    value = int(digits) * 10 ** decimals
    if decimals > 0:
        value += int(frac.ljust(decimals, "0"))
    return -value if negative else value


def format_amount(minor: int, decimals: int) -> str:
    """Formats minor units with thousands separators and exactly `decimals` decimals."""
    sign = "-" if minor < 0 else ""
    mag = abs(minor)
    if decimals > 0:
        whole, frac = divmod(mag, 10 ** decimals)
        return f"{sign}{whole:,}.{frac:0{decimals}d}"
    return f"{sign}{mag:,}"


def parse_rate(text: str) -> int | None:
    """Parses an exchange rate such as "1.0843" into millionths; None if it isn't valid."""
    if text.count(".") > 1:
        return None
    if "." in text:
        ip, fp = text.split(".")
        if not (1 <= len(fp) <= 6) or not _digits(fp):
            return None
    else:
        ip, fp = text, ""
    if not (1 <= len(ip) <= 4) or not _digits(ip):
        return None
    value = int(ip) * 1000000 + int(fp.ljust(6, "0"))
    if value == 0:
        return None
    return value


def convert(minor: int, from_decimals: int, to_decimals: int, rate: int) -> int:
    """Converts `minor` units at `rate` millionths into target minor units, rounding half to even."""
    num = abs(minor) * rate * 10 ** to_decimals
    den = 10 ** (from_decimals + 6)
    q, r = divmod(num, den)
    if 2 * r > den or (2 * r == den and q % 2 == 1):
        q += 1
    return -q if minor < 0 else q
```

```python path=split.py
from dataclasses import dataclass

from money import AmountError, convert, decimals_of, format_amount, parse_amount, parse_rate

_DIGITS = "0123456789"


@dataclass(frozen=True)
class Expense:
    """One expense line of the ledger, converted and shared."""
    line: int
    date: str
    payer: str
    amount: int
    currency: str
    converted: int
    shares: list[tuple[str, int]]
    description: str


@dataclass(frozen=True)
class Ledger:
    """A whole ledger after parsing."""
    members: list[str]
    settlement: str
    expenses: list[Expense]


@dataclass(frozen=True)
class Transfer:
    """One payment of the settlement: `debtor` pays `creditor` `amount` settlement minor units."""
    debtor: str
    creditor: str
    amount: int


class LedgerError(Exception):
    """Why a ledger was rejected: line is 1-based, or 0 for a problem that isn't on a line."""

    def __init__(self, line: int, message: str):
        super().__init__(line, message)
        self.line = line
        self.message = message


def split_amount(amount: int, weights: list[tuple[str, int]]) -> list[tuple[str, int]]:
    """Splits `amount` among the named weights by the largest-remainder method."""
    sign = -1 if amount < 0 else 1
    a = abs(amount)
    total = sum(w for _, w in weights)
    base = [a * w // total for _, w in weights]
    rem = [a * w % total for _, w in weights]
    left = a - sum(base)
    order = sorted(range(len(weights)), key=lambda i: (-rem[i], weights[i][0]))
    for i in order[:left]:
        base[i] += 1
    return [(weights[i][0], sign * base[i]) for i in range(len(weights))]


def _valid_date(s: str) -> bool:
    if len(s) != 10 or s[4] != "-" or s[7] != "-":
        return False
    if not all(c in _DIGITS for c in s[:4] + s[5:7] + s[8:]):
        return False
    y, m, d = int(s[:4]), int(s[5:7]), int(s[8:])
    if y < 1 or m < 1 or m > 12 or d < 1:
        return False
    if m == 2:
        dim = 29 if (y % 4 == 0 and (y % 100 != 0 or y % 400 == 0)) else 28
    elif m in (4, 6, 9, 11):
        dim = 30
    else:
        dim = 31
    return d <= dim


def _valid_name(n: str) -> bool:
    if not 1 <= len(n) <= 10 or not ("a" <= n[0] <= "z"):
        return False
    return all(("a" <= c <= "z") or c in _DIGITS for c in n)


def _all_digits(s: str, lo: int, hi: int) -> bool:
    return lo <= len(s) <= hi and all(c in _DIGITS for c in s)


_REASONS = {
    "malformed": "not a number",
    "grouping": "misplaced thousands separator",
    "leading_zero": "leading zero",
    "too_large": "more than 9 digits before the decimal point",
}


def parse_ledger(text: str, rates: dict[str, str], settlement: str) -> Ledger:
    """Reads, converts and shares every expense of the ledger; raises LedgerError."""
    sdec = decimals_of(settlement)
    if sdec is None:
        raise LedgerError(0, f'unknown currency "{settlement}"')
    cur_rates: dict[str, int] = {}
    for code, rtext in rates.items():
        if decimals_of(code) is None:
            raise LedgerError(0, f'unknown currency "{code}"')
        r = parse_rate(rtext)
        if r is None:
            raise LedgerError(0, f'invalid rate "{rtext}" for {code}')
        if code != settlement:
            cur_rates[code] = r

    all_members: list[str] = []
    current: list[str] = []
    have_members = False
    expenses: list[Expense] = []
    prev_date: str | None = None

    def member_check(ln: int, name: str) -> None:
        if name not in all_members:
            raise LedgerError(ln, f'unknown member "{name}"')
        if name not in current:
            raise LedgerError(ln, f'member "{name}" has left')

    for ln, raw in enumerate(text.split("\n"), 1):
        line = raw.strip()
        if line == "" or line.startswith("#"):
            continue
        words = line.split()
        if not have_members:
            if words[0] != "members":
                raise LedgerError(ln, "expected a members line")
            if len(words) == 1:
                raise LedgerError(ln, "no members")
            for n in words[1:]:
                if not _valid_name(n):
                    raise LedgerError(ln, f'invalid name "{n}"')
                if n in all_members:
                    raise LedgerError(ln, f'duplicate member "{n}"')
                all_members.append(n)
            current = list(all_members)
            have_members = True
            continue
        first = words[0]
        if first == "join":
            if len(words) != 2:
                raise LedgerError(ln, f'invalid join line "{line}"')
            n = words[1]
            if not _valid_name(n):
                raise LedgerError(ln, f'invalid name "{n}"')
            if n in current:
                raise LedgerError(ln, f'duplicate member "{n}"')
            current.append(n)
            if n not in all_members:
                all_members.append(n)
            continue
        if first == "leave":
            if len(words) != 2:
                raise LedgerError(ln, f'invalid leave line "{line}"')
            n = words[1]
            member_check(ln, n)
            if len(current) == 1:
                raise LedgerError(ln, "no members")
            current.remove(n)
            continue
        if first == "rate":
            if len(words) != 3:
                raise LedgerError(ln, f'invalid rate line "{line}"')
            code, rtext = words[1], words[2]
            if decimals_of(code) is None:
                raise LedgerError(ln, f'unknown currency "{code}"')
            r = parse_rate(rtext)
            if r is None:
                raise LedgerError(ln, f'invalid rate "{rtext}" for {code}')
            if code != settlement:
                cur_rates[code] = r
            continue

        # expense line
        parts = line.split("|", 4)
        if len(parts) < 5:
            raise LedgerError(ln, f"expected 5 fields, found {len(parts)}")
        date, payer, amount_field, sharing, description = [p.strip() for p in parts]
        if not _valid_date(date):
            raise LedgerError(ln, f'invalid date "{date}"')
        if prev_date is not None and date < prev_date:
            raise LedgerError(ln, f"date {date} is before {prev_date}")
        member_check(ln, payer)
        aw = amount_field.split()
        if len(aw) != 2:
            raise LedgerError(ln, f'invalid amount field "{amount_field}"')
        code = aw[1]
        dec = decimals_of(code)
        if dec is None:
            raise LedgerError(ln, f'unknown currency "{code}"')
        try:
            amount = parse_amount(aw[0], dec)
        except AmountError as e:
            if e.kind == "too_many_decimals":
                reason = f"at most {e.allowed} decimals"
            else:
                reason = _REASONS[e.kind]
            raise LedgerError(ln, f'invalid amount "{aw[0]}": {reason}')
        if amount == 0:
            raise LedgerError(ln, "amount must not be zero")
        if code != settlement and code not in cur_rates:
            raise LedgerError(ln, f"no rate for {code}")

        sw = sharing.split()
        mode = sw[0] if sw else ""
        if mode not in ("equal", "weights", "percent", "exact"):
            raise LedgerError(ln, f'unknown split mode "{mode}"')
        items = sw[1:]
        weights: list[tuple[str, int]] = []
        exact_sum = 0
        if mode == "equal":
            if not items:
                weights = [(n, 1) for n in all_members if n in current]
            for item in items:
                member_check(ln, item)
                if any(item == n for n, _ in weights):
                    raise LedgerError(ln, f'duplicate participant "{item}"')
                weights.append((item, 1))
        else:
            if not items:
                raise LedgerError(ln, "no participants")
            for item in items:
                if ":" not in item:
                    raise LedgerError(ln, f'invalid share "{item}"')
                name, value = item.split(":", 1)
                member_check(ln, name)
                if any(name == n for n, _ in weights):
                    raise LedgerError(ln, f'duplicate participant "{name}"')
                w = 0
                if mode == "weights":
                    if _all_digits(value, 1, 6):
                        w = int(value)
                elif mode == "percent":
                    if "." in value:
                        ip, fp = value.split(".", 1)
                    else:
                        ip, fp = value, None
                    if _all_digits(ip, 1, 3) and (fp is None or _all_digits(fp, 1, 2)):
                        w = int(ip) * 100 + (int(fp.ljust(2, "0")) if fp is not None else 0)
                        if w > 10000:
                            w = 0
                else:
                    try:
                        v = parse_amount(value, dec)
                    except AmountError:
                        v = 0
                    if v != 0 and (v < 0) == (amount < 0):
                        w = abs(v)
                        exact_sum += v
                if w <= 0:
                    raise LedgerError(ln, f'invalid share "{item}"')
                weights.append((name, w))
            if mode == "percent":
                total = sum(w for _, w in weights)
                if total != 10000:
                    raise LedgerError(ln, f"percentages add up to {format_amount(total, 2)}, not 100")
            elif mode == "exact":
                if exact_sum != amount:
                    raise LedgerError(
                        ln,
                        f"exact shares add up to {format_amount(exact_sum, dec)} {code}, "
                        f"not {format_amount(amount, dec)} {code}")
        if code == settlement:
            converted = amount
        else:
            converted = convert(amount, dec, sdec, cur_rates[code])
        shares = split_amount(converted, weights)
        expenses.append(Expense(line=ln, date=date, payer=payer, amount=amount, currency=code,
                                converted=converted, shares=shares, description=description))
        prev_date = date

    if not have_members:
        raise LedgerError(0, "missing members line")
    return Ledger(members=list(all_members), settlement=settlement, expenses=expenses)


def _paid_and_share(ledger: Ledger) -> tuple[dict[str, int], dict[str, int]]:
    paid = {m: 0 for m in ledger.members}
    share = {m: 0 for m in ledger.members}
    for e in ledger.expenses:
        paid[e.payer] += e.converted
        for name, s in e.shares:
            share[name] += s
    return paid, share


def balances(ledger: Ledger) -> list[tuple[str, int]]:
    """Each member's balance in settlement minor units, in the order of members."""
    paid, share = _paid_and_share(ledger)
    return [(m, paid[m] - share[m]) for m in ledger.members]


def settle(balances: list[tuple[str, int]]) -> list[Transfer]:
    """The transfers that bring every balance to zero: exact matches first, then the greedy rule."""
    bal = dict(balances)
    out: list[Transfer] = []
    while True:
        debtors = {n: -b for n, b in bal.items() if b < 0}
        if not debtors:
            break
        creditors = {n: b for n, b in bal.items() if b > 0}
        amounts = set(creditors.values())
        matching = [n for n, owed in debtors.items() if owed in amounts]
        if matching:
            debtor = min(matching, key=lambda n: (-debtors[n], n))
            owed = debtors[debtor]
            creditor = min(n for n, c in creditors.items() if c == owed)
        else:
            debtor = min(debtors, key=lambda n: (-debtors[n], n))
            creditor = min(creditors, key=lambda n: (-creditors[n], n))
        amt = min(debtors[debtor], creditors[creditor])
        out.append(Transfer(debtor=debtor, creditor=creditor, amount=amt))
        bal[debtor] += amt
        bal[creditor] -= amt
    return out


def report(text: str, rates: dict[str, str], settlement: str) -> str:
    """The expenses, balances and transfers of the ledger as text; raises LedgerError."""
    ledger = parse_ledger(text, rates, settlement)
    sdec = decimals_of(settlement)
    fmt = lambda v: format_amount(v, sdec)
    lines = [f"Expenses in {settlement}"]
    total = 0
    for e in ledger.expenses:
        dec = decimals_of(e.currency)
        amt = f"{format_amount(e.amount, dec)} {e.currency}"
        desc = e.description
        if len(desc) > 24:
            desc = desc[:21] + "..."
        lines.append(f"{e.date}  {e.payer:<10}  {amt:>16}  {fmt(e.converted):>12}  {desc}".rstrip(" "))
        total += e.converted
    lines.append(f"{'Total':<42}{fmt(total):>12}")
    lines.append("")
    lines.append(f"Balances in {settlement}")
    lines.append(f"{'member':<10}{'paid':>12}{'share':>12}{'balance':>12}")
    paid, share = _paid_and_share(ledger)
    for m in ledger.members:
        b = paid[m] - share[m]
        bs = ("+" if b > 0 else "") + fmt(b)
        lines.append(f"{m:<10}{fmt(paid[m]):>12}{fmt(share[m]):>12}{bs:>12}")
    lines.append("")
    lines.append(f"Transfers in {settlement}")
    transfers = settle(balances(ledger))
    if not transfers:
        lines.append("nothing to settle")
    for t in transfers:
        lines.append(f"{t.debtor} pays {t.creditor} {fmt(t.amount)}")
    return "\n".join(lines) + "\n"
```
