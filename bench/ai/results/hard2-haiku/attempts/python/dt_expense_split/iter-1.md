```python path=money.py
CURRENCIES = {"USD": 2, "EUR": 2, "GBP": 2, "CHF": 2, "JPY": 0, "KWD": 3}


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
    return CURRENCIES.get(code)


def _digits(text: str) -> bool:
    return bool(text) and all("0" <= c <= "9" for c in text)


def parse_amount(text: str, decimals: int) -> int:
    """Parses an amount with at most `decimals` decimals into minor units; raises AmountError."""
    negative = text.startswith("-")
    body = text[1:] if text[:1] in ("+", "-") else text
    if not body or any(c not in "0123456789,." for c in body):
        raise AmountError("malformed")
    if body.count(".") > 1:
        raise AmountError("malformed")
    whole, dot, fraction = body.partition(".")
    if not whole:
        raise AmountError("malformed")
    if dot and (not fraction or "," in fraction):
        raise AmountError("malformed")
    if "," in whole:
        groups = whole.split(",")
        if not (1 <= len(groups[0]) <= 3 and all(len(g) == 3 for g in groups[1:])):
            raise AmountError("grouping")
    digits = whole.replace(",", "")
    if len(digits) > 1 and digits[0] == "0":
        raise AmountError("leading_zero")
    if len(fraction) > decimals:
        raise AmountError("too_many_decimals", allowed=decimals)
    if len(digits) > 9:
        raise AmountError("too_large")
    fraction_value = int(fraction.ljust(decimals, "0")) if decimals else 0
    minor = int(digits) * 10 ** decimals + fraction_value
    return -minor if negative else minor


def format_amount(minor: int, decimals: int) -> str:
    """Formats minor units with thousands separators and exactly `decimals` decimals."""
    sign = "-" if minor < 0 else ""
    n = abs(minor)
    whole = n // 10 ** decimals
    text = f"{sign}{whole:,}"
    if decimals > 0:
        text += "." + str(n % 10 ** decimals).zfill(decimals)
    return text


def parse_rate(text: str) -> int | None:
    """Parses an exchange rate such as "1.0843" into millionths; None if it isn't valid."""
    whole, dot, fraction = text.partition(".")
    if not (1 <= len(whole) <= 4) or not _digits(whole):
        return None
    if dot and not (1 <= len(fraction) <= 6 and _digits(fraction)):
        return None
    value = int(whole) * 1_000_000 + int(fraction.ljust(6, "0"))
    if value == 0:
        return None
    return value


def convert(minor: int, from_decimals: int, to_decimals: int, rate: int) -> int:
    """Converts `minor` units at `rate` millionths into target minor units, rounding half to even."""
    sign = -1 if minor < 0 else 1
    numerator = abs(minor) * rate * 10 ** to_decimals
    denominator = 10 ** (from_decimals + 6)
    q, r = divmod(numerator, denominator)
    twice = 2 * r
    if twice > denominator or (twice == denominator and q % 2 == 1):
        q += 1
    return sign * q
```


