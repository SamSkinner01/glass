```python path=route.py
from dataclasses import dataclass

# The methods a route table may use, in alphabetical order. HEAD requests are answered by GET routes.
METHODS = ["DELETE", "GET", "PATCH", "POST", "PUT"]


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


@dataclass
class Route:
    """One route from the route table.

    segments: the path pattern's segments: "/users/:name" is [Static("users"), Param("name")], "/" is [].
    handler: the name of the handler that answers it (see handlers.HANDLERS).
    auth: whether the route is marked `auth` (see middleware.RequireToken).
    line: the table line the route was read from, counting from 1.
    """
    method: str
    segments: list[Segment]
    handler: str
    auth: bool
    line: int


def _segment_text(segment: Segment) -> str:
    if isinstance(segment, Param):
        return ":" + segment.name
    return segment.text


def pattern(route: Route) -> str:
    """The route's path pattern as written in the table: "/users/:name/posts", or "/" for the root."""
    return "/" + "/".join(_segment_text(s) for s in route.segments)


def describe(route: Route) -> str:
    """One line for a route listing: "GET /users list_users", with " (auth)" at the end for a route marked `auth`."""
    mark = " (auth)" if route.auth else ""
    return f"{route.method} {pattern(route)} {route.handler}{mark}"
```

```python path=table.py
from handlers import HANDLERS
from route import METHODS, Param, Route, Segment, Static, pattern


class TableError(Exception):
    """Why a route table couldn't be loaded. line counts from 1.

    kind and details:
      "syntax": detail
      "unknown_method": method
      "bad_pattern": pattern, reason
      "unknown_handler": name
      "unknown_option": option
      "duplicate": method, pattern, first_line
      "conflict": pattern, other, other_line
    """

    def __init__(self, kind: str, line: int, **details):
        super().__init__(kind, line, details)
        self.kind = kind
        self.line = line
        self.details = details


def parse_table(text: str) -> list[Route]:
    """Reads a route table: one route per line, `METHOD PATTERN HANDLER [auth]`, with words separated
    by any whitespace. Blank lines and lines whose first non-blank character is `#` are skipped.
    Raises TableError.

    Each line is checked in this order: at least three words, the method (one of METHODS), the
    pattern (see parse_pattern), the handler (one of HANDLERS), then any further words, of which
    only `auth` is known, then conflicts and duplicates with earlier routes. Lines are checked from
    the top, and the first problem is raised.
    """
    routes: list[Route] = []
    for i, raw in enumerate(text.splitlines()):
        line = i + 1
        trimmed = raw.strip()
        if not trimmed or trimmed.startswith("#"):
            continue
        words = trimmed.split()
        if len(words) < 3:
            raise TableError("syntax", line, detail=f"expected `METHOD PATTERN HANDLER`, got {len(words)} word(s)")
        method = words[0]
        if method not in METHODS:
            raise TableError("unknown_method", line, method=method)
        try:
            segments = parse_pattern(words[1])
        except ValueError as e:
            raise TableError("bad_pattern", line, pattern=words[1], reason=str(e)) from None
        handler = words[2]
        if handler not in HANDLERS:
            raise TableError("unknown_handler", line, name=handler)
        auth = False
        for option in words[3:]:
            if option != "auth":
                raise TableError("unknown_option", line, option=option)
            auth = True
        route = Route(method=method, segments=segments, handler=handler, auth=auth, line=line)
        _check_earlier(routes, route)
        routes.append(route)
    return routes


def _same_shape(a: list[Segment], b: list[Segment]) -> bool:
    if len(a) != len(b):
        return False
    for x, y in zip(a, b):
        if isinstance(x, Param) and isinstance(y, Param):
            continue
        if isinstance(x, Static) and isinstance(y, Static) and x.text == y.text:
            continue
        return False
    return True


def _check_earlier(routes: list[Route], route: Route) -> None:
    this = pattern(route)
    for earlier in routes:
        if _same_shape(earlier.segments, route.segments):
            other = pattern(earlier)
            if other != this:
                raise TableError("conflict", route.line, pattern=this, other=other, other_line=earlier.line)
            break
    for earlier in routes:
        if earlier.method == route.method and pattern(earlier) == this:
            raise TableError("duplicate", route.line, method=route.method, pattern=this,
                             first_line=earlier.line)


def parse_pattern(text: str) -> list[Segment]:
    """Splits a pattern into segments, or raises ValueError(reason). "/" is the root, with no segments.
    Otherwise the pattern is `/` followed by segments separated by `/`, each checked from left to right:
    - a segment starting with `:` is a parameter named by the rest: the name must be a lowercase
      ASCII letter or `_` followed by lowercase letters, digits and `_` ("invalid parameter `SEG`"),
      and must not repeat an earlier parameter name of the pattern ("parameter `x` appears twice");
    - an empty segment (as in "/a//b" or "/a/") is "empty segment";
    - "." and ".." are "`.` and `..` are not allowed";
    - a static segment may only use lowercase ASCII letters, digits, `-`, `_` and `.`; the first other
      character `c` is "invalid character `c`".
    """
    if not text.startswith("/"):
        raise ValueError("must start with `/`")
    if text == "/":
        return []
    segments: list[Segment] = []
    names: set[str] = set()
    for segment in text[1:].split("/"):
        if segment.startswith(":"):
            name = segment[1:]
            if not _valid_param_name(name):
                raise ValueError(f"invalid parameter `{segment}`")
            if name in names:
                raise ValueError(f"parameter `{name}` appears twice")
            names.add(name)
            segments.append(Param(name=name))
            continue
        if not segment:
            raise ValueError("empty segment")
        if segment in (".", ".."):
            raise ValueError("`.` and `..` are not allowed")
        for c in segment:
            if not _static_char(c):
                raise ValueError(f"invalid character `{c}`")
        segments.append(Static(text=segment))
    return segments


def explain(error: TableError) -> str:
    """A message for people, starting with the line: "line 3: unknown method `FETCH`"."""
    d = error.details
    match error.kind:
        case "syntax":
            return f"line {error.line}: {d['detail']}"
        case "unknown_method":
            return f"line {error.line}: unknown method `{d['method']}`"
        case "bad_pattern":
            return f"line {error.line}: bad pattern `{d['pattern']}`: {d['reason']}"
        case "unknown_handler":
            return f"line {error.line}: unknown handler `{d['name']}`"
        case "unknown_option":
            return f"line {error.line}: unknown option `{d['option']}`"
        case "duplicate":
            return f"line {error.line}: duplicate route `{d['method']} {d['pattern']}` (first on line {d['first_line']})"
        case "conflict":
            return f"line {error.line}: `{d['pattern']}` conflicts with `{d['other']}` on line {d['other_line']}"
    raise ValueError(f"unknown TableError kind {error.kind!r}")


def _static_char(c: str) -> bool:
    return "a" <= c <= "z" or "0" <= c <= "9" or c in "-_."


def _valid_param_name(name: str) -> bool:
    if not name:
        return False
    first = name[0]
    if not ("a" <= first <= "z" or first == "_"):
        return False
    return all("a" <= c <= "z" or "0" <= c <= "9" or c == "_" for c in name[1:])
```

```python path=matcher.py
from dataclasses import dataclass

from route import Param, Route, Static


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


def _match_path(route: Route, segments: list[str]) -> dict[str, str] | None:
    """The parameters bound if the route's pattern matches the path segments, otherwise None."""
    if len(route.segments) != len(segments):
        return None
    params: dict[str, str] = {}
    for pattern_segment, value in zip(route.segments, segments):
        if isinstance(pattern_segment, Static):
            if pattern_segment.text != value:
                return None
        elif isinstance(pattern_segment, Param):
            params[pattern_segment.name] = value
        else:
            return None
    return params


