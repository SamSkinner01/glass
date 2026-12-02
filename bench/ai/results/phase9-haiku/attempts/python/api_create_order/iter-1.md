```python path=solution.py
import json
import urllib.error
import urllib.request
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
    body = {
        "customerId": order.customer_id,
        "lines": [{"sku": line.sku, "quantity": line.quantity} for line in order.lines],
        "giftNote": order.gift_note,
    }
    data = json.dumps(body).encode("utf-8")
    req = urllib.request.Request(
        f"{base_url}/orders",
        data=data,
        method="POST",
        headers={"Authorization": f"Bearer {token}", "Content-Type": "application/json"},
    )
    try:
        with urllib.request.urlopen(req) as resp:
            status = resp.status
            raw = resp.read()
    except urllib.error.HTTPError as e:
        status = e.code
        raw = e.read()
    except (urllib.error.URLError, OSError) as e:
        raise OrderError("network", detail=str(e)) from None

    if status == 401:
        raise OrderError("unauthorized")
    if status == 201:
        try:
            obj = json.loads(raw)
            order_id = obj["orderId"]
            status_text = obj["status"]
            total = obj["totalCents"]
        except (ValueError, KeyError, TypeError) as e:
            raise OrderError("bad_json", detail=f"bad 201 body: {e}") from None
        if not isinstance(order_id, str) or not isinstance(status_text, str) \
                or not isinstance(total, int) or isinstance(total, bool):
            raise OrderError("bad_json", detail="bad 201 body types")
        return PlacedOrder(order_id=order_id, status=status_text, total_cents=total)
    if status == 422:
        try:
            obj = json.loads(raw)
            reason = obj["error"]
        except (ValueError, KeyError, TypeError) as e:
            raise OrderError("bad_json", detail=f"bad 422 body: {e}") from None
        if not isinstance(reason, str):
            raise OrderError("bad_json", detail="bad 422 body types")
        raise OrderError("rejected", reason=reason)
    raise OrderError("status", code=status)
```
