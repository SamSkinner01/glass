# Fetch items in parallel

Write the Python module `solution.py`. It fetches a list of items from a JSON API in parallel, never running more than a given number of requests at once.

## What to implement

```python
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


def fetch_all(base_url: str, ids: list[int], max_parallel: int) -> list[Item | FetchError]:
    """Fetches every item in `ids`, at most `max_parallel` requests at a time.
    The results are in the same order as `ids`."""
```

Include `Item` and `FetchError` exactly as shown. `FetchError` is a value returned in the list, not raised. Use only the standard library (`urllib.request`, `json`, `concurrent.futures`).

## The API

`GET {base_url}/items/{id}` (`base_url` has no trailing slash, for example `http://127.0.0.1:8080`) answers 200 with `{"id": 3, "name": "item-3", "priceCents": 399, "tags": ["t"]}`. `price_cents` comes from `priceCents`; ignore keys other than `id`, `name` and `priceCents`. Each request takes the server some time to answer.

## Rules

- Make exactly one request per id. `ids` has no duplicates and may be empty; `max_parallel` is at least 1 and may be larger than `ids`.
- Run the requests concurrently, with **at most `max_parallel` in flight at any moment**.
- The result has one entry per id, in the order of `ids`, whatever order the responses arrive in.
- Per id: 200 → the `Item`; 404 → `FetchError("not_found", id)`; any other status → `FetchError("status", id, code=status)`; a 200 body that isn't an item → `FetchError("bad_json", id, detail=...)`; a request that fails without a response → `FetchError("network", id, detail=...)`. One failing id doesn't affect the others. The `detail` texts are up to you.

The tests check the results and ask the mock server how many requests it received and the most it had in flight at once. They run a local mock server and pass its address as `base_url`.