def _specificity(route: Route) -> list[int]:
    return [0 if isinstance(s, Static) else 1 for s in route.segments]


def find_route(routes: list[Route], method: str, segments: list[str]) -> RouteMatch:
    """Finds the route for a request method and its decoded path segments.

    Candidates are the routes whose pattern matches and whose method is the request's (HEAD requests
    are answered by GET routes); the most specific wins, the earliest on a tie. With no candidate but
    some matching pattern the result is MethodNotAllowed, otherwise NotFound."""
    wanted = route_method(method)
    matched: list[tuple[Route, dict[str, str]]] = []
    for route in routes:
        params = _match_path(route, segments)
        if params is not None:
            matched.append((route, params))
    candidates = [(r, p) for r, p in matched if r.method == wanted]
    if candidates:
        best = min(candidates, key=lambda rp: _specificity(rp[0]))
        return Found(route=best[0], params=best[1])
    if matched:
        allowed = {r.method for r, _ in matched}
        if "GET" in allowed:
            allowed.add("HEAD")
        return MethodNotAllowed(allowed=sorted(allowed))
    return NotFound()


def route_method(method: str) -> str:
    """The table method that answers a request method: GET for HEAD, otherwise the method itself."""
    return "GET" if method == "HEAD" else method
```

```python path=context.py
from dataclasses import dataclass, field

