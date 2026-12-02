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

struct PageBody {
    title: String,
    links: List[String],
}

enum Fetched {
    Found(title: String, links: List[String]),
    Missing,
    Failed(error: CrawlError),
}

fn fetch(base_url: String, site: String, id: String) -> Fetched uses net {
    let url = "${base_url}/sites/${site}/pages/${id}"
    match http.get(url) {
        Err(e) => Fetched.Failed(error: CrawlError.Network(id: id, detail: "${e}")),
        Ok(resp) => {
            if resp.status == 404 {
                Fetched.Missing
            } else if resp.status != 200 {
                Fetched.Failed(error: CrawlError.Status(id: id, code: resp.status))
            } else {
                let decoded: Result[PageBody, json.JsonError] = json.decode(resp.body)
                match decoded {
                    Ok(p) => Fetched.Found(title: p.title, links: p.links),
                    Err(e) => Fetched.Failed(error: CrawlError.BadJson(id: id, detail: "${e}")),
                }
            }
        },
    }
}

/// Crawls `site` breadth-first from page `start`, at most `max_parallel` requests at a time.
pub fn crawl(base_url: String, site: String, start: String, max_parallel: Int) -> Result[CrawlResult, CrawlError] uses net {
    var seen: Set[String] = Set.from([start])
    var level: List[String] = [start]
    var depth = 0
    var pages: List[Visited] = []
    var broken: List[String] = []
    while !level.is_empty() {
        let results = level.par_map(fn(id) => fetch(base_url: base_url, site: site, id: id), max_tasks: max_parallel)
        for r in results {
            match r {
                Fetched.Failed(error) => return Err(error),
                Fetched.Found(..) => {},
                Fetched.Missing => {},
            }
        }
        var next: List[String] = []
        for (id, r) in level.zip(results) {
            match r {
                Fetched.Found(title, links) => {
                    pages.push(Visited { id, title, depth })
                    for l in links {
                        if !seen.contains(l) {
                            seen.insert(l)
                            next.push(l)
                        }
                    }
                },
                Fetched.Missing => broken.push(id),
                Fetched.Failed(..) => {},
            }
        }
        level = next.sorted()
        depth += 1
    }
    Ok(CrawlResult { pages, broken: broken.sorted() })
}
```
