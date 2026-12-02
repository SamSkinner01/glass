from dataclasses import dataclass, field

from validate import parse_digits, valid_sku


@dataclass(frozen=True)
class Product:
    """A product the warehouse stocks."""
    sku: str
    name: str
    reorder_level: int


@dataclass
class Catalog:
    """Every product, by SKU, in the order the catalog lists them."""
    products: dict[str, Product] = field(default_factory=dict)

    def has(self, sku: str) -> bool:
        """Whether `sku` is in the catalog."""
        return sku in self.products

    def name_of(self, sku: str) -> str:
        """The product's name, or the SKU itself when the catalog doesn't list it."""
        product = self.products.get(sku)
        return product.name if product is not None else sku


def parse_catalog(lines: list[str]) -> Catalog:
    """Parses catalog lines "SKU | name | reorder level", skipping blank lines. Spaces around each
    part are ignored. The first bad line N raises ValueError with one of:
      "catalog line N: expected `SKU | name | reorder level`" (not exactly three parts)
      "catalog line N: invalid SKU `X`"
      "catalog line N: duplicate SKU `X`"
      "catalog line N: missing name"
      "catalog line N: invalid reorder level `X`" (not 1 to 9 digits)
    """
    products: dict[str, Product] = {}
    for i, line in enumerate(lines):
        if not line.strip():
            continue
        at = f"catalog line {i + 1}"
        parts = [p.strip() for p in line.split("|")]
        if len(parts) != 3:
            raise ValueError(f"{at}: expected `SKU | name | reorder level`")
        sku = parts[0]
        if not valid_sku(sku):
            raise ValueError(f"{at}: invalid SKU `{sku}`")
        if sku in products:
            raise ValueError(f"{at}: duplicate SKU `{sku}`")
        if not parts[1]:
            raise ValueError(f"{at}: missing name")
        level = parse_digits(parts[2])
        if level is None:
            raise ValueError(f"{at}: invalid reorder level `{parts[2]}`")
        products[sku] = Product(sku=sku, name=parts[1], reorder_level=level)
    return Catalog(products=products)
