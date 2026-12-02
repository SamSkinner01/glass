# Add path parameters to the router

The package below is an in-memory HTTP-style router: no networking, just a route table, requests in and responses out. It serves a small API of users and their posts. It is split across twelve modules:

- `src/message.gls`: `Request`, `Response`, `reason(status: Int) -> String` (the reason phrase), and the helpers `text` and `empty`.
- `src/paths.gls`: `parse_target(target: String) -> Result[Target, TargetError]`, which splits a request target into percent-decoded path segments and query arguments, plus `parse_query`, `render_path` and `explain_target`.
- `src/route.gls`: `METHODS`, `Route`, `pattern(route: Route) -> String` and `describe(route: Route) -> String`.
- `src/table.gls`: the route table format: `TableError`, `parse_table(text: String) -> Result[List[Route], TableError]`, `parse_pattern` and `explain(error: TableError) -> String`.
- `src/matcher.gls`: `RouteMatch`, `find_route` and `route_method`.
- `src/context.gls`: `Context`, what a handler gets, with `arg` and `require`.
- `src/store.gls`: the users-and-posts store.
- `src/handlers.gls`: `HANDLERS` and `dispatch`, which runs a handler by name.
- `src/middleware.gls`: `Middleware` (`AccessLog`, `RequireToken`, `DefaultHeader`) with its `before` and `after` steps.
- `src/server.gls`: `Server`, with `Server.new(table: String, middleware: List[Middleware]) -> Result[Server, TableError]`, `handle(var self, request: Request) -> Response`, `listing` and the `log` field.
- `src/render.gls`: `render(response: Response, method: String) -> String`, the response as HTTP/1.1 text.
- `src/main.gls`: a demo entry point.

Today every pattern in a route table is a static path, so the API passes user names and post numbers in the query string (`GET /users/show?name=ada`). Add **path parameters**, so that a table can say `GET /users/:name/posts/:number show_post`, and answer **405 Method Not Allowed** when the path is known but the method isn't.

## What to change

### 1. Patterns with parameters (`src/route.gls`, `src/table.gls`)

Add this enum to `src/route.gls` and change the field `Route.segments` to `List[Segment]`:

```glass
/// One segment of a route's path pattern.
pub enum Segment {
    /// Matches a path segment equal to `text`.
    Static(text: String),
    /// Matches any one path segment and binds it to `name`.
    Param(name: String),
}
```

`pattern(route)` writes a parameter as `:` followed by its name, for example `"/users/:name/posts"` (and `describe`, which uses `pattern`, shows it the same way).

`parse_pattern(text: String) -> Result[List[Segment], String]`: a segment that starts with `:` is a parameter, and the rest of the segment is its name. Segments are still checked from left to right, and the first problem is the reason. A parameter segment is checked only by these two rules (instead of the existing segment rules):

- The name must be a lowercase ASCII letter or `_`, followed by any number of lowercase ASCII letters, digits and `_`. Otherwise the reason is ``"invalid parameter `SEGMENT`"`` with the whole segment, for example ``"invalid parameter `:1d`"`` or ``"invalid parameter `:`"``.
- A name already used by an earlier segment of the same pattern is ``"parameter `id` appears twice"``.

Every other segment becomes `Segment.Static(text: ...)` and is checked exactly as before, so a `:` anywhere other than at the start of a segment is still ``"invalid character `:`"``.

### 2. Duplicate and conflicting routes (`src/table.gls`)

Add two variants to `TableError`:

```glass
    Duplicate(line: Int, method: String, pattern: String, first_line: Int),
    Conflict(line: Int, pattern: String, other: String, other_line: Int),
```

Two patterns have the **same shape** when they have the same number of segments and, at every position, either both segments are parameters (whatever their names) or both are static with the same text.

After a line passes all the existing checks, `parse_table` compares its route with the routes from earlier lines:

1. Take the first earlier route whose pattern has the same shape, whatever its method. If its pattern differs from this line's (so the parameter names differ), the result is `Conflict(line, pattern, other, other_line)`: `pattern` is this line's pattern, and `other` and `other_line` are that earlier route's pattern and line.
2. Otherwise, if an earlier route has the same method and the same pattern, the result is `Duplicate(line, method, pattern, first_line)`, with that earlier route's line as `first_line`.

