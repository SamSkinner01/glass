```python path=money.py
from dataclasses import dataclass

MAX_DIGITS = 12
"""The most digits an amount may have before the decimal point."""

CURRENCIES = ["CAD", "CHF", "EUR", "GBP", "USD"]
"""The known currency codes."""

DEFAULT_CURRENCY = "USD"
"""The default currency before the first `currency` line."""


@dataclass(frozen=True)
class Money:
    """An amount in cents of a currency."""
    cents: int
    currency: str


def parse_amount(text: str) -> int | None:
    """Parses an amount such as "12.50", "-3", "0.7" or "1000" into cents.

    An amount is an optional `-`, 1 to MAX_DIGITS digits, and optionally a `.` followed by one
    or two digits. Anything else ("+5", "1.", ".5", "1.234", "1,000", "") gives None.
    """
    negative = text.startswith("-")
    body = text[1:] if negative else text
    whole, dot, fraction = body.partition(".")
    if not whole or len(whole) > MAX_DIGITS or not _all_digits(whole):
        return None
    cents = int(whole) * 100
    if dot:
        if not fraction or len(fraction) > 2 or not _all_digits(fraction):
            return None
        cents += int(fraction) * 10 if len(fraction) == 1 else int(fraction)
    return -cents if negative else cents


def format_amount(cents: int) -> str:
    """Formats cents with thousands separators and two decimals: -123456 is "-1,234.56", 5 is "0.05"."""
    sign = "-" if cents < 0 else ""
    magnitude = abs(cents)
    return f"{sign}{magnitude // 100:,}.{magnitude % 100:02d}"


def _all_digits(text: str) -> bool:
    return all("0" <= c <= "9" for c in text)
```

```python path=errors.py
from money import format_amount


class Problem(Exception):
    """What is wrong with a line of a journal.

    kind is one of:
    - "bad_date", "bad_amount", "unexpected": `text` is the date, the amount or the trimmed line;
    - "bad_account", "unknown_account", "duplicate": `text` is the account name;
    - "out_of_order": `text` is the date;
    - "unknown_currency": `currency` is the code as written;
    - "unbalanced": `cents` is the sum of the amounts and `currency` their currency;
    - "orphan", "too_few_postings", "two_elided", "mixed_elision": nothing else is set.
    """

    def __init__(self, kind: str, text: str | None = None, cents: int | None = None,
                 currency: str | None = None):
        super().__init__(kind, text, cents, currency)
        self.kind = kind
        self.text = text
        self.cents = cents
        self.currency = currency


class JournalError(Exception):
    """A problem and the line, counting from 1, where it was found. Problems with a whole
    transaction are reported on the line of its header."""

    def __init__(self, line: int, problem: Problem):
        super().__init__(line, problem)
        self.line = line
        self.problem = problem


def explain(error: JournalError) -> str:
    """A message for people, such as "line 4: transaction is off by 1.00 USD"."""
    p = error.problem
    match p.kind:
        case "bad_date":
            message = f"invalid date `{p.text}`"
        case "bad_amount":
            message = f"invalid amount `{p.text}`"
        case "bad_account":
            message = f"invalid account name `{p.text}`"
        case "unknown_account":
            message = f"unknown account `{p.text}`"
        case "duplicate":
            message = f"account `{p.text}` is declared twice"
        case "unexpected":
            message = f"unexpected line `{p.text}`"
        case "orphan":
            message = "posting outside a transaction"
        case "too_few_postings":
            message = "a transaction needs at least two postings"
        case "two_elided":
            message = "only one posting may omit its amount"
        case "unknown_currency":
            message = f"unknown currency `{p.currency}`"
        case "mixed_elision":
            message = "can't infer an amount from more than one currency"
        case "unbalanced":
            message = f"transaction is off by {format_amount(p.cents)} {p.currency}"
        case "out_of_order":
            message = f"date {p.text} is earlier than the previous transaction"
        case _:
            raise ValueError(f"unknown problem kind {p.kind!r}")
    return f"line {error.line}: {message}"
```

