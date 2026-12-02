```python path=solution.py
import json
import urllib.error
import urllib.request
from concurrent.futures import ThreadPoolExecutor
from dataclasses import dataclass


@dataclass(frozen=True)
class Item:
    """An item from the API."""
    id: int
    name: str
    price_cents: int


@dataclass(frozen=True)
class FetchError:
    """Why fetching one item failed.

    kind is "not_found", "status" (code is set), "network" or "bad_json" (detail is set).
    """
    kind: str
    id: int
    code: int | None = None
    detail: str | None = None


def _is_int(value) -> bool:
    return isinstance(value, int) and not isinstance(value, bool)


def _fetch_one(base_url: str, item_id: int) -> Item | FetchError:
    url = f"{base_url}/items/{item_id}"
    try:
        with urllib.request.urlopen(url) as resp:
            status = resp.status
            raw = resp.read()
    except urllib.error.HTTPError as e:
        if e.code == 404:
            return FetchError("not_found", item_id)
        return FetchError("status", item_id, code=e.code)
    except (urllib.error.URLError, OSError) as e:
        return FetchError("network", item_id, detail=str(e))
    if status != 200:
        return FetchError("status", item_id, code=status)
    try:
        body = json.loads(raw)
    except ValueError as e:
        return FetchError("bad_json", item_id, detail=f"invalid JSON: {e}")
    if not isinstance(body, dict) or not _is_int(body.get("id")) \
            or not isinstance(body.get("name"), str) or not _is_int(body.get("priceCents")):
        return FetchError("bad_json", item_id, detail="not an item")
    return Item(id=body["id"], name=body["name"], price_cents=body["priceCents"])


def fetch_all(base_url: str, ids: list[int], max_parallel: int) -> list[Item | FetchError]:
    """Fetches every item in `ids`, at most `max_parallel` requests at a time.
    The results are in the same order as `ids`."""
    if not ids:
        return []
    with ThreadPoolExecutor(max_workers=max_parallel) as pool:
        return list(pool.map(lambda i: _fetch_one(base_url, i), ids))
```
