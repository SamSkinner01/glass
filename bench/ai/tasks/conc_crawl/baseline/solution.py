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


def _fetch_page(base_url, site, id):
    """(title, links), None for a 404, or a CrawlError."""
    try:
        with urllib.request.urlopen(f"{base_url}/sites/{site}/pages/{id}", timeout=30) as resp:
            status, body = resp.status, resp.read()
    except urllib.error.HTTPError as e:
        status, body = e.code, e.read()
    except (urllib.error.URLError, OSError) as e:
        return CrawlError("network", id, detail=str(e))
    if status == 404:
        return None
    if status != 200:
        return CrawlError("status", id, code=status)
    try:
        data = json.loads(body)
        title, links = data["title"], data["links"]
        if not isinstance(title, str) or not isinstance(links, list) or not all(isinstance(x, str) for x in links):
            raise TypeError("not a page")
        return title, links
    except (ValueError, TypeError, KeyError) as e:
        return CrawlError("bad_json", id, detail=str(e))


def crawl(base_url: str, site: str, start: str, max_parallel: int) -> CrawlResult:
    """Crawls `site` breadth-first from page `start`, at most `max_parallel` requests at a time."""
    seen = {start}
    level = [start]
    depth = 0
    pages, broken = [], []
    with ThreadPoolExecutor(max_workers=max_parallel) as pool:
        while level:
            results = list(pool.map(lambda i: _fetch_page(base_url, site, i), level))
            for result in results:
                if isinstance(result, CrawlError):
                    raise result
            nxt = []
            for id, result in zip(level, results):
                if result is None:
                    broken.append(id)
                    continue
                title, links = result
                pages.append(Visited(id=id, title=title, depth=depth))
                for link in links:
                    if link not in seen:
                        seen.add(link)
                        nxt.append(link)
            level = sorted(nxt)
            depth += 1
    return CrawlResult(pages=pages, broken=sorted(broken))
