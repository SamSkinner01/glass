```python path=solution.py
import json
import urllib.error
import urllib.request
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


def _is_int(value) -> bool:
    return isinstance(value, int) and not isinstance(value, bool)


def _fetch_page(base_url: str, catalog: str, page: int) -> dict:
    url = f"{base_url}/catalogs/{catalog}/products?page={page}"
    try:
        with urllib.request.urlopen(url) as resp:
            status = resp.status
            raw = resp.read()
    except urllib.error.HTTPError as e:
        raise CatalogError("status", code=e.code, page=page) from None
    except (urllib.error.URLError, OSError) as e:
        raise CatalogError("network", detail=str(e)) from None
    if status != 200:
        raise CatalogError("status", code=status, page=page)
    try:
        body = json.loads(raw)
    except ValueError as e:
        raise CatalogError("bad_json", page=page, detail=f"invalid JSON: {e}") from None
    if not isinstance(body, dict) or not isinstance(body.get("items"), list):
        raise CatalogError("bad_json", page=page, detail="missing items list")
    return body


def _check_item(item, page: int) -> None:
    if not isinstance(item, dict) or not isinstance(item.get("sku"), str) or not isinstance(item.get("name"), str):
        raise CatalogError("bad_json", page=page, detail="item without sku or name")
    price = item.get("price")
    if price is not None:
        if not isinstance(price, dict) or not _is_int(price.get("amount")):
            raise CatalogError("bad_json", page=page, detail="bad price")
    if "inStock" in item and not isinstance(item["inStock"], bool):
        raise CatalogError("bad_json", page=page, detail="bad inStock")
    if "tags" in item:
        tags = item["tags"]
        if not isinstance(tags, list) or not all(isinstance(t, str) for t in tags):
            raise CatalogError("bad_json", page=page, detail="bad tags")


def summarize_catalog(base_url: str, catalog: str) -> CatalogSummary:
    """Reads every page of `catalog` and summarizes its in-stock, priced products."""
    count = 0
    total = 0
    skus: list[str] = []
    on_sale = 0
    page = 1
    while True:
        body = _fetch_page(base_url, catalog, page)
        for item in body["items"]:
            _check_item(item, page)
            if item.get("inStock") is True and item.get("price") is not None:
                count += 1
                total += item["price"]["amount"]
                skus.append(item["sku"])
                if "sale" in item.get("tags", []):
                    on_sale += 1
        next_page = body.get("nextPage")
        if next_page is None:
            break
        if not _is_int(next_page):
            raise CatalogError("bad_json", page=page, detail="nextPage is not an integer")
        if next_page <= page or next_page > 50:
            raise CatalogError("bad_paging", page=page)
        page = next_page
    return CatalogSummary(count=count, total_cents=total, skus=skus, on_sale=on_sale)
```