```python path=journal.py
from dataclasses import dataclass, field

from money import Money


@dataclass(frozen=True)
class Posting:
    """One leg of a transaction: an amount moved into an account (negative: out of it)."""
    account: str
    amount: Money


@dataclass
class Transaction:
    """A dated transaction whose postings sum to zero in each currency. `line` is the line number of its header."""
    line: int
    date: str
    description: str
    postings: list[Posting] = field(default_factory=list)


@dataclass
class Journal:
    """A parsed journal: the declared accounts in declaration order and the transactions in file order."""
    accounts: list[str] = field(default_factory=list)
    transactions: list[Transaction] = field(default_factory=list)
```

```python path=lines.py
from dataclasses import dataclass

from accounts import valid_account
from dates import valid_date
from errors import Problem
from money import CURRENCIES, parse_amount


@dataclass(frozen=True)
class Blank:
    """Empty or only whitespace. Ends the current transaction."""


@dataclass(frozen=True)
class Comment:
    """Starts with `;` after any indentation. Ignored."""


@dataclass(frozen=True)
class AccountLine:
    """`account NAME`, not indented."""
    name: str


@dataclass(frozen=True)
class CurrencyLine:
    """`currency CODE`, not indented: sets the default currency."""
    code: str


@dataclass(frozen=True)
class HeaderLine:
    """`DATE DESCRIPTION`, not indented: a transaction starts."""
    date: str
    description: str


@dataclass(frozen=True)
class PostingLine:
    """An indented `ACCOUNT [AMOUNT [CURRENCY]]`. `currency` is None when no code is written."""
    account: str
    cents: int | None
    currency: str | None = None


Line = Blank | Comment | AccountLine | CurrencyLine | HeaderLine | PostingLine


def classify(text: str) -> Line:
    """Classifies one line of a journal; raises Problem. Indented lines are postings, and other
    lines are directives (`account`, `currency`) or transaction headers (anything starting with a digit)."""
    trimmed = text.strip()
    if not trimmed:
        return Blank()
    if trimmed.startswith(";"):
        return Comment()
    if text.startswith((" ", "\t")):
        return _posting(trimmed)
    words = trimmed.split()
    first = words[0]
    if first == "account":
        if len(words) != 2:
            raise Problem("unexpected", text=trimmed)
        if not valid_account(words[1]):
            raise Problem("bad_account", text=words[1])
        return AccountLine(name=words[1])
    if first == "currency":
        if len(words) != 2:
            raise Problem("unexpected", text=trimmed)
        if words[1] not in CURRENCIES:
            raise Problem("unknown_currency", currency=words[1])
        return CurrencyLine(code=words[1])
    if "0" <= first[0] <= "9":
        return _header(trimmed, first)
    raise Problem("unexpected", text=trimmed)


def _header(trimmed: str, date: str) -> HeaderLine:
    if not valid_date(date):
        raise Problem("bad_date", text=date)
    return HeaderLine(date=date, description=trimmed[len(date):].strip())


def _posting(trimmed: str) -> PostingLine:
    words = trimmed.split()
    if len(words) > 3:
        raise Problem("unexpected", text=trimmed)
    account = words[0]
    if not valid_account(account):
        raise Problem("bad_account", text=account)
    if len(words) == 1:
        return PostingLine(account=account, cents=None, currency=None)
    cents = parse_amount(words[1])
    if cents is None:
        raise Problem("bad_amount", text=words[1])
    currency = None
    if len(words) == 3:
        if words[2] not in CURRENCIES:
            raise Problem("unknown_currency", currency=words[2])
        currency = words[2]
    return PostingLine(account=account, cents=cents, currency=currency)
```

