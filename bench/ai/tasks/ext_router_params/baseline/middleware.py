from dataclasses import dataclass, replace

from message import Request, Response, text
from route import Route


@dataclass(frozen=True)
class AccessLog:
    """Logs "METHOD TARGET -> STATUS" for every request, after the response is ready."""


@dataclass(frozen=True)
class RequireToken:
    """A request for a route marked `auth` needs the header `authorization: Bearer TOKEN`."""
    token: str


@dataclass(frozen=True)
class DefaultHeader:
    """Adds the header to every response that doesn't already have it."""
    name: str
    value: str


# Something the server does around every request, in the order the server lists them.
Middleware = AccessLog | RequireToken | DefaultHeader


def before(middleware: Middleware, request: Request, route: Route) -> Response | None:
    """Runs before the handler, and only when a route was found. A response answers the request
    instead of the handler (and skips the remaining `before` steps)."""
    match middleware:
        case RequireToken(token=token):
            if not route.auth:
                return None
            value = request.headers.get("authorization")
            if value is None:
                return _unauthorized("missing token")
            if value != f"Bearer {token}":
                return _unauthorized("wrong token")
            return None
        case AccessLog() | DefaultHeader():
            return None
    raise TypeError(f"not a middleware: {middleware!r}")


def after(middleware: Middleware, request: Request, response: Response) -> tuple[Response, str | None]:
    """Runs after every request, whatever the outcome, with the response so far. Returns the response
    to pass on and the log line to record, if any. `response` itself is not changed."""
    match middleware:
        case AccessLog():
            return response, f"{request.method} {request.target} -> {response.status}"
        case RequireToken():
            return response, None
        case DefaultHeader(name=name, value=value):
            if name in response.headers:
                return response, None
            return replace(response, headers={**response.headers, name: value}), None
    raise TypeError(f"not a middleware: {middleware!r}")


def _unauthorized(why: str) -> Response:
    response = text(401, why)
    response.headers["www-authenticate"] = "Bearer"
    return response
