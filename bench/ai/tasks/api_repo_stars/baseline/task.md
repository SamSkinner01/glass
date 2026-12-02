# Top repositories from a JSON API

Write the Python module `solution.py`. It asks a JSON API for a user's repositories and returns the ones the user wrote themselves, most-starred first.

## What to implement

```python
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
```

Include `RepoStars` and `ApiError` exactly as shown. Use only the standard library (`urllib.request`, `json`).

## The API

`GET {base_url}/users/{user}/repos` (for example `http://127.0.0.1:8080/users/ada/repos`; `base_url` has no trailing slash) returns a JSON array of objects like this:

```json
{"name": "engine", "stargazers_count": 340, "fork": false, "language": "Rust", "owner": {"login": "ada"}}
```

`language` may be `null` or missing, and objects may have other keys, which you should ignore. `name`, `stargazers_count` and `fork` are always present in a well-formed response.

## Rules

- Drop repositories whose `fork` is `true`.
- Sort by `stargazers_count`, highest first; break ties by `name` in ascending order (plain string comparison).
- Return at most `limit` repositories (`limit` is never negative). `stars` is the `stargazers_count`.
- Status 404 → raise `ApiError("not_found", user=user)`. Any other status except 200 → raise `ApiError("status", code=status)`.
- The request itself failing → `ApiError("network", detail=...)`. A 200 response whose body isn't an array of repository objects → `ApiError("bad_json", detail=...)`. The `detail` text is up to you.

The tests run a local mock server and pass its address as `base_url`.
