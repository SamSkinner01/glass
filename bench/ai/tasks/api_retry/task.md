# Poll a job with retries

Write the Glass module `src/solution.gls`. It asks a JSON API for the result of a background job, retrying while the server is busy or the job is still running, up to a fixed number of attempts.

## What to implement

```glass
/// A finished job.
pub struct Job {
    id: String,
    rows: Int,
    file: String,
}

/// Why fetching the job failed.
pub enum JobError {
    NotFound(id: String),
    Status(code: Int),
    GaveUp(attempts: Int, last_status: Int),
    BadJson(detail: String),
}

/// Fetches job `id`, making at most `max_attempts` requests.
pub fn fetch_job(base_url: String, id: String, max_attempts: Int) -> Result[Job, JobError] uses net
```

`max_attempts` is at least 1.

## The API

`GET {base_url}/jobs/{id}` (`base_url` has no trailing slash, for example `http://127.0.0.1:8080`) answers with status 200 and the job:

```json
{"id": "j-1", "state": "done", "result": {"rows": 42, "file": "exports/j-1.csv"}, "startedAt": "2026-12-01T09:30:00Z"}
```

While the job is still running, `state` is `"running"` and `result` is `null`. When `state` is `"done"`, `result` holds `rows` and `file`, which become the `Job`'s fields along with `id`. Ignore other keys. The server may also answer 429 (too many requests) or 503 (busy).

## Rules

Make one request per attempt, at most `max_attempts` in total, and don't wait between attempts. For each response:

- **200 with `state` `"done"`** → return `Ok(job)`.
- **200 with any other `state`**, **429**, **503**, or a request that fails without a response → the attempt failed; try again if attempts remain.
- **404** → `Err(JobError.NotFound(id: id))` at once, without retrying.
- **Any other status** → `Err(JobError.Status(code: status))` at once, without retrying.
- **A 200 body that isn't valid JSON of the shape above**, including a `"done"` job whose `result` is `null` → `Err(JobError.BadJson(detail: ...))` at once. The `detail` text is up to you.

When every attempt failed, return `Err(JobError.GaveUp(attempts: max_attempts, last_status: s))`, where `s` is the status of the last attempt's response (200 for a job still running), or 0 if the last request got no response.

The tests count the requests your function makes, so don't make extra ones.

## Capabilities

The function uses `net`. The tests run with `--allow net=127.0.0.1:PORT` for a local mock server and pass its address as `base_url`.
