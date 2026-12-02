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
    payload = {
        "customerId": order.customer_id,
        "lines": [{"sku": l.sku, "quantity": l.quantity} for l in order.lines],
        "giftNote": order.gift_note,
    }
    data = json.dumps(payload).encode("utf-8")
    req = urllib.request.Request(
        f"{base_url}/orders",
        data=data,
        method="POST",
        headers={
            "Authorization": f"Bearer {token}",
            "Content-Type": "application/json",
            "Accept": "application/json",
        },
    )
    try:
        with urllib.request.urlopen(req) as resp:
            status = resp.status
            body = resp.read()
    except urllib.error.HTTPError as e:
        status = e.code
        try:
            body = e.read()
        except Exception:
            body = b""
    except Exception as e:
        raise OrderError("network", detail=str(e)) from None

    if status == 201:
        try:
            obj = json.loads(body.decode("utf-8"))
            if not isinstance(obj, dict):
                raise ValueError("expected an object")
            order_id = obj["orderId"]
            st = obj["status"]
            total = obj["totalCents"]
            if not isinstance(order_id, str) or not isinstance(st, str):
                raise ValueError("orderId and status must be strings")
            if isinstance(total, bool) or not isinstance(total, int):
                raise ValueError("totalCents must be an integer")
        except (ValueError, KeyError, TypeError) as e:
            raise OrderError("bad_json", detail=str(e)) from None
        return PlacedOrder(order_id=order_id, status=st, total_cents=total)
    if status == 401:
        raise OrderError("unauthorized")
    if status == 422:
        try:
            obj = json.loads(body.decode("utf-8"))
            if not isinstance(obj, dict):
                raise ValueError("expected an object")
            reason = obj["error"]
            if not isinstance(reason, str):
                raise ValueError("error must be a string")
        except (ValueError, KeyError, TypeError) as e:
            raise OrderError("bad_json", detail=str(e)) from None
        raise OrderError("rejected", reason=reason)
    raise OrderError("status", code=status)
```
