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


def _is_int(v) -> bool:
    return isinstance(v, int) and not isinstance(v, bool)


def _fetch(url: str, page: int) -> bytes:
    try:
        with urllib.request.urlopen(url, timeout=30) as resp:
            status = resp.status
            body = resp.read()
    except urllib.error.HTTPError as e:
        raise CatalogError("status", code=e.code, page=page) from None
    except (urllib.error.URLError, OSError, ValueError) as e:
        raise CatalogError("network", detail=str(e)) from None
    if status != 200:
        raise CatalogError("status", code=status, page=page)
    return body


def _validate_item(item) -> None:
    if not isinstance(item, dict):
        raise ValueError("item is not an object")
    if not isinstance(item.get("sku"), str):
        raise ValueError("bad sku")
    if not isinstance(item.get("name"), str):
        raise ValueError("bad name")
    price = item.get("price")
    if price is not None:
        if not isinstance(price, dict) or not _is_int(price.get("amount")):
            raise ValueError("bad price")
    in_stock = item.get("inStock")
    if in_stock is not None and not isinstance(in_stock, bool):
        raise ValueError("bad inStock")
    tags = item.get("tags")
    if tags is not None:
        if not isinstance(tags, list) or not all(isinstance(t, str) for t in tags):
            raise ValueError("bad tags")


def summarize_catalog(base_url: str, catalog: str) -> CatalogSummary:
    """Reads every page of `catalog` and summarizes its in-stock, priced products."""
    count = 0
    total = 0
    skus: list[str] = []
    on_sale = 0
    page = 1
    while True:
        url = f"{base_url}/catalogs/{catalog}/products?page={page}"
        body = _fetch(url, page)
        try:
            data = json.loads(body.decode("utf-8"))
            if not isinstance(data, dict):
                raise ValueError("page is not an object")
            items = data.get("items")
            if not isinstance(items, list):
                raise ValueError("items is not a list")
            for item in items:
                _validate_item(item)
            nxt = data.get("nextPage")
            if nxt is not None and not _is_int(nxt):
                raise ValueError("bad nextPage")
        except (ValueError, UnicodeDecodeError) as e:
            raise CatalogError("bad_json", page=page, detail=str(e)) from None
        for item in items:
            price = item.get("price")
            if item.get("inStock") is True and price is not None:
                count += 1
                total += price["amount"]
                skus.append(item["sku"])
                if "sale" in (item.get("tags") or []):
                    on_sale += 1
        if nxt is None:
            break
        if nxt <= page or nxt > 50:
            raise CatalogError("bad_paging", page=page)
        page = nxt
    return CatalogSummary(count=count, total_cents=total, skus=skus, on_sale=on_sale)
```
