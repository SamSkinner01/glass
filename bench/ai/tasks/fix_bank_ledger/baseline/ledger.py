from dataclasses import dataclass


@dataclass(frozen=True)
class Deposit:
    account: str
    cents: int


@dataclass(frozen=True)
class Withdraw:
    account: str
    cents: int


@dataclass(frozen=True)
class Transfer:
    source: str
    target: str
    cents: int


@dataclass(frozen=True)
class Interest:
    account: str
    basis_points: int


Transaction = Deposit | Withdraw | Transfer | Interest


class LedgerError(Exception):
    """Why a transaction couldn't be applied.

    kind is "unknown_account" (account is set), "invalid_amount" (cents is set),
    "invalid_rate" (basis_points is set) or "overdraft" (account, balance_cents
    and needed_cents are set).
    """

    def __init__(self, kind: str, account: str | None = None, cents: int | None = None,
                 basis_points: int | None = None, balance_cents: int | None = None,
                 needed_cents: int | None = None):
        super().__init__(kind, account, cents, basis_points, balance_cents, needed_cents)
        self.kind = kind
        self.account = account
        self.cents = cents
        self.basis_points = basis_points
        self.balance_cents = balance_cents
        self.needed_cents = needed_cents


def describe(tx: Transaction) -> str:
    """A short description of a transaction for statements."""
    match tx:
        case Deposit(account=a, cents=c):
            return f"deposit {c} to {a}"
        case Withdraw(account=a, cents=c):
            return f"withdraw {c} from {a}"
        case Transfer(source=s, target=t, cents=c):
            return f"transfer {c} from {s} to {t}"
        case Interest(account=a, basis_points=bp):
            return f"interest {bp}bp on {a}"
    raise TypeError(f"not a transaction: {tx!r}")


def accounts_of(tx: Transaction) -> list[str]:
    """The accounts a transaction names, in order."""
    match tx:
        case Deposit(account=a) | Withdraw(account=a) | Interest(account=a):
            return [a]
        case Transfer(source=s, target=t):
            return [s, t]
    raise TypeError(f"not a transaction: {tx!r}")


def interest_cents(balance_cents: int, basis_points: int) -> int:
    """The interest on `balance_cents` at `basis_points` (hundredths of a percent),
    rounded to the nearest cent, halves up. Both arguments are >= 0."""
    return (balance_cents * basis_points + 5000) // 10000
