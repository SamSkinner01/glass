# Total a paged product catalog

Write the Glass module `src/solution.gls`. It reads every page of a product catalog from a JSON API and summarizes the products that can be bought.

## What to implement

```glass
/// What can be bought from a catalog.
pub struct CatalogSummary {
    count: Int,
    total_cents: Int,
    skus: List[String],
    on_sale: Int,
}

/// Why reading the catalog failed.
pub enum CatalogError {
    Status(code: Int, page: Int),
    Network(detail: String),
    BadJson(page: Int, detail: String),
    BadPaging(page: Int),
}

/// Reads every page of `catalog` and summarizes its in-stock, priced products.
pub fn summarize_catalog(base_url: String, catalog: String) -> Result[CatalogSummary, CatalogError] uses net
```

## The API

`GET {base_url}/catalogs/{catalog}/products?page={n}` returns one page. `base_url` has no trailing slash (for example `http://127.0.0.1:8080`), and pages are numbered from 1. A page looks like this:

```json
{
  "items": [
    {"sku": "LMP-1", "name": "Desk lamp", "price": {"amount": 2499, "currency": "USD"}, "inStock": true, "tags": ["sale"]},
    {"sku": "PEN-4", "name": "Pen", "price": null, "inStock": true}
  ],
  "nextPage": 2
}
```

- `sku` and `name` are always present. `price` is an object with an integer `amount` in cents (always USD), or `null`, or missing. `inStock` is a boolean or missing. `tags` is a list of strings or missing. Items may have other keys; ignore them.
- `nextPage` is the number of the next page to read, or `null` or missing on the last page.

## Rules

- Start at page 1 and keep reading the page named by `nextPage` until a page has no `nextPage`. Pages may be skipped: after a page whose `nextPage` is 3, read page 3 next.
- If a page's `nextPage` is not greater than that page's number, or is greater than 50, stop and return `Err(CatalogError.BadPaging(page: n))`, where `n` is the number of the page that contained it. A `nextPage` of exactly 50 is fine.
- An item is **kept** when `inStock` is `true` and it has a non-null `price`. A missing `inStock` counts as not in stock.
- The summary covers kept items only: `count` is how many there are, `total_cents` is the sum of their `price.amount`, `skus` lists their skus in catalog order (page order, then the order within each page), and `on_sale` is how many of them have the tag `"sale"`.
- Any status other than 200 → `Err(CatalogError.Status(code: status, page: n))` for the page being read. A 200 response whose body doesn't have the shape above → `Err(CatalogError.BadJson(page: n, detail: ...))`. A request that fails without a response → `Err(CatalogError.Network(detail: ...))`. The `detail` text is up to you.

## Capabilities

The function uses `net`. The tests run with `--allow net=127.0.0.1:PORT` for a local mock server and pass its address as `base_url`.
