# Fetch items in parallel

Write the Glass module `src/solution.gls`. It fetches a list of items from a JSON API in parallel, never running more than a given number of requests at once.

## What to implement

```glass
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

/// Fetches every item in `ids`, at most `max_parallel` requests at a time.
/// The results are in the same order as `ids`.
pub fn fetch_all(base_url: String, ids: List[Int], max_parallel: Int) -> List[Result[Item, FetchError]] uses net
```

## The API

`GET {base_url}/items/{id}` (`base_url` has no trailing slash, for example `http://127.0.0.1:8080`) answers 200 with `{"id": 3, "name": "item-3", "priceCents": 399, "tags": ["t"]}`. Ignore keys other than `id`, `name` and `priceCents`. Each request takes the server some time to answer.

## Rules

- Make exactly one request per id. `ids` has no duplicates and may be empty; `max_parallel` is at least 1 and may be larger than `ids`.
- Run the requests concurrently, with **at most `max_parallel` in flight at any moment**. Use Glass's concurrency (`par_map` with `max_tasks`, or `scope` and `spawn`).
- The result has one entry per id, in the order of `ids`, whatever order the responses arrive in.
- Per id: 200 → `Ok(item)`; 404 → `Err(FetchError.NotFound(id: id))`; any other status → `Err(FetchError.Status(id: id, code: status))`; a 200 body that isn't an item → `Err(FetchError.BadJson(id: id, detail: ...))`; a request that fails without a response → `Err(FetchError.Network(id: id, detail: ...))`. One failing id doesn't affect the others. The `detail` texts are up to you.

The tests check the results and ask the mock server how many requests it received and the most it had in flight at once.

## Capabilities

The function uses `net`. The tests run with `--allow net=127.0.0.1:PORT` for a local mock server and pass its address as `base_url`.
