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
        "lines": [{"sku": line.sku, "quantity": line.quantity} for line in order.lines],
        "giftNote": order.gift_note,
    }
    req = urllib.request.Request(
        f"{base_url}/orders",
        data=json.dumps(payload).encode("utf-8"),
        headers={"Authorization": f"Bearer {token}", "Content-Type": "application/json"},
        method="POST",
    )
    try:
        with urllib.request.urlopen(req, timeout=30) as resp:
            status, body = resp.status, resp.read()
    except urllib.error.HTTPError as e:
        status, body = e.code, e.read()
    except (urllib.error.URLError, OSError) as e:
        raise OrderError("network", detail=str(e)) from e
    if status == 401:
        raise OrderError("unauthorized")
    if status not in (201, 422):
        raise OrderError("status", code=status)
    try:
        data = json.loads(body)
        if status == 422:
            reason = data["error"]
            if not isinstance(reason, str):
                raise TypeError("error is not a string")
        else:
            placed = PlacedOrder(order_id=data["orderId"], status=data["status"], total_cents=int(data["totalCents"]))
    except (ValueError, TypeError, KeyError) as e:
        raise OrderError("bad_json", detail=str(e)) from e
    if status == 422:
        raise OrderError("rejected", reason=reason)
    return placed
