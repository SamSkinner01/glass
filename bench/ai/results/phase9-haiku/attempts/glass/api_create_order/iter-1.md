```glass path=src/solution.gls
use std.http
use std.json

/// One line of an order.
pub struct OrderLine {
    sku: String,
    quantity: Int,
}

/// An order to place.
pub struct NewOrder {
    customer_id: String,
    lines: List[OrderLine],
    gift_note: Option[String],
}

/// The order the shop created.
pub struct PlacedOrder {
    order_id: String,
    status: String,
    total_cents: Int,
}

/// Why placing an order failed.
pub enum OrderError {
    Unauthorized,
    Rejected(reason: String),
    Status(code: Int),
    Network(detail: String),
    BadJson(detail: String),
}

struct WireLine {
    sku: String,
    quantity: Int,
}

struct WireOrder {
    customer_id: String as "customerId",
    lines: List[WireLine],
    gift_note: Option[String] as "giftNote",
}

struct WireCreated {
    order_id: String as "orderId",
    status: String,
    total_cents: Int as "totalCents",
}

struct WireRejected {
    error: String,
}

/// Sends `order` to the shop and returns the created order.
pub fn place_order(base_url: String, token: String, order: NewOrder) -> Result[PlacedOrder, OrderError] uses net {
    let wire = WireOrder {
        customer_id: order.customer_id,
        lines: order.lines.map(fn(l) => WireLine { sku: l.sku, quantity: l.quantity }),
        gift_note: order.gift_note,
    }
    let body = json.encode(value: wire)
    let headers = ["Authorization": "Bearer ${token}", "Content-Type": "application/json"]
    let resp = http.post(url: "${base_url}/orders", body: body, headers: headers)
        .map_err(fn(e) => OrderError.Network(detail: "${e}"))?
    match resp.status {
        201 => {
            let created: WireCreated = json.decode(text: resp.body)
                .map_err(fn(e) => OrderError.BadJson(detail: "${e}"))?
            Ok(PlacedOrder { order_id: created.order_id, status: created.status, total_cents: created.total_cents })
        },
        401 => Err(OrderError.Unauthorized),
        422 => {
            let rejected: WireRejected = json.decode(text: resp.body)
                .map_err(fn(e) => OrderError.BadJson(detail: "${e}"))?
            Err(OrderError.Rejected(reason: rejected.error))
        },
        code => Err(OrderError.Status(code: code)),
    }
}
```
