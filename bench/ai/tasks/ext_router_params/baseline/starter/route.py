from dataclasses import dataclass

# The methods a route table may use, in alphabetical order. HEAD requests are answered by GET routes.
METHODS = ["DELETE", "GET", "PATCH", "POST", "PUT"]


@dataclass
class Route:
    """One route from the route table.

    segments: the path pattern's segments: "/users/show" is ["users", "show"], "/" is [].
    handler: the name of the handler that answers it (see handlers.HANDLERS).
    auth: whether the route is marked `auth` (see middleware.RequireToken).
    line: the table line the route was read from, counting from 1.
    """
    method: str
    segments: list[str]
    handler: str
    auth: bool
    line: int


def pattern(route: Route) -> str:
    """The route's path pattern as written in the table: "/users/show", or "/" for the root."""
    return "/" + "/".join(route.segments)


def describe(route: Route) -> str:
    """One line for a route listing: "GET /users list_users", with " (auth)" at the end for a route marked `auth`."""
    mark = " (auth)" if route.auth else ""
    return f"{route.method} {pattern(route)} {route.handler}{mark}"