```python path=balancing.py
from dataclasses import dataclass

from errors import Problem
from journal import Posting
from money import Money


@dataclass(frozen=True)
class Draft:
    """A posting as written: its amount is None when the line leaves it out."""
    account: str
    amount: Money | None


def complete(drafts: list[Draft]) -> list[Posting]:
    """Checks a transaction's postings and fills in the one left without an amount; raises Problem.

    A transaction needs at least two postings ("too_few_postings"), at most one may omit its amount
    ("two_elided"). If one does, the other amounts must all be in one currency ("mixed_elision") and
    it gets their negated sum in that currency. Otherwise the amounts in each currency must sum to
    zero ("unbalanced", with the sum and the currency of the first one that doesn't).
    """
    if len(drafts) < 2:
        raise Problem("too_few_postings")
    if sum(1 for d in drafts if d.amount is None) > 1:
        raise Problem("two_elided")
    known = [d.amount for d in drafts if d.amount is not None]
    if len(known) < len(drafts):
        if len({m.currency for m in known}) > 1:
            raise Problem("mixed_elision")
        total = sum(m.cents for m in known)
        filled = Money(cents=-total, currency=known[0].currency)
        return [Posting(account=d.account, amount=filled if d.amount is None else d.amount) for d in drafts]
    sums: dict[str, int] = {}
    for m in known:
        sums[m.currency] = sums.get(m.currency, 0) + m.cents
    for currency, total in sums.items():
        if total != 0:
            raise Problem("unbalanced", cents=total, currency=currency)
    return [Posting(account=d.account, amount=d.amount) for d in drafts]
```

```python path=parser.py
from dataclasses import replace

from balancing import Draft, complete
from errors import JournalError, Problem
from journal import Journal, Transaction
from lines import (
    AccountLine,
    Blank,
    Comment,
    CurrencyLine,
    HeaderLine,
    Line,
    PostingLine,
    classify,
)
from money import DEFAULT_CURRENCY, Money


def parse_journal(text: str) -> Journal:
    """Parses a journal; raises JournalError for the first error found.

    Accounts must be declared before a posting names them, transactions must be in date order,
    and each transaction is checked with `complete` when it ends: at a blank line, the next
    directive or header, or the end of the text.
    """
    builder = _Builder()
    for i, raw in enumerate(text.splitlines()):
        number = i + 1
        try:
            line = classify(raw)
        except Problem as p:
            raise JournalError(number, p) from None
        builder.take(line, number)
    builder.finish()
    return Journal(accounts=builder.accounts, transactions=builder.transactions)


class _Builder:
    """The state of a parse: what has been read so far, and the transaction being read."""

    def __init__(self):
        self.accounts: list[str] = []
        self.transactions: list[Transaction] = []
        self.open: Transaction | None = None
        self.drafts: list[Draft] = []
        self.last_date = ""
        self.currency = DEFAULT_CURRENCY

    def take(self, line: Line, number: int) -> None:
        """Handles the line numbered `number`."""
        match line:
            case Comment():
                pass
            case Blank():
                self.finish()
            case AccountLine(name=name):
                self.finish()
                if name in self.accounts:
                    raise JournalError(number, Problem("duplicate", text=name))
                self.accounts.append(name)
            case CurrencyLine(code=code):
                self.finish()
                self.currency = code
            case HeaderLine(date=date, description=description):
                self.finish()
                if date < self.last_date:
                    raise JournalError(number, Problem("out_of_order", text=date))
                self.last_date = date
                self.open = Transaction(line=number, date=date, description=description, postings=[])
            case PostingLine(account=account, cents=cents, currency=currency):
                if self.open is None:
                    raise JournalError(number, Problem("orphan"))
                if account not in self.accounts:
                    raise JournalError(number, Problem("unknown_account", text=account))
                amount = None
                if cents is not None:
                    amount = Money(cents=cents, currency=currency if currency is not None else self.currency)
                self.drafts.append(Draft(account=account, amount=amount))
            case _:
                raise TypeError(f"not a line: {line!r}")

    def finish(self) -> None:
        """Checks and stores the open transaction, if there is one."""
        if self.open is not None:
            try:
                postings = complete(self.drafts)
            except Problem as p:
                raise JournalError(self.open.line, p) from None
            self.transactions.append(replace(self.open, postings=postings))
        self.open = None
        self.drafts = []
```

