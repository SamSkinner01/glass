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


def top_repos(base_url: str, user: str, limit: int) -> list[RepoStars]:
    """The user's repositories that aren't forks, most stars first, at most `limit` of them."""
    url = f"{base_url}/users/{user}/repos"
    try:
        with urllib.request.urlopen(url, timeout=30) as resp:
            status, body = resp.status, resp.read()
    except urllib.error.HTTPError as e:
        status, body = e.code, e.read()
    except (urllib.error.URLError, OSError) as e:
        raise ApiError("network", detail=str(e)) from e
    if status == 404:
        raise ApiError("not_found", user=user)
    if status != 200:
        raise ApiError("status", code=status)
    try:
        data = json.loads(body)
        repos = [(r["name"], int(r["stargazers_count"]), bool(r["fork"])) for r in data]
    except (ValueError, TypeError, KeyError) as e:
        raise ApiError("bad_json", detail=str(e)) from e
    if not isinstance(data, list):
        raise ApiError("bad_json", detail="expected an array")
    kept = sorted((r for r in repos if not r[2]), key=lambda r: (-r[1], r[0]))
    return [RepoStars(name, stars) for name, stars, _ in kept[:limit]]
