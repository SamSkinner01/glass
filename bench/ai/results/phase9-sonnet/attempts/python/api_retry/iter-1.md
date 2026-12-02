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


def _parse(body: bytes, id: str) -> Job | None:
    """Returns the Job when done, None when still running; raises JobError bad_json."""
    try:
        obj = json.loads(body.decode("utf-8"))
        if not isinstance(obj, dict):
            raise ValueError("expected an object")
        state = obj["state"]
        if not isinstance(state, str):
            raise ValueError("state must be a string")
        if state != "done":
            return None
        job_id = obj["id"]
        result = obj["result"]
        if not isinstance(job_id, str):
            raise ValueError("id must be a string")
        if not isinstance(result, dict):
            raise ValueError("result must be an object")
        rows = result["rows"]
        file = result["file"]
        if isinstance(rows, bool) or not isinstance(rows, int):
            raise ValueError("rows must be an integer")
        if not isinstance(file, str):
            raise ValueError("file must be a string")
    except (ValueError, KeyError, TypeError) as e:
        raise JobError("bad_json", detail=str(e)) from None
    return Job(id=job_id, rows=rows, file=file)


def fetch_job(base_url: str, id: str, max_attempts: int) -> Job:
    """Fetches job `id`, making at most `max_attempts` requests."""
    last_status = 0
    for _ in range(max_attempts):
        url = f"{base_url}/jobs/{id}"
        try:
            with urllib.request.urlopen(url) as resp:
                status = resp.status
                body = resp.read()
        except urllib.error.HTTPError as e:
            status = e.code
            body = b""
        except Exception:
            last_status = 0
            continue

        last_status = status
        if status == 200:
            job = _parse(body, id)
            if job is not None:
                return job
            continue
        if status in (429, 503):
            continue
        if status == 404:
            raise JobError("not_found", id=id)
        raise JobError("status", code=status)
    raise JobError("gave_up", attempts=max_attempts, last_status=last_status)
```
