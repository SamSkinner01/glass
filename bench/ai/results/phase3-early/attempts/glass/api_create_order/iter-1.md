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
    customer_id: String as "customerId",
    lines: List[OrderLine],
    gift_note: Option[String] as "giftNote",
}

/// The order the shop created.
pub struct PlacedOrder {
    order_id: String as "orderId",
    status: String,
    total_cents: Int as "totalCents",
}

/// Why placing an order failed.
pub enum OrderError {
    Unauthorized,
    Rejected(reason: String),
    Status(code: Int),
    Network(detail: String),
    BadJson(detail: String),
}

struct Rejection {
    error: String,
}

/// Sends `order` to the shop and returns the created order.
pub fn place_order(base_url: String, token: String, order: NewOrder) -> Result[PlacedOrder, OrderError] uses net {
    let body = json.encode(order)
    let headers = [
        "Authorization": "Bearer ${token}",
        "Content-Type": "application/json",
    ]
    let resp = http.post(url: "${base_url}/orders", body: body, headers: headers)
        .map_err(fn(e) => OrderError.Network(detail: "${e}"))?
    match resp.status {
        201 => {
            let placed: PlacedOrder = json.decode(resp.body)
                .map_err(fn(e) => OrderError.BadJson(detail: "${e}"))?
            Ok(placed)
        },
        401 => Err(OrderError.Unauthorized),
        422 => {
            let rejection: Rejection = json.decode(resp.body)
                .map_err(fn(e) => OrderError.BadJson(detail: "${e}"))?
            Err(OrderError.Rejected(reason: rejection.error))
        },
        code => Err(OrderError.Status(code: code)),
    }
}
```
