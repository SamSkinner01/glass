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


def pattern(route: Route) -> str:
    """The route's path pattern as written in the table: "/users/:name", or "/" for the root."""
    return "/" + "/".join(segment_text(s) for s in route.segments)


def segment_text(segment: Segment) -> str:
    """A segment as written in a pattern: "users", or ":name" for a parameter."""
    match segment:
        case Static(text=text):
            return text
        case Param(name=name):
            return f":{name}"
    raise TypeError(f"not a segment: {segment!r}")


def same_shape(a: list[Segment], b: list[Segment]) -> bool:
    """Whether two patterns have the same shape: as many segments, and at each position either two
    parameters or two equal static segments."""
    if len(a) != len(b):
        return False
    for x, y in zip(a, b):
        if isinstance(x, Param) and isinstance(y, Param):
            continue
        if x != y:
            return False
    return True


def describe(route: Route) -> str:
    """One line for a route listing: "GET /users list_users", with " (auth)" at the end for a route marked `auth`."""
    mark = " (auth)" if route.auth else ""
    return f"{route.method} {pattern(route)} {route.handler}{mark}"
