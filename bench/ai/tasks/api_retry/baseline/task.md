# Poll a job with retries

Write the Python module `solution.py`. It asks a JSON API for the result of a background job, retrying while the server is busy or the job is still running, up to a fixed number of attempts.

## What to implement

```python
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


def fetch_job(base_url: str, id: str, max_attempts: int) -> Job:
    """Fetches job `id`, making at most `max_attempts` requests."""
```

Include `Job` and `JobError` exactly as shown. Use only the standard library (`urllib.request`, `json`). `max_attempts` is at least 1.

## The API

`GET {base_url}/jobs/{id}` (`base_url` has no trailing slash, for example `http://127.0.0.1:8080`) answers with status 200 and the job:

```json
{"id": "j-1", "state": "done", "result": {"rows": 42, "file": "exports/j-1.csv"}, "startedAt": "2026-12-01T09:30:00Z"}
```

While the job is still running, `state` is `"running"` and `result` is `null`. When `state` is `"done"`, `result` holds `rows` and `file`, which become the `Job`'s fields along with `id`. Ignore other keys. The server may also answer 429 (too many requests) or 503 (busy).

## Rules

Make one request per attempt, at most `max_attempts` in total, and don't wait between attempts. For each response:

- **200 with `state` `"done"`** → return the `Job`.
- **200 with any other `state`**, **429**, **503**, or a request that fails without a response → the attempt failed; try again if attempts remain.
- **404** → raise `JobError("not_found", id=id)` at once, without retrying.
- **Any other status** → raise `JobError("status", code=status)` at once, without retrying.
- **A 200 body that isn't valid JSON of the shape above**, including a `"done"` job whose `result` is `null` → raise `JobError("bad_json", detail=...)` at once. The `detail` text is up to you.

When every attempt failed, raise `JobError("gave_up", attempts=max_attempts, last_status=s)`, where `s` is the status of the last attempt's response (200 for a job still running), or 0 if the last request got no response.

The tests count the requests your function makes, so don't make extra ones. They run a local mock server and pass its address as `base_url`.
