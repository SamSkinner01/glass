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

/// The fields of a repository object that this function reads.
struct Repo {
    name: String,
    stargazers_count: Int,
    fork: Bool,
}

/// The user's repositories that aren't forks, most stars first, at most `limit` of them.
pub fn top_repos(base_url: String, user: String, limit: Int) -> Result[List[RepoStars], ApiError] uses net {
    let url = "${base_url}/users/${user}/repos"
    let resp = http.get(url: url).map_err(fn(e) => ApiError.Network(detail: "${e}"))?
    if resp.status == 404 {
        return Err(ApiError.NotFound(user: user))
    }
    if resp.status != 200 {
        return Err(ApiError.Status(code: resp.status))
    }
    let repos: List[Repo] = json.decode(text: resp.body).map_err(fn(e) => ApiError.BadJson(detail: "${e}"))?
    let kept = repos.filter(fn(r) => !r.fork)
    let ranked = kept.sorted_by(fn(r) => (-r.stargazers_count, r.name))
    Ok(ranked.take(limit).map(fn(r) => RepoStars { name: r.name, stars: r.stargazers_count }))
}
```
