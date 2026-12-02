# Place an order through a JSON API

Write the Python module `solution.py`. It sends a new order to a shop's JSON API and returns the order the shop created.

## What to implement

```python
from dataclasses import dataclass


@dataclass(frozen=True)
class OrderLine:
    """One line of an order."""
    sku: str
    quantity: int


@dataclass(frozen=True)
class NewOrder:
    """An order to place."""
    customer_id: str
    lines: list[OrderLine]
    gift_note: str | None


@dataclass(frozen=True)
class PlacedOrder:
    """The order the shop created."""
    order_id: str
    status: str
    total_cents: int


class OrderError(Exception):
    """Why placing an order failed.

    kind is "unauthorized", "rejected" (reason is set), "status" (code is set),
    "network" or "bad_json" (detail is set).
    """

    def __init__(self, kind: str, reason: str | None = None, code: int | None = None, detail: str | None = None):
        super().__init__(kind, reason, code, detail)
        self.kind = kind
        self.reason = reason
        self.code = code
        self.detail = detail


def place_order(base_url: str, token: str, order: NewOrder) -> PlacedOrder:
    """Sends `order` to the shop and returns the created order."""
```

Include these classes exactly as shown. Use only the standard library (`urllib.request`, `json`).

## The API

Send `POST {base_url}/orders` (`base_url` has no trailing slash, for example `http://127.0.0.1:8080`) with the header `Authorization: Bearer {token}` and a JSON body whose keys are camelCase:

```json
{"customerId": "c-7", "lines": [{"sku": "A-1", "quantity": 2}, {"sku": "B-9", "quantity": 1}], "giftNote": "Happy birthday!"}
```

- `lines` keeps the order's lines in order. Send exactly these keys and no others.
- `giftNote` holds the note. When `gift_note` is `None`, either send `"giftNote": null` or leave the key out; the shop accepts both.
- The shop compares the parsed JSON, so key order and whitespace don't matter.

The shop answers:

- **201** with the created order: `{"orderId": "o-1001", "status": "pending", "totalCents": 4200, "createdAt": "2026-12-01T09:30:00Z"}`. Return it as `PlacedOrder` (`order_id` from `orderId`, `total_cents` from `totalCents`); ignore other keys.
- **401** when the token is wrong → raise `OrderError("unauthorized")`.
- **422** when the order is invalid, with a body like `{"error": "quantity must be positive", "field": "lines[0].quantity"}` → raise `OrderError("rejected", reason=...)`, where `reason` is the body's `"error"` string.
- Any other status → raise `OrderError("status", code=status)`.

A request that fails without a response → `OrderError("network", detail=...)`. A 201 or 422 response whose body doesn't have the shape above → `OrderError("bad_json", detail=...)`. The `detail` texts are up to you.

The tests run a local mock server and pass its address as `base_url`.
