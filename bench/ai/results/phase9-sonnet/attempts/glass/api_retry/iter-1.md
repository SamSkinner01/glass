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

struct JobResult {
    rows: Int,
    file: String,
}

struct Reply {
    id: String,
    state: String,
    result: Option[JobResult],
}

/// Fetches job `id`, making at most `max_attempts` requests.
pub fn fetch_job(base_url: String, id: String, max_attempts: Int) -> Result[Job, JobError] uses net {
    let url = "${base_url}/jobs/${id}"
    var last_status = 0
    for _ in 0..max_attempts {
        match http.get(url) {
            Err(_) => {
                last_status = 0
            },
            Ok(resp) => {
                last_status = resp.status
                if resp.status == 200 {
                    let reply: Reply = json.decode(resp.body)
                        .map_err(fn(e) => JobError.BadJson(detail: "${e}"))?
                    if reply.state == "done" {
                        match reply.result {
                            Some(r) => return Ok(Job { id: reply.id, rows: r.rows, file: r.file }),
                            None => return Err(JobError.BadJson(detail: "done job without a result")),
                        }
                    }
                } else if resp.status == 404 {
                    return Err(JobError.NotFound(id: id))
                } else if resp.status != 429 && resp.status != 503 {
                    return Err(JobError.Status(code: resp.status))
                }
            },
        }
    }
    Err(JobError.GaveUp(attempts: max_attempts, last_status: last_status))
}
```