Patterns in these errors are written as in the table (the same as `pattern(route)`). Lines are still checked from the top, and the first problem in the table is returned. This applies to static routes too: a table that repeats a route, which used to load (the first one won), is now a `Duplicate` error.

`explain` gives:

- ``"line 5: duplicate route `GET /users/:name` (first on line 3)"`` for `Duplicate(line: 5, method: "GET", pattern: "/users/:name", first_line: 3)`;
- ``"line 7: `/users/:id` conflicts with `/users/:name` on line 2"`` for `Conflict(line: 7, pattern: "/users/:id", other: "/users/:name", other_line: 2)`.

### 3. Matching (`src/matcher.gls`)

`RouteMatch` becomes:

```glass
/// The result of looking up a request in the route table.
pub enum RouteMatch {
    Found(route: Route, params: Map[String, String]),
    MethodNotAllowed(allowed: List[String]),
    NotFound,
}
```

`find_route(routes: List[Route], method: String, segments: List[String]) -> RouteMatch` keeps its signature; `segments` are the decoded path segments from `parse_target`.

- A route's pattern **matches** the path when it has as many segments as the path and every static segment equals the path segment at its position. Each parameter binds the path segment at its position, as decoded (so `/users/a%2Fb` binds `name` to `"a/b"`). `params` maps every parameter name of the route to its value; it is `[:]` for a route without parameters.
- The **candidates** are the routes whose pattern matches and whose method is the request's method (HEAD requests are still answered by GET routes, as `route_method` says). If there is a candidate, the result is `Found` for the most specific one: comparing two patterns segment by segment from the left, at the first position where one has a static segment and the other a parameter, the one with the static segment is more specific. Of equally specific candidates (only possible for routes that didn't come from `parse_table`), the one earliest in `routes` wins.
  - For example, with the routes `GET /users/:name`, `DELETE /users/:name` and `GET /users/show`: `GET /users/show` finds the static route, `GET /users/shows` finds `GET /users/:name` with `name` bound to `"shows"`, and `DELETE /users/show` finds `DELETE /users/:name` with `name` bound to `"show"`, because only routes with the request's method compete.
- If there is no candidate but some route's pattern matches, the result is `MethodNotAllowed(allowed)`: the methods of all routes whose pattern matches, plus `"HEAD"` if `"GET"` is among them, each once, sorted alphabetically. Methods are compared exactly as written (a request method `get` is not `GET`).
- If no route's pattern matches, the result is `NotFound`.

### 4. Handlers get the parameters (`src/context.gls`, `src/server.gls`)

`Context` gets a third field, `params: Map[String, String]`: the parameters of the matched route. `Context.arg(name)` returns the path parameter `name` if there is one, and otherwise the query argument `name` as before. The handlers read all their inputs through `arg` and `require`, so they need no change, and a static route such as `GET /users/show` still reads `?name=`. When `find_route` gives `Found(route, params)`, `Server.handle` passes `params` to the handler's context.

### 5. 405 Method Not Allowed (`src/server.gls`, `src/message.gls`)

When `find_route` gives `MethodNotAllowed(allowed)`, `Server.handle` answers with status 405, the headers `content-type: text/plain` and `allow` (the allowed methods joined by `", "`, such as `GET, HEAD, POST`), and the body `"method METHOD not allowed for PATH"`, where PATH is the normalized path as in the 404 body: for example `"method PUT not allowed for /users/ada/posts"`. Like a 404, a 405 runs no `before` step (no route was found, so `RequireToken` doesn't apply), and then every `after` step runs on it as on any other response (so it is logged, and `DefaultHeader` applies).

`reason(405)` is `"Method Not Allowed"`, so `render` writes the status line `HTTP/1.1 405 Method Not Allowed`.

## Everything else

Keep every other behavior and signature as it is; `main` needs no change. The hidden tests call `parse_table`, `explain`, `pattern`, `describe`, `find_route`, `Server.new`, `Server.handle`, `Server.listing`, `Context.arg`, `render`, `reason` and `parse_target`, read `Server.log`, and build `Route`, `Segment`, `Context`, `Request`, `Response`, `Target` and `Middleware` values directly. No capabilities are needed beyond `io`, which `main` already declares.

Reply with every file you change, in full.
