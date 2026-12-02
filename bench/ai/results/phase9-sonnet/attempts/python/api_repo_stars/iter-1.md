```python path=solution.py
import json
import urllib.error
import urllib.parse
import urllib.request
from dataclasses import dataclass


@dataclass(frozen=True)
class RepoStars:
    """A repository's name and star count."""
    name: str
    stars: int


class ApiError(Exception):
    """Why listing repositories failed.

    kind is "not_found" (user is set), "status" (code is set),
    "network" or "bad_json" (detail is set).
    """

    def __init__(self, kind: str, user: str | None = None, code: int | None = None, detail: str | None = None):
        super().__init__(kind, user, code, detail)
        self.kind = kind
        self.user = user
        self.code = code
        self.detail = detail


def top_repos(base_url: str, user: str, limit: int) -> list[RepoStars]:
    """The user's repositories that aren't forks, most stars first, at most `limit` of them."""
    url = f"{base_url}/users/{urllib.parse.quote(user, safe='')}/repos"
    try:
        with urllib.request.urlopen(url, timeout=30) as response:
            status = response.status
            body = response.read()
    except urllib.error.HTTPError as e:
        if e.code == 404:
            raise ApiError("not_found", user=user) from None
        raise ApiError("status", code=e.code) from None
    except (urllib.error.URLError, OSError, ValueError) as e:
        raise ApiError("network", detail=str(e)) from None
    except Exception as e:  # e.g. http.client errors
        raise ApiError("network", detail=str(e)) from None

    if status == 404:
        raise ApiError("not_found", user=user)
    if status != 200:
        raise ApiError("status", code=status)

    try:
        data = json.loads(body.decode("utf-8"))
    except ValueError as e:
        raise ApiError("bad_json", detail=str(e)) from None

    if not isinstance(data, list):
        raise ApiError("bad_json", detail="expected a JSON array")

    repos: list[RepoStars] = []
    for item in data:
        if not isinstance(item, dict):
            raise ApiError("bad_json", detail="expected repository objects")
        name = item.get("name")
        stars = item.get("stargazers_count")
        fork = item.get("fork")
        if (not isinstance(name, str)
                or not isinstance(stars, int) or isinstance(stars, bool)
                or not isinstance(fork, bool)):
            raise ApiError("bad_json", detail="malformed repository object")
        if fork:
            continue
        repos.append(RepoStars(name=name, stars=stars))

    repos.sort(key=lambda r: (-r.stars, r.name))
    return repos[:max(limit, 0)]
```
