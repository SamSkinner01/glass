# Glass documentation

> **Status: v1, not yet released.** Build `glass` from this repository ([how](EDITORS.md#1-install-glass)). The test suite parses and type-checks the examples in these pages.

Glass is a compiled, statically typed programming language designed to be written by AI models and read, reviewed and written by people.

## Start here

- **[The Glass Guide](guide/README.md):** a step-by-step tutorial, from hello world to a concurrent web server.
- **[Language reference](LANGUAGE.md):** the whole language on one page.
- **[Editor setup](EDITORS.md):** completion, hover, live errors and quick fixes in VS Code, VSCodium and Neovim.
- **[Standard library](STDLIB.md):** every standard library signature. `glass spec` prints this and the language reference for AI models.
- **[Design decisions](DESIGN.md):** every design decision as a short record: what Glass does, why, what it gave up, and what evidence would reopen it.
- **[Design spec](../PROMPT.md):** the full design with its reasoning, plus the implementation plan.

## A taste of Glass

```glass
use std.http
use std.json

/// A repository as the API returns it.
pub struct Repo {
    name: String,
    stars: Int,
}

/// Fetches a user's repositories, most-starred first.
pub fn fetch_repos(user: String) -> Result[List[Repo], String] uses net {
    let resp = http.get("https://api.example.com/users/${user}/repos")
        .map_err(fn(e) => "request failed: ${e}")?
    let repos: List[Repo] = json.decode(resp.body)
        .map_err(fn(e) => "unexpected response: ${e}")?
    Ok(repos.sorted_by(fn(r) => -r.stars))
}

test "most-starred first" for a: Int in 0..1000, b: Int in 0..1000 {
    let repos = [Repo { name: "a", stars: a }, Repo { name: "b", stars: b }]
    let sorted = repos.sorted_by(fn(r) => -r.stars)
    assert(sorted[0].stars >= sorted[1].stars)
}
```

- **`uses net`** in the signature tells you this function talks to the network. It also can't run unless you allow that host.
- **Errors are values** (`Result` and `?`), not exceptions.
- **The test is a property test:** Glass generates the inputs.

## Building this site

```sh
python3 tools/build_docs.py
```

Then open `site/index.html` in a browser. The build needs nothing but Python 3, and it fails if any internal link is broken.
