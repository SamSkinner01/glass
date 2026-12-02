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
    """`currency CODE`, not indented: the default currency from here on."""
    code: str


@dataclass(frozen=True)
class HeaderLine:
    """`DATE DESCRIPTION`, not indented: a transaction starts."""
    date: str
    description: str


@dataclass(frozen=True)
class PostingLine:
    """An indented `ACCOUNT [AMOUNT [CURRENCY]]`."""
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
        return CurrencyLine(code=_currency(words[1]))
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
        return PostingLine(account=account, cents=None)
    cents = parse_amount(words[1])
    if cents is None:
        raise Problem("bad_amount", text=words[1])
    if len(words) == 2:
        return PostingLine(account=account, cents=cents)
    return PostingLine(account=account, cents=cents, currency=_currency(words[2]))


def _currency(code: str) -> str:
    if code not in CURRENCIES:
        raise Problem("unknown_currency", currency=code)
    return code
