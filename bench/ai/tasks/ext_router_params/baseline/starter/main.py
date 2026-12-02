import sys

from message import Request
from middleware import AccessLog, DefaultHeader, RequireToken
from render import render
from server import Server
from table import TableError, explain

# The route table the demo server uses.
ROUTES = """\
# The users API.
GET     /health         health
GET     /users          list_users
POST    /users          create_user   auth
GET     /users/show     show_user
DELETE  /users/show     delete_user   auth
GET     /users/posts    list_posts
POST    /users/posts    add_post      auth
GET     /users/post     show_post"""


def main() -> int:
    """Reads requests from standard input, one per line: `METHOD TARGET`, then any `name:value` headers
    (a `+` in a value is a space), then optionally ` -- ` and the body, which is the rest of the line.
    Prints each rendered response and an empty line, then the access log."""
    middleware = [AccessLog(), RequireToken(token="s3cret"), DefaultHeader(name="server", value="glass-router")]
    try:
        server = Server(ROUTES, middleware)
    except TableError as e:
        print(f"error: {explain(e)}", file=sys.stderr)
        return 1
    for line in server.listing():
        print(line)
    print()
    for line in sys.stdin.read().splitlines():
        if not line.strip():
            continue
        try:
            request = _parse_request(line)
        except ValueError as e:
            print(f"error: {e}", file=sys.stderr)
            return 1
        print(render(server.handle(request), request.method))
        print()
    for entry in server.log:
        print(entry)
    return 0


def _parse_request(line: str) -> Request:
    head, sep, body = line.partition(" -- ")
    words = head.split()
    if len(words) < 2:
        raise ValueError(f"expected `METHOD TARGET`, got `{line}`")
    headers = {}
    for word in words[2:]:
        name, colon, value = word.partition(":")
        if not colon:
            raise ValueError(f"expected a `name:value` header, got `{word}`")
        headers[name.lower()] = value.replace("+", " ")
    return Request(method=words[0], target=words[1], headers=headers, body=body)


if __name__ == "__main__":
    sys.exit(main())
