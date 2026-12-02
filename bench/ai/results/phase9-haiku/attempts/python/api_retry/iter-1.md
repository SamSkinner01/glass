```python path=solution.py
import json
import urllib.error
import urllib.request
from dataclasses import dataclass


@dataclass(frozen=True)
class Job:
    """A finished job."""
    id: str
    rows: int
    file: str


class JobError(Exception):
    """Why fetching the job failed.

    kind is "not_found" (id is set), "status" (code is set),
    "gave_up" (attempts and last_status are set) or "bad_json" (detail is set).
    """

    def __init__(self, kind: str, id: str | None = None, code: int | None = None,
                 attempts: int | None = None, last_status: int | None = None, detail: str | None = None):
        super().__init__(kind, id, code, attempts, last_status, detail)
        self.kind = kind
        self.id = id
        self.code = code
        self.attempts = attempts
        self.last_status = last_status
        self.detail = detail


def _is_int(value) -> bool:
    return isinstance(value, int) and not isinstance(value, bool)


def fetch_job(base_url: str, id: str, max_attempts: int) -> Job:
    """Fetches job `id`, making at most `max_attempts` requests."""
    url = f"{base_url}/jobs/{id}"
    last_status = 0
    for _ in range(max_attempts):
        try:
            with urllib.request.urlopen(url) as resp:
                status = resp.status
                raw = resp.read()
        except urllib.error.HTTPError as e:
            status = e.code
            raw = b""
        except (urllib.error.URLError, OSError):
            last_status = 0
            continue

        if status == 404:
            raise JobError("not_found", id=id)
        if status == 200:
            try:
                body = json.loads(raw)
            except ValueError as e:
                raise JobError("bad_json", detail=f"invalid JSON: {e}") from None
            if not isinstance(body, dict) or not isinstance(body.get("state"), str):
                raise JobError("bad_json", detail="missing state")
            if body["state"] == "done":
                result = body.get("result")
                if not isinstance(result, dict) or not _is_int(result.get("rows")) \
                        or not isinstance(result.get("file"), str):
                    raise JobError("bad_json", detail="done job without a valid result")
                return Job(id=str(body.get("id", id)), rows=result["rows"], file=result["file"])
            last_status = 200
            continue
        if status in (429, 503):
            last_status = status
            continue
        raise JobError("status", code=status)
    raise JobError("gave_up", attempts=max_attempts, last_status=last_status)
```
