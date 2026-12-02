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
