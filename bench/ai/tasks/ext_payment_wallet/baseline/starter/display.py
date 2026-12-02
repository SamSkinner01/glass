from methods import BankTransfer, Card, PaymentMethod


def mask(text: str, keep_start: int, keep_end: int) -> str:
    """Replaces every character except the first keep_start and the last keep_end with `*`.

    A text no longer than keep_start + keep_end is masked completely.
    """
    n = len(text)
    if n <= keep_start + keep_end:
        return "*" * n
    return text[:keep_start] + "*" * (n - keep_start - keep_end) + text[n - keep_end:]


def label(method: PaymentMethod) -> str:
    """A masked description for receipts: "VISA ****4242" or "bank DE89**************3000"."""
    match method:
        case Card(last4=last4, network=network):
            return f"{network.upper()} ****{last4}"
        case BankTransfer(iban=iban):
            return f"bank {mask(iban, 4, 4)}"
    raise TypeError(f"not a payment method: {method!r}")
