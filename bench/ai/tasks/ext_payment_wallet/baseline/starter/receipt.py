from dataclasses import dataclass

from display import label
from fees import fee_cents
from methods import PaymentMethod


@dataclass(frozen=True)
class Charge:
    """One payment to put on a receipt."""
    amount_cents: int
    paid_with: PaymentMethod


def dollars(cents: int) -> str:
    """Formats cents (>= 0) with two decimals: 1234 is "12.34", 5 is "0.05"."""
    return f"{cents // 100}.{cents % 100:02d}"


def receipt_line(charge: Charge) -> str:
    """One receipt line: "VISA ****4242: 12.34 + fee 0.66 = 13.00"."""
    fee = fee_cents(charge.paid_with, charge.amount_cents)
    return (f"{label(charge.paid_with)}: {dollars(charge.amount_cents)} + fee {dollars(fee)}"
            f" = {dollars(charge.amount_cents + fee)}")


def receipt(charges: list[Charge]) -> str:
    """Every receipt line, then "total fees: X", joined with newlines."""
    lines = [receipt_line(c) for c in charges]
    total = sum(fee_cents(c.paid_with, c.amount_cents) for c in charges)
    lines.append(f"total fees: {dollars(total)}")
    return "\n".join(lines)
