# Add path parameters to the router

The package below is an in-memory HTTP-style router: no networking, just a route table, requests in and responses out. It serves a small API of users and their posts. It is split across twelve modules:

- `message.py`: the `Request` and `Response` dataclasses, `reason(status) -> str` (the reason phrase), and the helpers `text` and `empty`.
- `paths.py`: `parse_target(target) -> Target`, which splits a request target into percent-decoded path segments and query arguments and raises `TargetError`, plus `parse_query`, `render_path` and `explain_target`.
- `route.py`: `METHODS`, the `Route` dataclass, `pattern(route) -> str` and `describe(route) -> str`.
- `table.py`: the route table format: the `TableError` exception, `parse_table(text) -> list[Route]` (raises `TableError`), `parse_pattern` and `explain(error) -> str`.
- `matcher.py`: the match results, `find_route` and `route_method`.
- `context.py`: `Context`, what a handler gets, with `arg` and `require`.
- `store.py`: the users-and-posts store.
- `handlers.py`: `HANDLERS` and `dispatch`, which runs a handler by name.
- `middleware.py`: the middleware dataclasses `AccessLog`, `RequireToken`, `DefaultHeader`, with their `before` and `after` steps.
- `server.py`: `Server(table, middleware)` (raises `TableError`), with `handle(request) -> Response`, `listing()` and the `log` attribute.
- `render.py`: `render(response, method) -> str`, the response as HTTP/1.1 text.
- `main.py`: a demo entry point.

Today every pattern in a route table is a static path, so the API passes user names and post numbers in the query string (`GET /users/show?name=ada`). Add **path parameters**, so that a table can say `GET /users/:name/posts/:number show_post`, and answer **405 Method Not Allowed** when the path is known but the method isn't.

## What to change

### 1. Patterns with parameters (`route.py`, `table.py`)

Add these to `route.py` and change `Route.segments` to a `list[Segment]`:

```python
@dataclass(frozen=True)
class Static:
    """A pattern segment that matches a path segment equal to `text`."""
    text: str


@dataclass(frozen=True)
class Param:
    """A pattern segment that matches any one path segment and binds it to `name`."""
    name: str


# One segment of a route's path pattern.
Segment = Static | Param
```

`pattern(route)` writes a parameter as `:` followed by its name, for example `"/users/:name/posts"` (and `describe`, which uses `pattern`, shows it the same way).

`parse_pattern(text) -> list[Segment]`: a segment that starts with `:` is a parameter, and the rest of the segment is its name. Segments are still checked from left to right, and the first problem is raised as the `ValueError` reason. A parameter segment is checked only by these two rules (instead of the existing segment rules):

- The name must be a lowercase ASCII letter or `_`, followed by any number of lowercase ASCII letters, digits and `_`. Otherwise the reason is ``"invalid parameter `SEGMENT`"`` with the whole segment, for example ``"invalid parameter `:1d`"`` or ``"invalid parameter `:`"``.
- A name already used by an earlier segment of the same pattern is ``"parameter `id` appears twice"``.

Every other segment becomes `Static(text=...)` and is checked exactly as before, so a `:` anywhere other than at the start of a segment is still ``"invalid character `:`"``.

### 2. Duplicate and conflicting routes (`table.py`)

Add two `TableError` kinds, with these details:

- `"duplicate"`: `method`, `pattern`, `first_line`, raised as `TableError("duplicate", line, method=..., pattern=..., first_line=...)`;
- `"conflict"`: `pattern`, `other`, `other_line`, raised as `TableError("conflict", line, pattern=..., other=..., other_line=...)`.

Two patterns have the **same shape** when they have the same number of segments and, at every position, either both segments are parameters (whatever their names) or both are static with the same text.

After a line passes all the existing checks, `parse_table` compares its route with the routes from earlier lines:

1. Take the first earlier route whose pattern has the same shape, whatever its method. If its pattern differs from this line's (so the parameter names differ), raise a `"conflict"`: `pattern` is this line's pattern, and `other` and `other_line` are that earlier route's pattern and line.
2. Otherwise, if an earlier route has the same method and the same pattern, raise a `"duplicate"`, with that earlier route's line as `first_line`.

Patterns in these errors are written as in the table (the same as `pattern(route)`). Lines are still checked from the top, and the first problem in the table is raised. This applies to static routes too: a table that repeats a route, which used to load (the first one won), now raises a `"duplicate"`.

