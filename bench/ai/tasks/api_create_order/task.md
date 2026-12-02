# Place an order through a JSON API

Write the Glass module `src/solution.gls`. It sends a new order to a shop's JSON API and returns the order the shop created.

## What to implement

```glass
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

/// Sends `order` to the shop and returns the created order.
pub fn place_order(base_url: String, token: String, order: NewOrder) -> Result[PlacedOrder, OrderError] uses net
```

Keep these field names and types. You may add wire names (`as "..."`) to the fields, and add private types of your own.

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
- **401** when the token is wrong → `Err(OrderError.Unauthorized)`.
- **422** when the order is invalid, with a body like `{"error": "quantity must be positive", "field": "lines[0].quantity"}` → `Err(OrderError.Rejected(reason: ...))`, where `reason` is the body's `"error"` string.
- Any other status → `Err(OrderError.Status(code: status))`.

A request that fails without a response → `Err(OrderError.Network(detail: ...))`. A 201 or 422 response whose body doesn't have the shape above → `Err(OrderError.BadJson(detail: ...))`. The `detail` texts are up to you.

## Capabilities

The function uses `net`. The tests run with `--allow net=127.0.0.1:PORT` for a local mock server and pass its address as `base_url`.
