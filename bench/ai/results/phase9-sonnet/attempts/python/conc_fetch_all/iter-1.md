```python path=solution.py
import http.client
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
        with urllib.request.urlopen(url, timeout=30) as response:
            status = response.status
            body = response.read()
    except urllib.error.HTTPError as e:
        if e.code == 404:
            return FetchError("not_found", item_id)
        return FetchError("status", item_id, code=e.code)
    except (urllib.error.URLError, OSError, http.client.HTTPException, ValueError) as e:
        return FetchError("network", item_id, detail=str(e))
    except Exception as e:
        return FetchError("network", item_id, detail=str(e))

    if status == 404:
        return FetchError("not_found", item_id)
    if status != 200:
        return FetchError("status", item_id, code=status)

    try:
        data = json.loads(body.decode("utf-8"))
    except ValueError as e:
        return FetchError("bad_json", item_id, detail=str(e))
    if not isinstance(data, dict):
        return FetchError("bad_json", item_id, detail="expected a JSON object")
    ident = data.get("id")
    name = data.get("name")
    price = data.get("priceCents")
    if not _is_int(ident) or not isinstance(name, str) or not _is_int(price):
        return FetchError("bad_json", item_id, detail="missing or malformed fields")
    return Item(id=ident, name=name, price_cents=price)


def fetch_all(base_url: str, ids: list[int], max_parallel: int) -> list[Item | FetchError]:
    """Fetches every item in `ids`, at most `max_parallel` requests at a time.
    The results are in the same order as `ids`."""
    if not ids:
        return []
    workers = max(1, min(max_parallel, len(ids)))
    with ThreadPoolExecutor(max_workers=workers) as pool:
        futures = [pool.submit(_fetch_one, base_url, i) for i in ids]
        return [f.result() for f in futures]
```
