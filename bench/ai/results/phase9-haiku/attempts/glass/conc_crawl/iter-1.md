```glass path=src/solution.gls
use std.http
use std.json

/// A page the crawl fetched.
pub struct Visited {
    id: String,
    title: String,
    depth: Int,
}

/// What a crawl found.
pub struct CrawlResult {
    pages: List[Visited],
    broken: List[String],
}

/// Why a crawl failed.
pub enum CrawlError {
    Status(id: String, code: Int),
    Network(id: String, detail: String),
    BadJson(id: String, detail: String),
}

struct Page {
    id: String,
    title: String,
    links: List[String],
}

/// Fetches one page. None when the server answers 404.
fn fetch_page(base_url: String, site: String, id: String) -> Result[Option[Page], CrawlError] uses net {
    let url = "${base_url}/sites/${site}/pages/${id}"
    let resp = http.get(url).map_err(fn(e) => CrawlError.Network(id: id, detail: "${e}"))?
    if resp.status == 404 {
        return Ok(None)
    }
    if resp.status != 200 {
        return Err(CrawlError.Status(id: id, code: resp.status))
    }
    let page: Page = json.decode(text: resp.body).map_err(fn(e) => CrawlError.BadJson(id: id, detail: "${e}"))?
    Ok(Some(page))
}

/// Crawls `site` breadth-first from page `start`, at most `max_parallel` requests at a time.
pub fn crawl(base_url: String, site: String, start: String, max_parallel: Int) -> Result[CrawlResult, CrawlError] uses net {
    var pages: List[Visited] = []
    var broken: List[String] = []
    var requested: Set[String] = Set.new()
    requested.insert(start)
    var level: List[String] = [start]
    var depth = 0
    while level.len() > 0 {
        let results = level.par_map(fn(id) => fetch_page(base_url: base_url, site: site, id: id), max_tasks: max_parallel)
        var next_ids: List[String] = []
        for i in 0..level.len() {
            let id = level[i]
            match results[i] {
                Err(e) => return Err(e),
                Ok(None) => broken.push(id),
                Ok(Some(page)) => {
                    pages.push(Visited { id: id, title: page.title, depth: depth })
                    for link in page.links {
                        if !requested.contains(link) {
                            requested.insert(link)
                            next_ids.push(link)
                        }
                    }
                },
            }
        }
        level = next_ids.sorted()
        depth += 1
    }
    Ok(CrawlResult { pages: pages, broken: broken.sorted() })
}
```