from message import Request, Response, text


class Reject(Exception):
    """Raised by a handler to answer with `response` instead."""

    def __init__(self, response: Response):
        super().__init__(response)
        self.response = response


@dataclass
class Context:
    """What a handler gets: the request, its decoded query arguments and the matched route's path parameters."""
    request: Request
    query: dict[str, str]
    params: dict[str, str] = field(default_factory=dict)

    def arg(self, name: str) -> str | None:
        """The argument `name`: the path parameter with that name if there is one, otherwise the
        query argument with that name, if there is one."""
        if name in self.params:
            return self.params[name]
        return self.query.get(name)

    def require(self, name: str) -> str:
        """The argument `name`; raises Reject with a 400 response "missing argument `name`"."""
        value = self.arg(name)
        if value is None:
            raise Reject(text(400, f"missing argument `{name}`"))
        return value
```

```python path=message.py
from dataclasses import dataclass, field


@dataclass
class Request:
    """A request as the router sees it. Header names are lowercase.

    target is the path, optionally followed by `?` and a query string: "/users/show?name=ada".
    """
    method: str
    target: str
    headers: dict[str, str] = field(default_factory=dict)
    body: str = ""


@dataclass
class Response:
    """A response. Header names are lowercase."""
    status: int
    headers: dict[str, str] = field(default_factory=dict)
    body: str = ""


_REASONS = {
    200: "OK",
    201: "Created",
    204: "No Content",
    400: "Bad Request",
    401: "Unauthorized",
    404: "Not Found",
    405: "Method Not Allowed",
    409: "Conflict",
    500: "Internal Server Error",
}


def reason(status: int) -> str:
    """The reason phrase for a status code: "OK", "Not Found", and so on; "Unknown" for codes not listed."""
    return _REASONS.get(status, "Unknown")


def text(status: int, body: str) -> Response:
    """A plain-text response: the header `content-type: text/plain` and the given body."""
    return Response(status=status, headers={"content-type": "text/plain"}, body=body)


def empty(status: int) -> Response:
    """A response with no body and no headers."""
    return Response(status=status)
```

```python path=server.py
from context import Context
from handlers import dispatch
from matcher import Found, MethodNotAllowed, NotFound, find_route
from message import Request, Response, text
from middleware import Middleware, after, before
from paths import TargetError, explain_target, parse_target, render_path
from route import describe
from store import Store
from table import parse_table


class Server:
    """The router and everything it keeps between requests.

    routes: the parsed table; middleware: as given; store: the users and posts;
    log: the lines AccessLog has recorded, oldest first.
    """

    def __init__(self, table: str, middleware: list[Middleware]):
        """A server for a route table (see table.parse_table, whose TableError it raises), with an
        empty store and log."""
        self.routes = parse_table(table)
        self.middleware = list(middleware)
        self.store = Store()
        self.log: list[str] = []

    def handle(self, request: Request) -> Response:
        """Answers one request:
        1. A target that parse_target rejects is 400, with explain_target as the body.
        2. A target with no matching route pattern is 404 "no route for METHOD PATH", where PATH is the
           normalized path (render_path of the segments).
        3. A path that some route matches, but not with this method, is 405 "method METHOD not allowed
           for PATH" with the header `allow`.
        4. Otherwise each middleware's `before` runs in order, and the first response it gives
           answers the request; if none does, the route's handler answers it.
        Whatever the outcome, each middleware's `after` then runs in order on the response.
        """
        response = self._respond(request)
        for m in self.middleware:
            response, line = after(m, request, response)
            if line is not None:
                self.log.append(line)
        return response

    def listing(self) -> list[str]:
        """The routes, one `describe` line each, in table order."""
        return [describe(r) for r in self.routes]

    def _respond(self, request: Request) -> Response:
        try:
            target = parse_target(request.target)
        except TargetError as e:
            return text(400, explain_target(e))
        match find_route(self.routes, request.method, target.segments):
            case NotFound():
                return text(404, f"no route for {request.method} {render_path(target.segments)}")
            case MethodNotAllowed(allowed=allowed):
                response = text(405, f"method {request.method} not allowed for {render_path(target.segments)}")
                response.headers["allow"] = ", ".join(allowed)
                return response
            case Found(route=route, params=params):
                for m in self.middleware:
                    response = before(m, request, route)
                    if response is not None:
                        return response
                ctx = Context(request=request, query=target.query, params=params)
                return dispatch(route.handler, ctx, self.store)
        raise AssertionError("unreachable")
```
