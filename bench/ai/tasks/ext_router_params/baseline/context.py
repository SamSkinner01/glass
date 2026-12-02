from dataclasses import dataclass, field

from message import Request, Response, text


class Reject(Exception):
    """Raised by a handler to answer with `response` instead."""

    def __init__(self, response: Response):
        super().__init__(response)
        self.response = response


@dataclass
class Context:
    """What a handler gets: the request, its decoded query arguments and the matched route's parameters."""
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
