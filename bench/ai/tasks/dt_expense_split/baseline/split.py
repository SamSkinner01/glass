"""A group's shared expenses: read the ledger, share each expense, settle the debts."""

from dataclasses import dataclass

from money import AmountError, convert, decimals_of, format_amount, parse_amount, parse_rate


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


REASONS = {
    "malformed": "not a number",
    "grouping": "misplaced thousands separator",
    "leading_zero": "leading zero",
    "too_large": "more than 9 digits before the decimal point",
}

MODES = ("equal", "weights", "percent", "exact")


def split_amount(amount: int, weights: list[tuple[str, int]]) -> list[tuple[str, int]]:
    """Splits `amount` among the named weights by the largest-remainder method."""
    if amount < 0:
        return [(name, -share) for name, share in split_amount(-amount, weights)]
    total = sum(w for _, w in weights)
    shares = [amount * w // total for _, w in weights]
    remainders = [amount * w % total for _, w in weights]
    left = amount - sum(shares)
    order = sorted(range(len(weights)), key=lambda i: (-remainders[i], weights[i][0]))
    for i in order[:left]:
        shares[i] += 1
    return [(name, share) for (name, _), share in zip(weights, shares)]


def _ascii_digits(text):
    return text != "" and all("0" <= c <= "9" for c in text)


def _valid_name(name):
    return (
        1 <= len(name) <= 10
        and "a" <= name[0] <= "z"
        and all("a" <= c <= "z" or "0" <= c <= "9" for c in name)
    )


def _days_in_month(year, month):
    if month == 2:
        leap = year % 4 == 0 and (year % 100 != 0 or year % 400 == 0)
        return 29 if leap else 28
    return 30 if month in (4, 6, 9, 11) else 31


def _valid_date(text):
    if len(text) != 10 or text[4] != "-" or text[7] != "-":
        return False
    y, m, d = text[0:4], text[5:7], text[8:10]
    if not (_ascii_digits(y) and _ascii_digits(m) and _ascii_digits(d)):
        return False
    year, month, day = int(y), int(m), int(d)
    return year >= 1 and 1 <= month <= 12 and 1 <= day <= _days_in_month(year, month)


def _weight(value):
    if len(value) > 6 or not _ascii_digits(value) or int(value) == 0:
        return None
    return int(value)


def _percent(value):
    whole, dot, fraction = value.partition(".")
    if not (1 <= len(whole) <= 3 and _ascii_digits(whole)):
        return None
    if dot and not (1 <= len(fraction) <= 2 and _ascii_digits(fraction)):
        return None
    points = int(whole) * 100 + (int(fraction.ljust(2, "0")) if fraction else 0)
    return points if 0 < points <= 10000 else None


def _exact(value, amount, decimals):
    try:
        part = parse_amount(value, decimals)
    except AmountError:
        return None
    if part == 0 or (part < 0) != (amount < 0):
        return None
    return abs(part)


def _members(line, number):
    words = line.split()
    if words[0] != "members":
        raise LedgerError(number, "expected a members line")
    if len(words) == 1:
        raise LedgerError(number, "no members")
    members = []
    for name in words[1:]:
        if not _valid_name(name):
            raise LedgerError(number, f'invalid name "{name}"')
        if name in members:
            raise LedgerError(number, f'duplicate member "{name}"')
        members.append(name)
    return members


def _check_member(name, everyone, current, number):
    if name in current:
        return
    if name in everyone:
        raise LedgerError(number, f'member "{name}" has left')
    raise LedgerError(number, f'unknown member "{name}"')


def _participants(field, number, everyone, current, amount, code):
    """The participants of an expense and their weights, in the order the field lists them."""
    words = field.split()
    mode = words[0] if words else ""
    if mode not in MODES:
        raise LedgerError(number, f'unknown split mode "{mode}"')
    items = words[1:]
    if mode == "equal":
        names = items or list(current)
        seen = []
        for name in names:
            _check_member(name, everyone, current, number)
            if name in seen:
                raise LedgerError(number, f'duplicate participant "{name}"')
            seen.append(name)
        return seen, [1] * len(seen)
    if not items:
        raise LedgerError(number, "no participants")
    decimals = decimals_of(code)
    names, weights = [], []
    for item in items:
        name, colon, value = item.partition(":")
        if not colon:
            raise LedgerError(number, f'invalid share "{item}"')
        _check_member(name, everyone, current, number)
        if name in names:
            raise LedgerError(number, f'duplicate participant "{name}"')
        if mode == "weights":
            weight = _weight(value)
        elif mode == "percent":
            weight = _percent(value)
        else:
            weight = _exact(value, amount, decimals)
        if weight is None:
            raise LedgerError(number, f'invalid share "{item}"')
        names.append(name)
        weights.append(weight)
    total = sum(weights)
    if mode == "percent" and total != 10000:
        raise LedgerError(number, f"percentages add up to {format_amount(total, 2)}, not 100")
    if mode == "exact" and total != abs(amount):
        signed = total if amount > 0 else -total
        raise LedgerError(
            number,
            f"exact shares add up to {format_amount(signed, decimals)} {code}, "
            f"not {format_amount(amount, decimals)} {code}",
        )
    return names, weights


def _rate_line(line, number, rates):
    words = line.split()
    if len(words) != 3:
        raise LedgerError(number, f'invalid rate line "{line}"')
    _, code, text = words
    if decimals_of(code) is None:
        raise LedgerError(number, f'unknown currency "{code}"')
    rate = parse_rate(text)
    if rate is None:
        raise LedgerError(number, f'invalid rate "{text}" for {code}')
    rates[code] = rate


def _membership(line, number, everyone, current):
    """The name of a `join NAME` or `leave NAME` line, and whether the member joins."""
    words = line.split()
    if len(words) != 2:
        raise LedgerError(number, f'invalid {words[0]} line "{line}"')
    name = words[1]
    if words[0] == "leave":
        _check_member(name, everyone, current, number)
        if len(current) == 1:
            raise LedgerError(number, "no members")
        return name, False
    if not _valid_name(name):
        raise LedgerError(number, f'invalid name "{name}"')
    if name in current:
        raise LedgerError(number, f'duplicate member "{name}"')
    return name, True


def _expense(line, number, members, current, settlement, rates, previous):
    fields = line.split("|", 4)
    if len(fields) < 5:
        raise LedgerError(number, f"expected 5 fields, found {len(fields)}")
    date, payer, amount_field, sharing, description = (f.strip() for f in fields)
    if not _valid_date(date):
        raise LedgerError(number, f'invalid date "{date}"')
    if previous is not None and date < previous:
        raise LedgerError(number, f"date {date} is before {previous}")
    _check_member(payer, members, current, number)
    words = amount_field.split()
    if len(words) != 2:
        raise LedgerError(number, f'invalid amount field "{amount_field}"')
    text, code = words
    decimals = decimals_of(code)
    if decimals is None:
        raise LedgerError(number, f'unknown currency "{code}"')
    try:
        amount = parse_amount(text, decimals)
    except AmountError as e:
        reason = f"at most {e.allowed} decimals" if e.kind == "too_many_decimals" else REASONS[e.kind]
        raise LedgerError(number, f'invalid amount "{text}": {reason}') from None
    if amount == 0:
        raise LedgerError(number, "amount must not be zero")
    if code == settlement:
        converted = amount
    elif code in rates:
        converted = convert(amount, decimals, decimals_of(settlement), rates[code])
    else:
        raise LedgerError(number, f"no rate for {code}")
    names, weights = _participants(sharing, number, members, current, amount, code)
    shares = split_amount(converted, list(zip(names, weights)))
    return Expense(number, date, payer, amount, code, converted, shares, description)


def parse_ledger(text: str, rates: dict[str, str], settlement: str) -> Ledger:
    """Reads, converts and shares every expense of the ledger; raises LedgerError."""
    if decimals_of(settlement) is None:
        raise LedgerError(0, f'unknown currency "{settlement}"')
    parsed = {}
    for code, rate_text in rates.items():
        if decimals_of(code) is None:
            raise LedgerError(0, f'unknown currency "{code}"')
        rate = parse_rate(rate_text)
        if rate is None:
            raise LedgerError(0, f'invalid rate "{rate_text}" for {code}')
        parsed[code] = rate
    members = None
    current = []
    expenses = []
    previous = None
    for number, raw in enumerate(text.split("\n"), start=1):
        line = raw.strip()
        if line == "" or line.startswith("#"):
            continue
        if members is None:
            members = _members(line, number)
            current = list(members)
            continue
        first = line.split()[0]
        if first in ("join", "leave"):
            name, joins = _membership(line, number, members, current)
            if joins and name not in members:
                members.append(name)
            current = [m for m in members if (joins if m == name else m in current)]
            continue
        if first == "rate":
            _rate_line(line, number, parsed)
            continue
        expense = _expense(line, number, members, current, settlement, parsed, previous)
        previous = expense.date
        expenses.append(expense)
    if members is None:
        raise LedgerError(0, "missing members line")
    return Ledger(members, settlement, expenses)


def _totals(ledger):
    paid = {m: 0 for m in ledger.members}
    owed = {m: 0 for m in ledger.members}
    for e in ledger.expenses:
        paid[e.payer] += e.converted
        for name, share in e.shares:
            owed[name] += share
    return paid, owed


def balances(ledger: Ledger) -> list[tuple[str, int]]:
    """Each member's balance in settlement minor units, in the order of members."""
    paid, owed = _totals(ledger)
    return [(m, paid[m] - owed[m]) for m in ledger.members]


def settle(balances: list[tuple[str, int]]) -> list[Transfer]:
    """The transfers that bring every balance to zero: exact matches first, then the greedy rule."""
    left = dict(balances)
    transfers = []
    while True:
        debtors = [(b, name) for name, b in left.items() if b < 0]
        creditors = [(-b, name) for name, b in left.items() if b > 0]
        if not debtors or not creditors:
            return transfers
        owed = {c for c, _ in creditors}
        matched = [d for d in debtors if d[0] in owed]
        if matched:
            debt, debtor = min(matched)
            creditor = min(name for c, name in creditors if c == debt)
        else:
            debt, debtor = min(debtors)
            creditor = min(creditors)[1]
        amount = min(-debt, left[creditor])
        left[debtor] += amount
        left[creditor] -= amount
        transfers.append(Transfer(debtor, creditor, amount))


def _shorten(text):
    return text if len(text) <= 24 else text[:21] + "..."


def _signed(minor, decimals):
    text = format_amount(minor, decimals)
    return "+" + text if minor > 0 else text


def report(text: str, rates: dict[str, str], settlement: str) -> str:
    """The expenses, balances and transfers of the ledger as text; raises LedgerError."""
    ledger = parse_ledger(text, rates, settlement)
    d = decimals_of(settlement)
    lines = [f"Expenses in {settlement}"]
    for e in ledger.expenses:
        original = f"{format_amount(e.amount, decimals_of(e.currency))} {e.currency}"
        row = (
            f"{e.date}  {e.payer.ljust(10)}  {original.rjust(16)}  "
            f"{format_amount(e.converted, d).rjust(12)}  {_shorten(e.description)}"
        )
        lines.append(row.rstrip())
    total = sum(e.converted for e in ledger.expenses)
    lines.append("Total".ljust(42) + format_amount(total, d).rjust(12))
    lines.append("")
    lines.append(f"Balances in {settlement}")
    lines.append("member".ljust(10) + "paid".rjust(12) + "share".rjust(12) + "balance".rjust(12))
    paid, owed = _totals(ledger)
    for m in ledger.members:
        lines.append(
            m.ljust(10)
            + format_amount(paid[m], d).rjust(12)
            + format_amount(owed[m], d).rjust(12)
            + _signed(paid[m] - owed[m], d).rjust(12)
        )
    lines.append("")
    lines.append(f"Transfers in {settlement}")
    transfers = settle(balances(ledger))
    for t in transfers:
        lines.append(f"{t.debtor} pays {t.creditor} {format_amount(t.amount, d)}")
    if not transfers:
        lines.append("nothing to settle")
    return "\n".join(lines) + "\n"
