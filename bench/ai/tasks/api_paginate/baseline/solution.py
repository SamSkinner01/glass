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


def _get(url):
    try:
        with urllib.request.urlopen(url, timeout=30) as resp:
            return resp.status, resp.read()
    except urllib.error.HTTPError as e:
        return e.code, e.read()
    except (urllib.error.URLError, OSError) as e:
        raise CatalogError("network", detail=str(e)) from e


def summarize_catalog(base_url: str, catalog: str) -> CatalogSummary:
    """Reads every page of `catalog` and summarizes its in-stock, priced products."""
    skus, total, on_sale = [], 0, 0
    page = 1
    while True:
        status, body = _get(f"{base_url}/catalogs/{catalog}/products?page={page}")
        if status != 200:
            raise CatalogError("status", code=status, page=page)
        try:
            data = json.loads(body)
            items = data["items"]
            if not isinstance(items, list):
                raise TypeError("items is not a list")
            kept = []
            for item in items:
                price = item.get("price")
                sku = item["sku"]
                if item.get("inStock") is True and price is not None:
                    kept.append((sku, int(price["amount"]), "sale" in (item.get("tags") or [])))
            next_page = data.get("nextPage")
        except (ValueError, TypeError, KeyError, AttributeError) as e:
            raise CatalogError("bad_json", page=page, detail=str(e)) from e
        for sku, amount, sale in kept:
            skus.append(sku)
            total += amount
            on_sale += 1 if sale else 0
        if next_page is None:
            break
        if next_page <= page or next_page > 50:
            raise CatalogError("bad_paging", page=page)
        page = next_page
    return CatalogSummary(count=len(skus), total_cents=total, skus=skus, on_sale=on_sale)