```python path=split.py
from dataclasses import dataclass

from money import AmountError, convert, decimals_of, format_amount, parse_amount, parse_rate

MODES = ("equal", "weights", "percent", "exact")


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
    negative = amount < 0
    magnitude = -amount if negative else amount
    total = sum(w for _, w in weights)
    shares = [magnitude * w // total for _, w in weights]
    left = magnitude - sum(shares)
    order = sorted(range(len(weights)),
                   key=lambda i: (-(magnitude * weights[i][1] % total), weights[i][0]))
    for i in order[:left]:
        shares[i] += 1
    if negative:
        shares = [-s for s in shares]
    return [(name, s) for (name, _), s in zip(weights, shares)]


def parse_ledger(text: str, rates: dict[str, str], settlement: str) -> Ledger:
    """Reads, converts and shares every expense of the ledger; raises LedgerError."""
    if decimals_of(settlement) is None:
        raise LedgerError(0, f'unknown currency "{settlement}"')
    current_rates: dict[str, int] = {}
    for code, value in rates.items():
        if decimals_of(code) is None:
            raise LedgerError(0, f'unknown currency "{code}"')
        rate = parse_rate(value)
        if rate is None:
            raise LedgerError(0, f'invalid rate "{value}" for {code}')
        current_rates[code] = rate
    parser = _Parser(current_rates, settlement)
    found = False
    for number, raw in enumerate(text.split("\n"), start=1):
        stripped = raw.strip()
        if not stripped or stripped.startswith("#"):
            continue
        if not found:
            found = True
            parser.members_line(number, stripped)
            continue
        word = stripped.split()[0]
        if word == "rate":
            parser.rate(number, stripped)
        elif word == "join":
            parser.join(number, stripped)
        elif word == "leave":
            parser.leave(number, stripped)
        else:
            parser.expense(number, stripped)
    if not found:
        raise LedgerError(0, "missing members line")
    return Ledger(members=list(parser.order), settlement=settlement, expenses=parser.expenses)


class _Parser:
    """The state of a ledger while its lines are read, in line order."""

    def __init__(self, rates: dict[str, int], settlement: str):
        self.rates = rates
        self.settlement = settlement
        self.settle_decimals = decimals_of(settlement)
        self.order: list[str] = []
        self.current: set[str] = set()
        self.expenses: list[Expense] = []
        self.last_date: str | None = None

    def members_line(self, line: int, text: str) -> None:
        words = text.split()
        if words[0] != "members":
            raise LedgerError(line, "expected a members line")
        names = words[1:]
        if not names:
            raise LedgerError(line, "no members")
        for name in names:
            if not _valid_name(name):
                raise LedgerError(line, f'invalid name "{name}"')
            if name in self.current:
                raise LedgerError(line, f'duplicate member "{name}"')
            self.current.add(name)
            self.order.append(name)

    def _check_member(self, line: int, name: str) -> None:
        if name in self.current:
            return
        if name in self.order:
            raise LedgerError(line, f'member "{name}" has left')
        raise LedgerError(line, f'unknown member "{name}"')

    def join(self, line: int, text: str) -> None:
        words = text.split()
        if len(words) != 2:
            raise LedgerError(line, f'invalid join line "{text}"')
        name = words[1]
        if not _valid_name(name):
            raise LedgerError(line, f'invalid name "{name}"')
        if name in self.current:
            raise LedgerError(line, f'duplicate member "{name}"')
        self.current.add(name)
        if name not in self.order:
            self.order.append(name)

    def leave(self, line: int, text: str) -> None:
        words = text.split()
        if len(words) != 2:
            raise LedgerError(line, f'invalid leave line "{text}"')
        name = words[1]
        self._check_member(line, name)
        if len(self.current) == 1:
            raise LedgerError(line, "no members")
        self.current.remove(name)

    def rate(self, line: int, text: str) -> None:
        words = text.split()
        if len(words) != 3:
            raise LedgerError(line, f'invalid rate line "{text}"')
        code = words[1]
        if decimals_of(code) is None:
            raise LedgerError(line, f'unknown currency "{code}"')
        value = parse_rate(words[2])
        if value is None:
            raise LedgerError(line, f'invalid rate "{words[2]}" for {code}')
        if code != self.settlement:
            self.rates[code] = value

    def expense(self, line: int, text: str) -> None:
        bars = text.count("|")
        if bars < 4:
            raise LedgerError(line, f"expected 5 fields, found {bars + 1}")
        date_text, payer, amount_field, sharing, description = [p.strip() for p in text.split("|", 4)]
        if not _valid_date(date_text):
            raise LedgerError(line, f'invalid date "{date_text}"')
        if self.last_date is not None and date_text < self.last_date:
            raise LedgerError(line, f"date {date_text} is before {self.last_date}")
        self._check_member(line, payer)
        words = amount_field.split()
        if len(words) != 2:
            raise LedgerError(line, f'invalid amount field "{amount_field}"')
        amount_text, code = words
        decimals = decimals_of(code)
        if decimals is None:
            raise LedgerError(line, f'unknown currency "{code}"')
        try:
            amount = parse_amount(amount_text, decimals)
        except AmountError as error:
            raise LedgerError(line, f'invalid amount "{amount_text}": {_amount_reason(error)}') from None
        if amount == 0:
            raise LedgerError(line, "amount must not be zero")
        if code != self.settlement and code not in self.rates:
            raise LedgerError(line, f"no rate for {code}")
        weights = self._sharing(line, sharing, amount, code, decimals)
        if code == self.settlement:
            converted = amount
        else:
            converted = convert(amount, decimals, self.settle_decimals, self.rates[code])
        self.expenses.append(Expense(line=line, date=date_text, payer=payer, amount=amount,
                                     currency=code, converted=converted,
                                     shares=split_amount(converted, weights),
                                     description=description))
        self.last_date = date_text

    def _sharing(self, line: int, field: str, amount: int, code: str, decimals: int) -> list[tuple[str, int]]:
        words = field.split()
        mode = words[0] if words else ""
        if mode not in MODES:
            raise LedgerError(line, f'unknown split mode "{mode}"')
        items = words[1:]
        if mode == "equal" and not items:
            return [(m, 1) for m in self.order if m in self.current]
        if not items:
            raise LedgerError(line, "no participants")
        result: list[tuple[str, int]] = []
        seen: set[str] = set()
        signed_total = 0
        for item in items:
            if mode == "equal":
                name, value = item, ""
            else:
                if ":" not in item:
                    raise LedgerError(line, f'invalid share "{item}"')
                name, _, value = item.partition(":")
            self._check_member(line, name)
            if name in seen:
                raise LedgerError(line, f'duplicate participant "{name}"')
            seen.add(name)
            if mode == "equal":
                weight = 1
            elif mode == "weights":
                weight = _weight_value(value)
            elif mode == "percent":
                weight = _percent_value(value)
            else:
                signed = _exact_value(value, amount, decimals)
                weight = None if signed is None else abs(signed)
                if signed is not None:
                    signed_total += signed
            if weight is None:
                raise LedgerError(line, f'invalid share "{item}"')
            result.append((name, weight))
        if mode == "percent":
            total = sum(w for _, w in result)
            if total != 10000:
                raise LedgerError(line, f"percentages add up to {format_amount(total, 2)}, not 100")
        if mode == "exact" and signed_total != amount:
            raise LedgerError(line, f"exact shares add up to {format_amount(signed_total, decimals)} {code}, "
                                    f"not {format_amount(amount, decimals)} {code}")
        return result


def balances(ledger: Ledger) -> list[tuple[str, int]]:
    """Each member's balance in settlement minor units, in the order of members."""
    balance = {m: 0 for m in ledger.members}
    for e in ledger.expenses:
        balance[e.payer] += e.converted
        for name, share in e.shares:
            balance[name] -= share
    return [(m, balance[m]) for m in ledger.members]


def settle(balances: list[tuple[str, int]]) -> list[Transfer]:
    """The transfers that bring every balance to zero: exact matches first, then the greedy rule."""
    owed = dict(balances)
    transfers: list[Transfer] = []
    while True:
        debtors = [n for n in owed if owed[n] < 0]
        if not debtors:
            break
        creditors = [n for n in owed if owed[n] > 0]
        pair = None
        for d in debtors:
            matches = [c for c in creditors if owed[c] == -owed[d]]
            if matches:
                key = (owed[d], d)
                if pair is None or key < pair[0]:
                    pair = (key, d, min(matches))
        if pair is not None:
            _, d, c = pair
        else:
            d = min(debtors, key=lambda n: (owed[n], n))
            c = min(creditors, key=lambda n: (-owed[n], n))
        amount = min(-owed[d], owed[c])
        transfers.append(Transfer(debtor=d, creditor=c, amount=amount))
        owed[d] += amount
        owed[c] -= amount
    return transfers


def report(text: str, rates: dict[str, str], settlement: str) -> str:
    """The expenses, balances and transfers of the ledger as text; raises LedgerError."""
    ledger = parse_ledger(text, rates, settlement)
    dec = decimals_of(settlement)
    out = [f"Expenses in {settlement}"]
    total = 0
    paid = {m: 0 for m in ledger.members}
    share = {m: 0 for m in ledger.members}
    for e in ledger.expenses:
        description = e.description if len(e.description) <= 24 else e.description[:21] + "..."
        original = f"{format_amount(e.amount, decimals_of(e.currency))} {e.currency}"
        out.append(f"{e.date}  {e.payer:<10}  {original:>16}  {format_amount(e.converted, dec):>12}  {description}"
                   .rstrip())
        total += e.converted
        paid[e.payer] += e.converted
        for name, s in e.shares:
            share[name] += s
    out.append(f"{'Total':<42}{format_amount(total, dec):>12}")
    out.append("")
    out.append(f"Balances in {settlement}")
    out.append(f"{'member':<10}{'paid':>12}{'share':>12}{'balance':>12}")
    for member, balance in balances(ledger):
        sign = "+" if balance > 0 else ""
        out.append(f"{member:<10}{format_amount(paid[member], dec):>12}"
                   f"{format_amount(share[member], dec):>12}{sign + format_amount(balance, dec):>12}")
    out.append("")
    out.append(f"Transfers in {settlement}")
    transfers = settle(balances(ledger))
    if not transfers:
        out.append("nothing to settle")
    for t in transfers:
        out.append(f"{t.debtor} pays {t.creditor} {format_amount(t.amount, dec)}")
    return "\n".join(out) + "\n"


def _valid_name(name: str) -> bool:
    if not 1 <= len(name) <= 10:
        return False
    if not ("a" <= name[0] <= "z"):
        return False
    return all(("a" <= c <= "z") or ("0" <= c <= "9") for c in name)


def _valid_date(text: str) -> bool:
    if len(text) != 10 or text[4] != "-" or text[7] != "-":
        return False
    if not all("0" <= c <= "9" for i, c in enumerate(text) if i not in (4, 7)):
        return False
    year, month, day = int(text[0:4]), int(text[5:7]), int(text[8:10])
    if year < 1 or not 1 <= month <= 12:
        return False
    return 1 <= day <= _days_in_month(year, month)


def _days_in_month(year: int, month: int) -> int:
    if month == 2:
        leap = year % 4 == 0 and (year % 100 != 0 or year % 400 == 0)
        return 29 if leap else 28
    if month in (4, 6, 9, 11):
        return 30
    return 31


def _amount_reason(error: AmountError) -> str:
    match error.kind:
        case "grouping":
            return "misplaced thousands separator"
        case "leading_zero":
            return "leading zero"
        case "too_many_decimals":
            return f"at most {error.allowed} decimals"
        case "too_large":
            return "more than 9 digits before the decimal point"
    return "not a number"


def _digits(text: str) -> bool:
    return bool(text) and all("0" <= c <= "9" for c in text)


def _weight_value(text: str) -> int | None:
    if not (1 <= len(text) <= 6 and _digits(text)):
        return None
    n = int(text)
    return n if n > 0 else None


def _percent_value(text: str) -> int | None:
    whole, dot, fraction = text.partition(".")
    if not (1 <= len(whole) <= 3 and _digits(whole)):
        return None
    if dot and not (1 <= len(fraction) <= 2 and _digits(fraction)):
        return None
    value = int(whole) * 100 + int(fraction.ljust(2, "0"))
    return value if 0 < value <= 10000 else None


def _exact_value(text: str, amount: int, decimals: int) -> int | None:
    try:
        value = parse_amount(text, decimals)
    except AmountError:
        return None
    if value == 0 or (value > 0) != (amount > 0):
        return None
    return value
```
