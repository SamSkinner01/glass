# Top repositories from a JSON API

Write the Glass module `src/solution.gls`. It asks a JSON API for a user's repositories and returns the ones the user wrote themselves, most-starred first.

## What to implement

```glass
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

/// The user's repositories that aren't forks, most stars first, at most `limit` of them.
pub fn top_repos(base_url: String, user: String, limit: Int) -> Result[List[RepoStars], ApiError] uses net
```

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
- Status 404 → `Err(ApiError.NotFound(user: user))`. Any other status except 200 → `Err(ApiError.Status(code: status))`.
- The request itself failing → `Err(ApiError.Network(detail: ...))`. A 200 response whose body isn't an array of repository objects → `Err(ApiError.BadJson(detail: ...))`. The `detail` text is up to you.

## Capabilities

The function uses `net`. The tests run with `--allow net=127.0.0.1:PORT` for a local mock server and pass its address as `base_url`.
