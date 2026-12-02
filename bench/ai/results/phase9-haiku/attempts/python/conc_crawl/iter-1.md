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


def _get(base_url: str, site: str, page_id: str):
    """Returns (status, body, detail). status is None when there was no response."""
    url = f"{base_url}/sites/{site}/pages/{page_id}"
    try:
        with urllib.request.urlopen(url) as resp:
            return resp.status, resp.read(), None
    except urllib.error.HTTPError as e:
        return e.code, None, None
    except (urllib.error.URLError, OSError) as e:
        return None, None, str(e)


def crawl(base_url: str, site: str, start: str, max_parallel: int) -> CrawlResult:
    """Crawls `site` breadth-first from page `start`, at most `max_parallel` requests at a time."""
    requested = {start}
    level = [start]
    depth = 0
    pages: list[Visited] = []
    broken: list[str] = []
    with ThreadPoolExecutor(max_workers=max_parallel) as pool:
        while level:
            level = sorted(level)
            results = list(pool.map(lambda pid: (pid,) + _get(base_url, site, pid), level))
            next_ids: set[str] = set()
            for pid, status, body, detail in results:
                if status == 200:
                    try:
                        page = json.loads(body)
                        title = page["title"]
                        links = page["links"]
                        if not isinstance(title, str) or not isinstance(links, list) \
                                or not all(isinstance(x, str) for x in links):
                            raise ValueError("bad page shape")
                    except (ValueError, KeyError, TypeError):
                        raise CrawlError("bad_json", pid, detail="page does not have the expected shape") from None
                    continue
                if status == 404:
                    continue
                if status is None:
                    raise CrawlError("network", pid, detail=detail)
                raise CrawlError("status", pid, code=status)
            # All pages of this level answered with 200 or 404 at this point.
            for pid, status, body, _ in results:
                if status == 404:
                    broken.append(pid)
                elif status == 200:
                    page = json.loads(body)
                    pages.append(Visited(id=pid, title=page["title"], depth=depth))
                    for link in page["links"]:
                        if link not in requested:
                            next_ids.add(link)
            requested |= next_ids
            level = sorted(next_ids)
            depth += 1
    return CrawlResult(pages=pages, broken=sorted(broken))
```
