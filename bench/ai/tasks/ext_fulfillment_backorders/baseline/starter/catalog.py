from dataclasses import dataclass
from enum import Enum


class TaxClass(Enum):
    """How a product is taxed."""

    STANDARD = "std"
    REDUCED = "reduced"
    ZERO = "zero"


def tax_percent(tax: TaxClass) -> int:
    """The tax rate of a class, in percent: 20, 5 or 0."""
    match tax:
        case TaxClass.STANDARD:
            return 20
        case TaxClass.REDUCED:
            return 5
        case TaxClass.ZERO:
            return 0
    raise TypeError(f"not a tax class: {tax!r}")


def tax_word(tax: TaxClass) -> str:
    """The word for a class in commands and saved files: "std", "reduced" or "zero"."""
    match tax:
        case TaxClass.STANDARD:
            return "std"
        case TaxClass.REDUCED:
            return "reduced"
        case TaxClass.ZERO:
            return "zero"
    raise TypeError(f"not a tax class: {tax!r}")


def parse_tax_class(text: str) -> TaxClass | None:
    """Parses the word for a tax class; anything else is None."""
    match text:
        case "std":
            return TaxClass.STANDARD
        case "reduced":
            return TaxClass.REDUCED
        case "zero":
            return TaxClass.ZERO
    return None


@dataclass(frozen=True)
class Product:
    """A product for sale. `price` is the unit price in cents. A discontinued product can still be
    ordered while stock lasts, but can't be restocked."""

    sku: str
    name: str
    price: int
    tax: TaxClass
    discontinued: bool
