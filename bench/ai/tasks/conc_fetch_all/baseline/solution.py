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


def _fetch_one(base_url: str, id: int) -> Item | FetchError:
    try:
        with urllib.request.urlopen(f"{base_url}/items/{id}", timeout=30) as resp:
            status, body = resp.status, resp.read()
    except urllib.error.HTTPError as e:
        status, body = e.code, e.read()
    except (urllib.error.URLError, OSError) as e:
        return FetchError("network", id, detail=str(e))
    if status == 404:
        return FetchError("not_found", id)
    if status != 200:
        return FetchError("status", id, code=status)
    try:
        data = json.loads(body)
        return Item(id=int(data["id"]), name=data["name"], price_cents=int(data["priceCents"]))
    except (ValueError, TypeError, KeyError) as e:
        return FetchError("bad_json", id, detail=str(e))


def fetch_all(base_url: str, ids: list[int], max_parallel: int) -> list[Item | FetchError]:
    """Fetches every item in `ids`, at most `max_parallel` requests at a time.
    The results are in the same order as `ids`."""
    if not ids:
        return []
    with ThreadPoolExecutor(max_workers=max_parallel) as pool:
        return list(pool.map(lambda i: _fetch_one(base_url, i), ids))
