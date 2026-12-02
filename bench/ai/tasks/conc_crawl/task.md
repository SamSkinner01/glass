# Crawl a site in parallel

Write the Glass module `src/solution.gls`. It crawls a small website served as JSON, breadth-first, fetching the pages of each level in parallel and every page at most once.

## What to implement

```glass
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

/// Crawls `site` breadth-first from page `start`, at most `max_parallel` requests at a time.
pub fn crawl(base_url: String, site: String, start: String, max_parallel: Int) -> Result[CrawlResult, CrawlError] uses net
```

## The API

`GET {base_url}/sites/{site}/pages/{id}` (`base_url` has no trailing slash, for example `http://127.0.0.1:8080`) answers 200 with a page:

```json
{"id": "blog", "title": "Blog", "links": ["post-1", "post-2", "home"], "updated": "2026-11-30"}
```

`title` is a string and `links` is a list of page ids (possibly empty, possibly with duplicates, possibly linking back to pages already seen or to the page itself). Ignore other keys. A link to a page that doesn't exist answers 404. Page ids are URL-safe. Each request takes the server some time to answer.

## Rules

- **Levels.** Level 0 is `[start]`. Level k+1 is every page id linked from a page fetched at level k that hasn't been requested yet at any earlier level or earlier in level k+1, without duplicates, sorted in ascending order (plain string comparison). The crawl ends when a level is empty.
- **Fetching.** Request every page of a level concurrently, with **at most `max_parallel` requests in flight at any moment** (`max_parallel` is at least 1); use Glass's concurrency (`par_map` with `max_tasks`, or `scope` and `spawn`). Finish a level before starting the next. Request each page id at most once in the whole crawl.
- **Result.** `pages` lists every page that answered 200 as `Visited { id, title, depth }`, where `depth` is its level, ordered by level and, within a level, by id. `broken` lists every id that answered 404 (including `start`), sorted, each once. 404s are not errors.
- **Errors.** If any page of a level answers with a status other than 200 or 404, has a body that isn't a page of the shape above, or gets no response, stop after that level and return the error of the failing page with the smallest id in the level: `Err(CrawlError.Status(id: id, code: status))`, `Err(CrawlError.BadJson(id: id, detail: ...))` or `Err(CrawlError.Network(id: id, detail: ...))`. The `detail` texts are up to you.

The tests check the result and ask the mock server how many requests it received and the most it had in flight at once.

## Capabilities

The function uses `net`. The tests run with `--allow net=127.0.0.1:PORT` for a local mock server and pass its address as `base_url`.
