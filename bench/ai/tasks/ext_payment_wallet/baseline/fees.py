from methods import BankTransfer, Card, PaymentMethod, Wallet


def fee_cents(method: PaymentMethod, amount_cents: int) -> int:
    """The processing fee in cents for charging amount_cents (>= 0) to method.

    Card: 2.9% of the amount (3.5% for amex), rounded half up, plus 30 cents.
    Bank transfer: 0.8% of the amount, rounded half up, at most 500 cents.
    Wallet: 1.5% of the amount, rounded half up, at least 10 cents.
    """
    match method:
        case Card(network=network):
            basis_points = 350 if network == "amex" else 290
            return _percent_half_up(amount_cents, basis_points) + 30
        case BankTransfer():
            return min(_percent_half_up(amount_cents, 80), 500)
        case Wallet():
            return max(_percent_half_up(amount_cents, 150), 10)
    raise TypeError(f"not a payment method: {method!r}")


def _percent_half_up(amount_cents: int, basis_points: int) -> int:
    """amount_cents * basis_points / 10000, rounded to the nearest cent, halves up."""
    return (amount_cents * basis_points + 5000) // 10000