`explain` gives:

- ``"line 5: duplicate route `GET /users/:name` (first on line 3)"`` for `TableError("duplicate", 5, method="GET", pattern="/users/:name", first_line=3)`;
- ``"line 7: `/users/:id` conflicts with `/users/:name` on line 2"`` for `TableError("conflict", 7, pattern="/users/:id", other="/users/:name", other_line=2)`.

### 3. Matching (`matcher.py`)

The match results become:

```python
@dataclass(frozen=True)
class Found:
    route: Route
    params: dict[str, str]


@dataclass(frozen=True)
class MethodNotAllowed:
    allowed: list[str]


@dataclass(frozen=True)
class NotFound:
    pass


# The result of looking up a request in the route table.
RouteMatch = Found | MethodNotAllowed | NotFound
```

`find_route(routes, method, segments) -> RouteMatch` keeps its signature; `segments` are the decoded path segments from `parse_target`.

- A route's pattern **matches** the path when it has as many segments as the path and every static segment equals the path segment at its position. Each parameter binds the path segment at its position, as decoded (so `/users/a%2Fb` binds `name` to `"a/b"`). `params` maps every parameter name of the route to its value; it is `{}` for a route without parameters.
- The **candidates** are the routes whose pattern matches and whose method is the request's method (HEAD requests are still answered by GET routes, as `route_method` says). If there is a candidate, the result is `Found` for the most specific one: comparing two patterns segment by segment from the left, at the first position where one has a static segment and the other a parameter, the one with the static segment is more specific. Of equally specific candidates (only possible for routes that didn't come from `parse_table`), the one earliest in `routes` wins.
  - For example, with the routes `GET /users/:name`, `DELETE /users/:name` and `GET /users/show`: `GET /users/show` finds the static route, `GET /users/shows` finds `GET /users/:name` with `name` bound to `"shows"`, and `DELETE /users/show` finds `DELETE /users/:name` with `name` bound to `"show"`, because only routes with the request's method compete.
- If there is no candidate but some route's pattern matches, the result is `MethodNotAllowed(allowed)`: the methods of all routes whose pattern matches, plus `"HEAD"` if `"GET"` is among them, each once, sorted alphabetically. Methods are compared exactly as written (a request method `get` is not `GET`).
- If no route's pattern matches, the result is `NotFound()`.

### 4. Handlers get the parameters (`context.py`, `server.py`)

`Context` gets a third field, `params: dict[str, str]`: the parameters of the matched route. `Context.arg(name)` returns the path parameter `name` if there is one, and otherwise the query argument `name` as before. The handlers read all their inputs through `arg` and `require`, so they need no change, and a static route such as `GET /users/show` still reads `?name=`. When `find_route` gives `Found(route, params)`, `Server.handle` passes `params` to the handler's context.

### 5. 405 Method Not Allowed (`server.py`, `message.py`)

When `find_route` gives `MethodNotAllowed(allowed)`, `Server.handle` answers with status 405, the headers `content-type: text/plain` and `allow` (the allowed methods joined by `", "`, such as `GET, HEAD, POST`), and the body `"method METHOD not allowed for PATH"`, where PATH is the normalized path as in the 404 body: for example `"method PUT not allowed for /users/ada/posts"`. Like a 404, a 405 runs no `before` step (no route was found, so `RequireToken` doesn't apply), and then every `after` step runs on it as on any other response (so it is logged, and `DefaultHeader` applies).

`reason(405)` is `"Method Not Allowed"`, so `render` writes the status line `HTTP/1.1 405 Method Not Allowed`.

## Everything else

Keep every other behavior and signature as it is; `main.py` needs no change. The hidden tests call `parse_table`, `explain`, `pattern`, `describe`, `find_route`, `Server(...)`, `Server.handle`, `Server.listing`, `Context.arg`, `render`, `reason` and `parse_target`, read `Server.log` and the `kind`, `line` and `details` of a `TableError`, and import `Context` from `context`; `Found`, `MethodNotAllowed`, `NotFound` from `matcher`; `Request`, `Response` from `message`; `AccessLog`, `DefaultHeader`, `RequireToken` from `middleware`; `Target`, `TargetError` from `paths`; `Param`, `Route`, `Static` from `route`; `Server` from `server`; and `TableError` from `table`.

Reply with every file you change, in full.
