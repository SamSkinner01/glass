```glass path=src/solution.gls
use std.http
use std.json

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

struct Price {
    amount: Int,
}

struct Item {
    sku: String,
    name: String,
    price: Option[Price],
    in_stock: Option[Bool] as "inStock",
    tags: List[String] = [],
}

struct Page {
    items: List[Item],
    next_page: Option[Int] as "nextPage",
}

/// Reads every page of `catalog` and summarizes its in-stock, priced products.
pub fn summarize_catalog(base_url: String, catalog: String) -> Result[CatalogSummary, CatalogError] uses net {
    var n = 1
    var count = 0
    var total_cents = 0
    var on_sale = 0
    var skus: List[String] = []
    while true {
        let url = "${base_url}/catalogs/${catalog}/products?page=${n}"
        let resp = http.get(url).map_err(fn(e) => CatalogError.Network(detail: "${e}"))?
        if resp.status != 200 {
            return Err(CatalogError.Status(code: resp.status, page: n))
        }
        let cur = n
        let body: Page = json.decode(resp.body).map_err(fn(e) => CatalogError.BadJson(page: cur, detail: "${e}"))?
        for item in body.items {
            let stocked = item.in_stock.unwrap_or(false)
            if stocked {
                match item.price {
                    Some(p) => {
                        count += 1
                        total_cents += p.amount
                        skus.push(item.sku)
                        if item.tags.contains("sale") {
                            on_sale += 1
                        }
                    },
                    None => {},
                }
            }
        }
        match body.next_page {
            None => break,
            Some(nx) => {
                if nx <= n || nx > 50 {
                    return Err(CatalogError.BadPaging(page: n))
                }
                n = nx
            },
        }
    }
    Ok(CatalogSummary { count, total_cents, skus, on_sale })
}
```
