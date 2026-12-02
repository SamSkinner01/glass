# Crawl a site in parallel

Write the Python module `solution.py`. It crawls a small website served as JSON, breadth-first, fetching the pages of each level in parallel and every page at most once.

## What to implement

```python
from dataclasses import dataclass


@dataclass(frozen=True)
class Visited:
    """A page the crawl fetched."""
    id: str
    title: str
    depth: int


@dataclass(frozen=True)
class CrawlResult:
    """What a crawl found."""
    pages: list[Visited]
    broken: list[str]


class CrawlError(Exception):
    """Why a crawl failed.

    kind is "status" (id and code are set), "network" or "bad_json" (id and detail are set).
    """

    def __init__(self, kind: str, id: str, code: int | None = None, detail: str | None = None):
        super().__init__(kind, id, code, detail)
        self.kind = kind
        self.id = id
        self.code = code
        self.detail = detail


def crawl(base_url: str, site: str, start: str, max_parallel: int) -> CrawlResult:
    """Crawls `site` breadth-first from page `start`, at most `max_parallel` requests at a time."""
```

Include these classes exactly as shown. Use only the standard library (`urllib.request`, `json`, `concurrent.futures`).

## The API

`GET {base_url}/sites/{site}/pages/{id}` (`base_url` has no trailing slash, for example `http://127.0.0.1:8080`) answers 200 with a page:

```json
{"id": "blog", "title": "Blog", "links": ["post-1", "post-2", "home"], "updated": "2026-11-30"}
```

`title` is a string and `links` is a list of page ids (possibly empty, possibly with duplicates, possibly linking back to pages already seen or to the page itself). Ignore other keys. A link to a page that doesn't exist answers 404. Page ids are URL-safe. Each request takes the server some time to answer.

## Rules

- **Levels.** Level 0 is `[start]`. Level k+1 is every page id linked from a page fetched at level k that hasn't been requested yet at any earlier level or earlier in level k+1, without duplicates, sorted in ascending order (plain string comparison). The crawl ends when a level is empty.
- **Fetching.** Request every page of a level concurrently, with **at most `max_parallel` requests in flight at any moment** (`max_parallel` is at least 1). Finish a level before starting the next. Request each page id at most once in the whole crawl.
- **Result.** `pages` lists every page that answered 200 as `Visited(id, title, depth)`, where `depth` is its level, ordered by level and, within a level, by id. `broken` lists every id that answered 404 (including `start`), sorted, each once. 404s are not errors.
- **Errors.** If any page of a level answers with a status other than 200 or 404, has a body that isn't a page of the shape above, or gets no response, stop after that level and raise the error of the failing page with the smallest id in the level: `CrawlError("status", id, code=status)`, `CrawlError("bad_json", id, detail=...)` or `CrawlError("network", id, detail=...)`. The `detail` texts are up to you.

The tests check the result and ask the mock server how many requests it received and the most it had in flight at once. They run a local mock server and pass its address as `base_url`.
