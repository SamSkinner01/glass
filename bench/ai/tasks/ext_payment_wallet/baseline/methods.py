import json
from dataclasses import asdict, dataclass, fields


@dataclass(frozen=True)
class Card:
    last4: str
    network: str


@dataclass(frozen=True)
class BankTransfer:
    iban: str


@dataclass(frozen=True)
class Wallet:
    provider: str
    account: str


PaymentMethod = Card | BankTransfer | Wallet

# The JSON name of each kind of method, stored under the "method" key.
NAMES = {Card: "card", BankTransfer: "bank_transfer", Wallet: "wallet"}
NETWORKS = ["visa", "mastercard", "amex"]


def method_name(method: PaymentMethod) -> str:
    """The JSON name of the method: "card", "bank_transfer" or "wallet"."""
    return NAMES[type(method)]


def validate(method: PaymentMethod) -> None:
    """Checks the method's fields; raises ValueError with a message for people."""
    match method:
        case Card(last4=last4, network=network):
            if len(last4) != 4 or not all("0" <= c <= "9" for c in last4):
                raise ValueError("card last4 must be 4 digits")
            if network not in NETWORKS:
                raise ValueError(f"unknown card network `{network}`")
        case BankTransfer(iban=iban):
            if not _valid_iban(iban):
                raise ValueError("invalid IBAN")
        case Wallet(provider=provider, account=account):
            if not provider or not all("a" <= c <= "z" for c in provider):
                raise ValueError(f"invalid wallet provider `{provider}`")
            if not account or any(c.isspace() for c in account):
                raise ValueError("invalid wallet account")
        case _:
            raise TypeError(f"not a payment method: {method!r}")


def decode_method(text: str) -> PaymentMethod:
    """Decodes and validates a method from JSON like {"method": "card", "last4": "4242", "network": "visa"}.

    Raises ValueError: "invalid JSON: ..." when the text isn't such an object, else the validate message.
    """
    try:
        data = json.loads(text)
    except ValueError as e:
        raise ValueError(f"invalid JSON: {e}") from None
    if not isinstance(data, dict):
        raise ValueError("invalid JSON: expected an object")
    cls = next((c for c, name in NAMES.items() if name == data.get("method")), None)
    if cls is None:
        raise ValueError(f"invalid JSON: unknown method {data.get('method')!r}")
    values = {}
    for f in fields(cls):
        value = data.get(f.name)
        if not isinstance(value, str):
            raise ValueError(f"invalid JSON: field `{f.name}` must be a string")
        values[f.name] = value
    method = cls(**values)
    validate(method)
    return method


def encode_method(method: PaymentMethod) -> str:
    """Encodes a method as compact JSON (no spaces) in the form decode_method reads."""
    return json.dumps({"method": method_name(method), **asdict(method)}, separators=(",", ":"))


def _is_upper_ascii(c: str) -> bool:
    return "A" <= c <= "Z"


def _valid_iban(iban: str) -> bool:
    if not 15 <= len(iban) <= 34:
        return False
    if not (_is_upper_ascii(iban[0]) and _is_upper_ascii(iban[1]) and iban[2].isdigit() and iban[3].isdigit()):
        return False
    return all(_is_upper_ascii(c) or "0" <= c <= "9" for c in iban)
