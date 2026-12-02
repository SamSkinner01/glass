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
    price: Option[Price],
    in_stock: Option[Bool] as "inStock",
    tags: Option[List[String]],
}

struct Page {
    items: List[Item],
    next_page: Option[Int] as "nextPage",
}

/// Reads every page of `catalog` and summarizes its in-stock, priced products.
pub fn summarize_catalog(base_url: String, catalog: String) -> Result[CatalogSummary, CatalogError] uses net {
    var count = 0
    var total = 0
    var skus: List[String] = []
    var on_sale = 0
    var page_no = 1
    var running = true
    while running {
        let url = "${base_url}/catalogs/${catalog}/products?page=${page_no}"
        let resp = http.get(url).map_err(fn(e) => CatalogError.Network(detail: "${e}"))?
        if resp.status != 200 {
            return Err(CatalogError.Status(code: resp.status, page: page_no))
        }
        let page: Page = json.decode(text: resp.body).map_err(fn(e) => CatalogError.BadJson(page: page_no, detail: "${e}"))?
        for item in page.items {
            if item.in_stock.unwrap_or(false) {
                match item.price {
                    Some(p) => {
                        count += 1
                        total += p.amount
                        skus.push(item.sku)
                        let tags = item.tags.unwrap_or([])
                        if tags.contains("sale") {
                            on_sale += 1
                        }
                    },
                    None => (),
                }
            }
        }
        match page.next_page {
            None => running = false,
            Some(next) => {
                if next <= page_no || next > 50 {
                    return Err(CatalogError.BadPaging(page: page_no))
                }
                page_no = next
            },
        }
    }
    Ok(CatalogSummary { count: count, total_cents: total, skus: skus, on_sale: on_sale })
}
```
