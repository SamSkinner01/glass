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


def fetch_job(base_url: str, id: str, max_attempts: int) -> Job:
    """Fetches job `id`, making at most `max_attempts` requests."""
    last_status = 0
    for _ in range(max_attempts):
        try:
            with urllib.request.urlopen(f"{base_url}/jobs/{id}", timeout=30) as resp:
                status, body = resp.status, resp.read()
        except urllib.error.HTTPError as e:
            status, body = e.code, e.read()
        except (urllib.error.URLError, OSError):
            last_status = 0
            continue
        last_status = status
        if status == 200:
            try:
                data = json.loads(body)
                state = data["state"]
                if state == "done":
                    result = data["result"]
                    return Job(id=data["id"], rows=int(result["rows"]), file=result["file"])
            except (ValueError, TypeError, KeyError) as e:
                raise JobError("bad_json", detail=str(e)) from e
        elif status == 404:
            raise JobError("not_found", id=id)
        elif status not in (429, 503):
            raise JobError("status", code=status)
    raise JobError("gave_up", attempts=max_attempts, last_status=last_status)
