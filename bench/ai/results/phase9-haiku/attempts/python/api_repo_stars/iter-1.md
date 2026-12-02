```python path=solution.py
import json
import urllib.error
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


def _is_int(value) -> bool:
    return isinstance(value, int) and not isinstance(value, bool)


def top_repos(base_url: str, user: str, limit: int) -> list[RepoStars]:
    """The user's repositories that aren't forks, most stars first, at most `limit` of them."""
    url = f"{base_url}/users/{user}/repos"
    try:
        with urllib.request.urlopen(url) as resp:
            status = resp.status
            raw = resp.read()
    except urllib.error.HTTPError as e:
        if e.code == 404:
            raise ApiError("not_found", user=user) from None
        raise ApiError("status", code=e.code) from None
    except (urllib.error.URLError, OSError) as e:
        raise ApiError("network", detail=str(e)) from None
    if status != 200:
        raise ApiError("status", code=status)
    try:
        data = json.loads(raw)
    except ValueError as e:
        raise ApiError("bad_json", detail=f"invalid JSON: {e}") from None
    if not isinstance(data, list):
        raise ApiError("bad_json", detail="expected an array")
    repos = []
    for obj in data:
        if not isinstance(obj, dict) or not isinstance(obj.get("name"), str) \
                or not _is_int(obj.get("stargazers_count")) or not isinstance(obj.get("fork"), bool):
            raise ApiError("bad_json", detail="not a repository object")
        if obj["fork"]:
            continue
        repos.append(RepoStars(name=obj["name"], stars=obj["stargazers_count"]))
    repos.sort(key=lambda r: (-r.stars, r.name))
    return repos[:limit]
```
