from dataclasses import dataclass

from route import Param, Route, Segment, Static


@dataclass(frozen=True)
class Found:
    """The route that answers the request, and the value of each of its parameters by name."""
    route: Route
    params: dict[str, str]


@dataclass(frozen=True)
class MethodNotAllowed:
    """Some route's pattern matches the path, but none has the request's method. `allowed` holds the
    methods of the routes whose pattern matches, plus HEAD when GET is among them, sorted."""
    allowed: list[str]


@dataclass(frozen=True)
class NotFound:
    pass


# The result of looking up a request in the route table.
RouteMatch = Found | MethodNotAllowed | NotFound


def find_route(routes: list[Route], method: str, segments: list[str]) -> RouteMatch:
    """Finds the route for a request method and its decoded path segments. HEAD requests are answered
    by GET routes. Of the routes with that method whose pattern matches, the most specific wins:
    at the first position where one pattern has a static segment and the other a parameter, the
    static one wins; between equally specific routes, the earlier one in `routes` wins."""
    wanted = route_method(method)
    best = None
    methods: list[str] = []
    for route in routes:
        params = _bind(route.segments, segments)
        if params is None:
            continue
        methods.append(route.method)
        if route.method != wanted:
            continue
        if best is None or _specificity(route.segments) < _specificity(best[0].segments):
            best = (route, params)
    if best is not None:
        return Found(route=best[0], params=best[1])
    if not methods:
        return NotFound()
    if "GET" in methods:
        methods.append("HEAD")
    return MethodNotAllowed(allowed=sorted(set(methods)))


def route_method(method: str) -> str:
    """The table method that answers a request method: GET for HEAD, otherwise the method itself."""
    return "GET" if method == "HEAD" else method


def _bind(pattern: list[Segment], path: list[str]) -> dict[str, str] | None:
    """The parameters a pattern binds when it matches the path, or None when it doesn't match."""
    if len(pattern) != len(path):
        return None
    params = {}
    for segment, value in zip(pattern, path):
        match segment:
            case Static(text=text):
                if text != value:
                    return None
            case Param(name=name):
                params[name] = value
    return params


def _specificity(pattern: list[Segment]) -> list[bool]:
    """Orders patterns of one length so that the more specific one is smaller: False for a static
    segment sorts before True for a parameter."""
    return [isinstance(s, Param) for s in pattern]
