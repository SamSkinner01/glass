```glass path=src/solution.gls
use std.http
use std.json

/// An item from the API.
pub struct Item {
    id: Int,
    name: String,
    price_cents: Int as "priceCents",
}

/// Why fetching one item failed.
pub enum FetchError {
    NotFound(id: Int),
    Status(id: Int, code: Int),
    Network(id: Int, detail: String),
    BadJson(id: Int, detail: String),
}

/// Fetches one item.
fn fetch_one(base_url: String, id: Int) -> Result[Item, FetchError] uses net {
    let url = "${base_url}/items/${id}"
    let response = http.get(url).map_err(fn(e) => FetchError.Network(id: id, detail: "${e}"))?
    if response.status == 404 {
        return Err(FetchError.NotFound(id: id))
    }
    if response.status != 200 {
        return Err(FetchError.Status(id: id, code: response.status))
    }
    let item: Item = json.decode(response.body).map_err(fn(e) => FetchError.BadJson(id: id, detail: "${e}"))?
    Ok(item)
}

/// Fetches every item in `ids`, at most `max_parallel` requests at a time.
/// The results are in the same order as `ids`.
pub fn fetch_all(base_url: String, ids: List[Int], max_parallel: Int) -> List[Result[Item, FetchError]] uses net {
    ids.par_map(fn(id) => fetch_one(base_url, id), max_tasks: max_parallel)
}
```
