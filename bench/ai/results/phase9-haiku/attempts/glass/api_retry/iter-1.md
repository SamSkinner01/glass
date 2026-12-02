```glass path=src/solution.gls
use std.http
use std.json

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

struct WireResult {
    rows: Int,
    file: String,
}

struct WireJob {
    id: String,
    state: String,
    result: Option[WireResult],
}

fn finished(wire: WireJob) -> Result[Job, JobError] {
    match wire.result {
        Some(r) => Ok(Job { id: wire.id, rows: r.rows, file: r.file }),
        None => Err(JobError.BadJson(detail: "job ${wire.id} is done but has no result")),
    }
}

/// Fetches job `id`, making at most `max_attempts` requests.
pub fn fetch_job(base_url: String, id: String, max_attempts: Int) -> Result[Job, JobError] uses net {
    var attempts = 0
    var last_status = 0
    while attempts < max_attempts {
        attempts += 1
        match http.get(url: "${base_url}/jobs/${id}") {
            Err(_) => {
                last_status = 0
            },
            Ok(resp) => {
                last_status = resp.status
                if resp.status == 404 {
                    return Err(JobError.NotFound(id: id))
                }
                if resp.status == 200 {
                    let wire: WireJob = json.decode(text: resp.body)
                        .map_err(fn(e) => JobError.BadJson(detail: "${e}"))?
                    if wire.state == "done" {
                        return finished(wire)
                    }
                } else if resp.status != 429 && resp.status != 503 {
                    return Err(JobError.Status(code: resp.status))
                }
            },
        }
    }
    Err(JobError.GaveUp(attempts: max_attempts, last_status: last_status))
}
```
