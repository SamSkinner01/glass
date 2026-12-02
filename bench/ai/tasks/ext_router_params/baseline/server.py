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
           path (render_path of the segments).
        3. A target whose path has routes, but none for the method, is 405 "method METHOD not allowed
           for PATH", with the header `allow` listing the allowed methods, separated by ", ".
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
