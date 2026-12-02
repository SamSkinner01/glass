# Total a paged product catalog

Write the Python module `solution.py`. It reads every page of a product catalog from a JSON API and summarizes the products that can be bought.

## What to implement

```python
from dataclasses import dataclass


@dataclass(frozen=True)
class CatalogSummary:
    """What can be bought from a catalog."""
    count: int
    total_cents: int
    skus: list[str]
    on_sale: int


class CatalogError(Exception):
    """Why reading the catalog failed.

    kind is "status" (code and page are set), "network" (detail is set),
    "bad_json" (page and detail are set) or "bad_paging" (page is set).
    """

    def __init__(self, kind: str, code: int | None = None, page: int | None = None, detail: str | None = None):
        super().__init__(kind, code, page, detail)
        self.kind = kind
        self.code = code
        self.page = page
        self.detail = detail


def summarize_catalog(base_url: str, catalog: str) -> CatalogSummary:
    """Reads every page of `catalog` and summarizes its in-stock, priced products."""
```

Include `CatalogSummary` and `CatalogError` exactly as shown. Use only the standard library (`urllib.request`, `json`).

## The API

`GET {base_url}/catalogs/{catalog}/products?page={n}` returns one page. `base_url` has no trailing slash (for example `http://127.0.0.1:8080`), and pages are numbered from 1. A page looks like this:

```json
{
  "items": [
    {"sku": "LMP-1", "name": "Desk lamp", "price": {"amount": 2499, "currency": "USD"}, "inStock": true, "tags": ["sale"]},
    {"sku": "PEN-4", "name": "Pen", "price": null, "inStock": true}
  ],
  "nextPage": 2
}
```

- `sku` and `name` are always present. `price` is an object with an integer `amount` in cents (always USD), or `null`, or missing. `inStock` is a boolean or missing. `tags` is a list of strings or missing. Items may have other keys; ignore them.
- `nextPage` is the number of the next page to read, or `null` or missing on the last page.

## Rules

- Start at page 1 and keep reading the page named by `nextPage` until a page has no `nextPage`. Pages may be skipped: after a page whose `nextPage` is 3, read page 3 next.
- If a page's `nextPage` is not greater than that page's number, or is greater than 50, stop and raise `CatalogError("bad_paging", page=n)`, where `n` is the number of the page that contained it. A `nextPage` of exactly 50 is fine.
- An item is **kept** when `inStock` is `true` and it has a non-null `price`. A missing `inStock` counts as not in stock.
- The summary covers kept items only: `count` is how many there are, `total_cents` is the sum of their `price["amount"]`, `skus` lists their skus in catalog order (page order, then the order within each page), and `on_sale` is how many of them have the tag `"sale"`.
- Any status other than 200 → raise `CatalogError("status", code=status, page=n)` for the page being read. A 200 response whose body doesn't have the shape above → `CatalogError("bad_json", page=n, detail=...)`. A request that fails without a response → `CatalogError("network", detail=...)`. The `detail` text is up to you.

The tests run a local mock server and pass its address as `base_url`.