```python path=ledger.py
from accounts import lineage
from journal import Journal


def balances(journal: Journal) -> dict[str, dict[str, int]]:
    """The balance of every declared account, in declaration order, as a dict from currency code to
    cents. A currency appears for every one the account has a posting in; unused accounts map to {}."""
    out: dict[str, dict[str, int]] = {name: {} for name in journal.accounts}
    for t in journal.transactions:
        for p in t.postings:
            per = out[p.account]
            per[p.amount.currency] = per.get(p.amount.currency, 0) + p.amount.cents
    return out


def rollup(balances: dict[str, dict[str, int]]) -> dict[str, dict[str, int]]:
    """The balances with every ancestor account added: each account in `balances` and each of its
    ancestors maps to the per-currency sums of its own balance and the balances of all accounts below it."""
    out: dict[str, dict[str, int]] = {}
    for account, per in balances.items():
        for name in lineage(account):
            target = out.setdefault(name, {})
            for currency, cents in per.items():
                target[currency] = target.get(currency, 0) + cents
    return out
```

```python path=report.py
from accounts import depth, leaf, tree_key, within
from journal import Journal
from ledger import balances, rollup
from money import format_amount

NAME_WIDTH = 28
"""Width of the account column in the balance report."""

AMOUNT_WIDTH = 14
"""Width of the amount column in the balance report."""


def balance_report(journal: Journal, root: str) -> str:
    """The balances of `root` and every account below it, or of all accounts when `root` is "".

    Each account, ordered so it follows its parent, gets one row per currency with a non-zero
    rolled-up balance (alphabetical by code); the first row shows the leaf name indented two spaces
    per level and padded to NAME_WIDTH, the others a blank name. The amount is right-aligned in
    AMOUNT_WIDTH, then a space and the code. Then a line of dashes, and `Total` rows: one per currency
    of the balance of `root`, or of the sum of the top-level accounts. "no postings" when no posting
    is to a selected account.
    """
    posted = any(_selected(p.account, root) for t in journal.transactions for p in t.postings)
    if not posted:
        return "no postings"
    totals = rollup(balances(journal))
    names = sorted((n for n in totals if _selected(n, root)), key=tree_key)
    rows = []
    for name in names:
        label = "  " * depth(name) + leaf(name)
        first = True
        for currency in sorted(totals[name]):
            cents = totals[name][currency]
            if cents == 0:
                continue
            rows.append(_row(label if first else "", cents, currency))
            first = False
    rows.append("-" * (NAME_WIDTH + AMOUNT_WIDTH))
    if root == "":
        total: dict[str, int] = {}
        for n in names:
            if depth(n) == 0:
                for currency, cents in totals[n].items():
                    total[currency] = total.get(currency, 0) + cents
    else:
        total = totals.get(root, {})
    first = True
    for currency in sorted(total):
        rows.append(_row("Total" if first else "", total[currency], currency))
        first = False
    return "\n".join(rows)


def register_report(journal: Journal, account: str) -> str:
    """Every posting to `account` or an account below it, in journal order: the date, the
    description and the posting's account (each cut to 20 characters by `_fit`), the amount and
    the running balance in the posting's currency, each right-aligned in 12 characters followed by a
    space and the currency code. "no postings" when there are none."""
    rows = []
    running: dict[str, int] = {}
    for t in journal.transactions:
        for p in t.postings:
            if within(p.account, account):
                currency = p.amount.currency
                running[currency] = running.get(currency, 0) + p.amount.cents
                amount = format_amount(p.amount.cents).rjust(12) + " " + currency
                balance = format_amount(running[currency]).rjust(12) + " " + currency
                what = f"{_fit(t.description, 20)}  {_fit(p.account, 20)}"
                rows.append(f"{t.date}  {what}{amount}{balance}")
    if not rows:
        return "no postings"
    return "\n".join(rows)


def _selected(name: str, root: str) -> bool:
    return root == "" or within(name, root)


def _row(label: str, cents: int, currency: str) -> str:
    return label.ljust(NAME_WIDTH) + format_amount(cents).rjust(AMOUNT_WIDTH) + " " + currency


def _fit(text: str, width: int) -> str:
    """`text` padded to `width`, or cut to `width - 2` characters and ".." when it is longer."""
    if len(text) > width:
        return text[: width - 2] + ".."
    return text.ljust(width)
```
