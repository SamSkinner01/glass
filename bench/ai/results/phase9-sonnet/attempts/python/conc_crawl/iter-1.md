```python path=solution.py
import json
import urllib.error
import urllib.request
from concurrent.futures import ThreadPoolExecutor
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


def _fetch(base_url: str, site: str, page_id: str):
    """Returns ("ok", title, links), ("missing",) or ("error", CrawlError)."""
    url = f"{base_url}/sites/{site}/pages/{page_id}"
    try:
        with urllib.request.urlopen(url, timeout=30) as resp:
            status = resp.status
            body = resp.read()
    except urllib.error.HTTPError as e:
        if e.code == 404:
            return ("missing",)
        return ("error", CrawlError("status", page_id, code=e.code))
    except (urllib.error.URLError, OSError, ValueError) as e:
        return ("error", CrawlError("network", page_id, detail=str(e)))
    except Exception as e:  # e.g. http.client errors
        return ("error", CrawlError("network", page_id, detail=str(e)))
    if status == 404:
        return ("missing",)
    if status != 200:
        return ("error", CrawlError("status", page_id, code=status))
    try:
        data = json.loads(body.decode("utf-8"))
        if not isinstance(data, dict):
            raise ValueError("page is not an object")
        title = data.get("title")
        links = data.get("links")
        if not isinstance(title, str):
            raise ValueError("bad title")
        if not isinstance(links, list) or not all(isinstance(x, str) for x in links):
            raise ValueError("bad links")
    except (ValueError, UnicodeDecodeError) as e:
        return ("error", CrawlError("bad_json", page_id, detail=str(e)))
    return ("ok", title, links)


def crawl(base_url: str, site: str, start: str, max_parallel: int) -> CrawlResult:
    """Crawls `site` breadth-first from page `start`, at most `max_parallel` requests at a time."""
    requested = {start}
    level = [start]
    depth = 0
    pages: list[Visited] = []
    broken: list[str] = []
    workers = max(1, max_parallel)
    with ThreadPoolExecutor(max_workers=workers) as pool:
        while level:
            results = list(pool.map(lambda pid: _fetch(base_url, site, pid), level))
            errors = [(pid, r[1]) for pid, r in zip(level, results) if r[0] == "error"]
            if errors:
                errors.sort(key=lambda x: x[0])
                raise errors[0][1]
            discovered = set()
            for pid, r in zip(level, results):
                if r[0] == "missing":
                    broken.append(pid)
                else:
                    pages.append(Visited(id=pid, title=r[1], depth=depth))
                    for link in r[2]:
                        if link not in requested:
                            discovered.add(link)
            requested |= discovered
            level = sorted(discovered)
            depth += 1
    broken.sort()
    return CrawlResult(pages=pages, broken=broken)
```
