from dataclasses import dataclass

from route import Route


@dataclass(frozen=True)
class Found:
    route: Route


@dataclass(frozen=True)
class NotFound:
    pass


# The result of looking up a request in the route table.
RouteMatch = Found | NotFound


def find_route(routes: list[Route], method: str, segments: list[str]) -> RouteMatch:
    """Finds the route for a request method and its decoded path segments: the first route in `routes`
    with that method whose segments equal `segments`. HEAD requests are answered by GET routes."""
    wanted = route_method(method)
    for route in routes:
        if route.method == wanted and route.segments == segments:
            return Found(route=route)
    return NotFound()


def route_method(method: str) -> str:
    """The table method that answers a request method: GET for HEAD, otherwise the method itself."""
    return "GET" if method == "HEAD" else method
