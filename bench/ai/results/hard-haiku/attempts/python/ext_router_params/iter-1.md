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

    segments: the path pattern's segments: "/users/show" is [Static("users"), Static("show")],
    "/users/:name" ends with Param("name"), and "/" is [].
    handler: the name of the handler that answers it (see handlers.HANDLERS).
    auth: whether the route is marked `auth` (see middleware.RequireToken).
    line: the table line the route was read from, counting from 1.
    """
    method: str
    segments: list[Segment]
    handler: str
    auth: bool
    line: int


def pattern(route: Route) -> str:
    """The route's path pattern as written in the table: "/users/show", "/users/:name", or "/" for the root."""
    return "/" + "/".join(_written(segment) for segment in route.segments)


def describe(route: Route) -> str:
    """One line for a route listing: "GET /users list_users", with " (auth)" at the end for a route marked `auth`."""
    mark = " (auth)" if route.auth else ""
    return f"{route.method} {pattern(route)} {route.handler}{mark}"


def _written(segment: Segment) -> str:
    match segment:
        case Static(text=text):
            return text
        case Param(name=name):
            return f":{name}"
    raise TypeError(f"not a segment: {segment!r}")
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
    only `auth` is known. A line that passes is then compared with the routes from earlier lines:
    a route of the same shape with other parameter names is a "conflict", and a route with the same
    method and pattern is a "duplicate". Lines are checked from the top, and the first problem is raised.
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
        _check_clash(routes, route)
        routes.append(route)
    return routes


def parse_pattern(text: str) -> list[Segment]:
    """Splits a pattern into segments, or raises ValueError(reason). "/" is the root, with no segments.
    Otherwise the pattern is `/` followed by segments separated by `/`, each checked from left to right:
    - an empty segment (as in "/a//b" or "/a/") is "empty segment";
    - a segment starting with `:` is a parameter named by the rest of it: the name must be a lowercase
      ASCII letter or `_`, then lowercase ASCII letters, digits and `_` (otherwise "invalid parameter
      `SEGMENT`"), and a name used by an earlier segment is "parameter `NAME` appears twice";
    - "." and ".." are "`.` and `..` are not allowed";
    - any other segment may only use lowercase ASCII letters, digits, `-`, `_` and `.`; the first other
      character `c` is "invalid character `c`".
    """
    if not text.startswith("/"):
        raise ValueError("must start with `/`")
    if text == "/":
        return []
    segments: list[Segment] = []
    names: set[str] = set()
    for segment in text[1:].split("/"):
        if not segment:
            raise ValueError("empty segment")
        if segment.startswith(":"):
            name = segment[1:]
            if not _param_name(name):
                raise ValueError(f"invalid parameter `{segment}`")
            if name in names:
                raise ValueError(f"parameter `{name}` appears twice")
            names.add(name)
            segments.append(Param(name=name))
            continue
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
            return (f"line {error.line}: duplicate route `{d['method']} {d['pattern']}` "
                    f"(first on line {d['first_line']})")
        case "conflict":
            return (f"line {error.line}: `{d['pattern']}` conflicts with `{d['other']}` "
                    f"on line {d['other_line']}")
    raise ValueError(f"unknown TableError kind {error.kind!r}")


def _check_clash(routes: list[Route], route: Route) -> None:
    """Raises the TableError for a route that clashes with an earlier route, if there is one."""
    written = pattern(route)
    for earlier in routes:
        if _same_shape(earlier.segments, route.segments):
            if pattern(earlier) != written:
                raise TableError("conflict", route.line, pattern=written,
                                 other=pattern(earlier), other_line=earlier.line)
            break
    for earlier in routes:
        if earlier.method == route.method and pattern(earlier) == written:
            raise TableError("duplicate", route.line, method=route.method, pattern=written,
                             first_line=earlier.line)


def _same_shape(a: list[Segment], b: list[Segment]) -> bool:
    """Whether two patterns have the same number of segments and, at each position, two parameters
    or two static segments with the same text."""
    if len(a) != len(b):
        return False
    for x, y in zip(a, b):
        if isinstance(x, Param) and isinstance(y, Param):
            continue
        if isinstance(x, Static) and isinstance(y, Static) and x.text == y.text:
            continue
        return False
    return True


def _param_name(name: str) -> bool:
    if not name:
        return False
    first = name[0]
    if not ("a" <= first <= "z" or first == "_"):
        return False
    return all("a" <= c <= "z" or "0" <= c <= "9" or c == "_" for c in name)


def _static_char(c: str) -> bool:
    return "a" <= c <= "z" or "0" <= c <= "9" or c in "-_."
```

```python path=matcher.py
from dataclasses import dataclass

from route import Param, Route, Segment, Static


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


def find_route(routes: list[Route], method: str, segments: list[str]) -> RouteMatch:
    """Finds the route for a request method and its decoded path segments. The candidates are the
    routes whose pattern matches the segments and whose method is the request's method (HEAD is
    answered by GET routes). The most specific candidate wins: at the first position where one
    pattern has a static segment and the other a parameter, the static one is more specific; equally
    specific candidates go to the earliest route. With no candidate but some matching pattern, the
    result is MethodNotAllowed with the methods of the matching routes (plus HEAD after GET), sorted.
    Otherwise it is NotFound."""
    wanted = route_method(method)
    matches: list[tuple[Route, dict[str, str]]] = []
    for route in routes:
        params = _bind(route.segments, segments)
        if params is not None:
            matches.append((route, params))
    candidates = [(route, params) for route, params in matches if route.method == wanted]
    if candidates:
        best_route, best_params = candidates[0]
        for route, params in candidates[1:]:
            if _more_specific(route.segments, best_route.segments):
                best_route, best_params = route, params
        return Found(route=best_route, params=best_params)
    if matches:
        allowed = {route.method for route, _ in matches}
        if "GET" in allowed:
            allowed.add("HEAD")
        return MethodNotAllowed(allowed=sorted(allowed))
    return NotFound()


def route_method(method: str) -> str:
    """The table method that answers a request method: GET for HEAD, otherwise the method itself."""
    return "GET" if method == "HEAD" else method


def _bind(pattern: list[Segment], path: list[str]) -> dict[str, str] | None:
    """The parameters bound by matching a pattern against path segments, or None when it doesn't match."""
    if len(pattern) != len(path):
        return None
    params: dict[str, str] = {}
    for segment, value in zip(pattern, path):
        match segment:
            case Static(text=text):
                if text != value:
                    return None
            case Param(name=name):
                params[name] = value
    return params


def _more_specific(a: list[Segment], b: list[Segment]) -> bool:
    """Whether pattern a is more specific than pattern b: at the first position where exactly one of
    them is static, a's static segment makes it more specific."""
    for x, y in zip(a, b):
        if isinstance(x, Static) and isinstance(y, Param):
            return True
        if isinstance(x, Param) and isinstance(y, Static):
            return False
    return False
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
    """What a handler gets: the request, its decoded query arguments and the path parameters of its route."""
    request: Request
    query: dict[str, str]
    params: dict[str, str] = field(default_factory=dict)

    def arg(self, name: str) -> str | None:
        """The argument `name`: the path parameter with that name if the route has one, otherwise the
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
        2. A target with no route is 404 "no route for METHOD PATH", where PATH is the normalized
           path (render_path of the segments). A path that a route matches with another method is
           405, with an `allow` header listing the methods and the body "method METHOD not allowed for PATH".
        3. Otherwise each middleware's `before` runs in order, and the first response it gives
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
