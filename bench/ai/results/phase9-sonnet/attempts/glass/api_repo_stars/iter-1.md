```glass path=src/solution.gls
use std.http
use std.json

/// A repository's name and star count.
pub struct RepoStars {
    name: String,
    stars: Int,
}

/// Why listing repositories failed.
pub enum ApiError {
    NotFound(user: String),
    Status(code: Int),
    Network(detail: String),
    BadJson(detail: String),
}

/// One repository as the API returns it; other keys are ignored.
struct Repo {
    name: String,
    stargazers_count: Int,
    fork: Bool,
}

/// The user's repositories that aren't forks, most stars first, at most `limit` of them.
pub fn top_repos(base_url: String, user: String, limit: Int) -> Result[List[RepoStars], ApiError] uses net {
    let url = "${base_url}/users/${user}/repos"
    let response = http.get(url).map_err(fn(e) => ApiError.Network(detail: "${e}"))?
    if response.status == 404 {
        return Err(ApiError.NotFound(user: user))
    }
    if response.status != 200 {
        return Err(ApiError.Status(code: response.status))
    }
    let repos: List[Repo] = json.decode(response.body).map_err(fn(e) => ApiError.BadJson(detail: "${e}"))?
    let top = repos
        .filter(fn(r) => !r.fork)
        .sorted_by(fn(r) => (-r.stargazers_count, r.name))
        .take(limit)
    Ok(top.map(fn(r) => RepoStars { name: r.name, stars: r.stargazers_count }))
}
```
