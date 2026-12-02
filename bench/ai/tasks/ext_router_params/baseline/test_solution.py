import random

from context import Context
from matcher import Found, MethodNotAllowed, NotFound, find_route
from message import Request, Response, reason
from middleware import AccessLog, DefaultHeader, RequireToken
from paths import Target, TargetError, parse_target
from render import render
from route import Param, Route, Static, describe, pattern
from server import Server
from table import TableError, explain, parse_table

API_TABLE = """\
# The users API, with path parameters.
GET     /health                      health
GET     /users                       list_users
POST    /users                       create_user   auth

GET     /users/:name                 show_user
DELETE  /users/:name                 delete_user   auth
GET     /users/:name/posts           list_posts
POST    /users/:name/posts           add_post      auth
GET     /users/:name/posts/:number   show_post
GET     /users/show                  show_user"""

OLD_TABLE = """\
GET     /health         health
GET     /users          list_users
POST    /users          create_user   auth
GET     /users/show     show_user
DELETE  /users/show     delete_user   auth
GET     /users/posts    list_posts
POST    /users/posts    add_post      auth
GET     /users/post     show_post"""


def standard_middleware():
    return [AccessLog(), RequireToken(token="s3cret"), DefaultHeader(name="server", value="test")]


def server_for(table):
    return Server(table, standard_middleware())


def routes(table):
    return parse_table(table)


def path(target):
    return parse_target(target).segments


def table_error(table):
    try:
        value = parse_table(table)
    except TableError as e:
        return (e.kind, e.line, e.details)
    raise AssertionError(f"parse_table({table!r}) returned {value!r} instead of raising")


def target_error(target):
    try:
        value = parse_target(target)
    except TargetError as e:
        return (e.kind, e.text)
    raise AssertionError(f"parse_target({target!r}) returned {value!r} instead of raising")


def request(method, target):
    return Request(method=method, target=target)


def authed(method, target, body):
    return Request(method=method, target=target, headers={"authorization": "Bearer s3cret"}, body=body)


def plain(status, body):
    return Response(status=status, headers={"content-type": "text/plain", "server": "test"}, body=body)


def st(text):
    return Static(text=text)


def param(name):
    return Param(name=name)


def test_existing_table_errors():
    e = TableError("syntax", 3, detail="expected `METHOD PATTERN HANDLER`, got 2 word(s)")
    assert table_error("GET /health health\n\nGET /users") == (e.kind, e.line, e.details)
    assert explain(e) == "line 3: expected `METHOD PATTERN HANDLER`, got 2 word(s)"
    assert table_error("# comment\nFETCH /users list_users") == ("unknown_method", 2, {"method": "FETCH"})
    assert explain(TableError("unknown_method", 2, method="FETCH")) == "line 2: unknown method `FETCH`"
    assert table_error("HEAD /users list_users") == ("unknown_method", 1, {"method": "HEAD"})
    cases = [
        ("users", "must start with `/`"),
        ("/users//posts", "empty segment"),
        ("/users/", "empty segment"),
        ("/users/..", "`.` and `..` are not allowed"),
        ("/Users", "invalid character `U`"),
        ("/users/a:b", "invalid character `:`"),
    ]
    for pat, why in cases:
        assert table_error(f"GET {pat} list_users") == ("bad_pattern", 1, {"pattern": pat, "reason": why})
        assert explain(TableError("bad_pattern", 1, pattern=pat, reason=why)) == f"line 1: bad pattern `{pat}`: {why}"
    assert table_error("GET /x list_user") == ("unknown_handler", 1, {"name": "list_user"})
    assert explain(TableError("unknown_handler", 1, name="list_user")) == "line 1: unknown handler `list_user`"
    assert table_error("GET /x health auth admin") == ("unknown_option", 1, {"option": "admin"})
    assert explain(TableError("unknown_option", 1, option="admin")) == "line 1: unknown option `admin`"


def test_parse_patterns_with_parameters():
    table = "GET /users/:name show_user\n  POST   /users/:name/posts/:number   add_post   auth\nGET / health"
    expected = [
        Route(method="GET", segments=[st("users"), param("name")], handler="show_user", auth=False, line=1),
        Route(method="POST", segments=[st("users"), param("name"), st("posts"), param("number")],
              handler="add_post", auth=True, line=2),
        Route(method="GET", segments=[], handler="health", auth=False, line=3),
    ]
    got = routes(table)
    assert got == expected
    assert [pattern(r) for r in got] == ["/users/:name", "/users/:name/posts/:number", "/"]
    assert describe(got[1]) == "POST /users/:name/posts/:number add_post (auth)"
    odd = routes("GET /:_x/:a1_b/x.y-z health")
    assert odd[0].segments == [param("_x"), param("a1_b"), st("x.y-z")]


def test_invalid_parameters():
    cases = [
        ("/users/:", "invalid parameter `:`"),
        ("/users/:1d", "invalid parameter `:1d`"),
        ("/users/:Name", "invalid parameter `:Name`"),
        ("/users/:user-id", "invalid parameter `:user-id`"),
        ("/users/::id", "invalid parameter `::id`"),
        ("/:id/posts/:id", "parameter `id` appears twice"),
        ("/:a/:b/:a/:b", "parameter `a` appears twice"),
        ("/:id/Posts", "invalid character `P`"),
        ("/:id//x", "empty segment"),
    ]
    for pat, why in cases:
        assert table_error(f"GET /health health\nGET {pat} show_user") == (
            "bad_pattern", 2, {"pattern": pat, "reason": why})
        assert explain(TableError("bad_pattern", 2, pattern=pat, reason=why)) == f"line 2: bad pattern `{pat}`: {why}"


def test_duplicate_routes():
    table = "GET /users list_users\n# a comment\n\nPOST /users create_user\nGET /users list_users auth"
    assert table_error(table) == ("duplicate", 5, {"method": "GET", "pattern": "/users", "first_line": 1})
    static = TableError("duplicate", 5, method="GET", pattern="/users", first_line=1)
    assert explain(static) == "line 5: duplicate route `GET /users` (first on line 1)"
    params = table_error("GET /users/:name show_user\nDELETE /users/:name delete_user\nDELETE /users/:name show_user")
    assert params == ("duplicate", 3, {"method": "DELETE", "pattern": "/users/:name", "first_line": 2})
    e = TableError("duplicate", 3, method="DELETE", pattern="/users/:name", first_line=2)
    assert explain(e) == "line 3: duplicate route `DELETE /users/:name` (first on line 2)"
    root = table_error("GET / health\nGET / list_users")
    assert root == ("duplicate", 2, {"method": "GET", "pattern": "/", "first_line": 1})


def test_conflicting_parameter_names():
    other_method = table_error("GET /users/:name show_user\nDELETE /users/:id delete_user")
    assert other_method == ("conflict", 2, {"pattern": "/users/:id", "other": "/users/:name", "other_line": 1})
    e = TableError("conflict", 2, pattern="/users/:id", other="/users/:name", other_line=1)
    assert explain(e) == "line 2: `/users/:id` conflicts with `/users/:name` on line 1"
    same_method = table_error("GET /users/:name show_user\nGET /users/:id show_user")
    assert same_method == ("conflict", 2, {"pattern": "/users/:id", "other": "/users/:name", "other_line": 1})
    deep = "GET /health health\nGET /a/:x/b/:y show_post\nPOST /a/:x/b/:y add_post\nPUT /a/:x/b/:z add_post"
    assert table_error(deep) == ("conflict", 4, {"pattern": "/a/:x/b/:z", "other": "/a/:x/b/:y", "other_line": 2})
    e = TableError("conflict", 4, pattern="/a/:x/b/:z", other="/a/:x/b/:y", other_line=2)
    assert explain(e) == "line 4: `/a/:x/b/:z` conflicts with `/a/:x/b/:y` on line 2"
    swapped = table_error("GET /:a/:b show_post\nGET /:b/:a show_post")
    assert swapped == ("conflict", 2, {"pattern": "/:b/:a", "other": "/:a/:b", "other_line": 1})


def test_routes_that_dont_clash():
    table = """\
GET     /users/:name         show_user
DELETE  /users/:name         delete_user
GET     /users/me            show_user
GET     /users/:name/posts   list_posts
GET     /users/:name/likes   list_posts
GET     /:kind/:name         show_user
GET     /users               list_users"""
    assert len(routes(table)) == 7


def test_the_first_problem_in_the_table_wins():
    assert table_error("GET /a health\nGET /a health\nGET") == (
        "duplicate", 2, {"method": "GET", "pattern": "/a", "first_line": 1})
    assert table_error("GET /a health\nGET\nGET /a health") == (
        "syntax", 2, {"detail": "expected `METHOD PATTERN HANDLER`, got 1 word(s)"})
    assert table_error("GET /a/:x health\nGET /a/:y/ health") == (
        "bad_pattern", 2, {"pattern": "/a/:y/", "reason": "empty segment"})
    assert table_error("GET /a/:x health\nGET /a/:y health public") == ("unknown_option", 2, {"option": "public"})


def test_static_routes_still_match():
    rs = routes(OLD_TABLE)
    assert find_route(rs, "GET", ["users", "show"]) == Found(route=rs[3], params={})
    assert find_route(rs, "DELETE", path("/users/show")) == Found(route=rs[4], params={})
    assert find_route(rs, "HEAD", ["health"]) == Found(route=rs[0], params={})
    assert find_route(rs, "GET", []) == NotFound()
    assert find_route(rs, "GET", ["users", "show", "x"]) == NotFound()
    assert find_route(rs, "GET", ["users", "ada"]) == NotFound()


def test_parameters_bind_decoded_segments():
    rs = routes(API_TABLE)
    assert find_route(rs, "GET", path("/users/ada%20l/posts/2")) == Found(
        route=rs[7], params={"name": "ada l", "number": "2"})
    assert find_route(rs, "GET", path("/users/a%2Fb")) == Found(route=rs[3], params={"name": "a/b"})
    assert find_route(rs, "HEAD", path("//users/./bob/posts/")) == Found(route=rs[5], params={"name": "bob"})
    assert find_route(rs, "GET", path("/users/ada/posts/2/3")) == NotFound()
    assert find_route(rs, "GET", path("/people/ada")) == NotFound()


def test_static_segments_beat_parameters():
    rs = routes(API_TABLE)
    assert find_route(rs, "GET", ["users", "show"]) == Found(route=rs[8], params={})
    assert find_route(rs, "GET", ["users", "shows"]) == Found(route=rs[3], params={"name": "shows"})
    # Only routes with the request's method compete: DELETE /users/show is the parameter route.
    assert find_route(rs, "DELETE", ["users", "show"]) == Found(route=rs[4], params={"name": "show"})
    abc = routes("GET /a/:x/c show_user\nGET /a/b/:y show_post\nGET /:p/:q/:r list_posts\nGET /a/b/c health")
    assert find_route(abc, "GET", ["a", "b", "c"]) == Found(route=abc[3], params={})
    assert find_route(abc, "GET", ["a", "b", "z"]) == Found(route=abc[1], params={"y": "z"})
    assert find_route(abc, "GET", ["a", "z", "c"]) == Found(route=abc[0], params={"x": "z"})
    assert find_route(abc, "GET", ["z", "b", "c"]) == Found(route=abc[2], params={"p": "z", "q": "b", "r": "c"})


def test_equally_specific_routes_the_earlier_one_wins():
    first = Route(method="GET", segments=[param("a"), st("x")], handler="health", auth=False, line=1)
    second = Route(method="GET", segments=[param("b"), st("x")], handler="show_user", auth=False, line=2)
    assert find_route([first, second], "GET", ["q", "x"]) == Found(route=first, params={"a": "q"})
    assert find_route([second, first], "GET", ["q", "x"]) == Found(route=second, params={"b": "q"})


def test_method_not_allowed():
    rs = routes(API_TABLE)
    assert find_route(rs, "PUT", ["users", "ada"]) == MethodNotAllowed(allowed=["DELETE", "GET", "HEAD"])
    assert find_route(rs, "DELETE", ["users", "ada", "posts"]) == MethodNotAllowed(allowed=["GET", "HEAD", "POST"])
    assert find_route(rs, "PATCH", ["users", "show"]) == MethodNotAllowed(allowed=["DELETE", "GET", "HEAD"])
    only_post = routes("POST /submit add_post\nPUT /submit add_post\nPOST /:x health")
    assert find_route(only_post, "HEAD", ["submit"]) == MethodNotAllowed(allowed=["POST", "PUT"])
    assert find_route(only_post, "get", ["submit"]) == MethodNotAllowed(allowed=["POST", "PUT"])
    assert find_route(only_post, "GET", []) == NotFound()


def test_handlers_get_path_parameters():
    server = server_for(API_TABLE)
    assert server.handle(authed("POST", "/users", "name=ada&display=Ada+Lovelace")).status == 201
    assert server.handle(request("GET", "/users/ada")) == plain(200, "ada: Ada Lovelace (posts: 0)")
    assert server.handle(authed("POST", "/users/ada/posts", " first ")) == plain(201, "post 1 by `ada`")
    assert server.handle(authed("POST", "/users/ada/posts", "second")) == plain(201, "post 2 by `ada`")
    assert server.handle(request("GET", "/users/ada/posts")) == plain(200, "1. first\n2. second")
    assert server.handle(request("GET", "/users/ada/posts/2")) == plain(200, "second")
    assert server.handle(request("GET", "/users/ada/posts/3")) == plain(404, "no post 3 by `ada`")
    assert server.handle(request("GET", "/users/ada/posts/x")) == plain(400, "invalid post number `x`")
    assert server.handle(request("GET", "/users/bob")) == plain(404, "no user `bob`")
    assert server.handle(authed("DELETE", "/users/ada", "")) == Response(status=204, headers={"server": "test"})
    assert server.handle(request("GET", "/users")) == plain(200, "no users")


def test_path_parameters_win_over_query_arguments():
    server = server_for(API_TABLE)
    server.handle(authed("POST", "/users", "name=ada"))
    server.handle(authed("POST", "/users", "name=bob"))
    assert server.handle(request("GET", "/users/ada?name=bob")) == plain(200, "ada: ada (posts: 0)")
    # The static route /users/show has no parameters, so it still reads the query.
    assert server.handle(request("GET", "/users/show?name=bob")) == plain(200, "bob: bob (posts: 0)")
    assert server.handle(request("GET", "/users/show")) == plain(400, "missing argument `name`")
    ctx = Context(
        request=request("GET", "/users/ada/posts?number=1&name=bob&x=y"),
        query={"number": "1", "name": "bob", "x": "y"},
        params={"name": "ada"},
    )
    assert ctx.arg("name") == "ada"
    assert ctx.arg("number") == "1"
    assert ctx.arg("missing") is None
    old = Context(request=request("GET", "/users/show?name=bob"), query={"name": "bob"}, params={})
    assert old.arg("name") == "bob"


def test_a_405_response():
    server = server_for(API_TABLE)
    got = server.handle(request("PUT", "/users/ada/./posts/"))
    assert got == Response(
        status=405,
        headers={"content-type": "text/plain", "allow": "GET, HEAD, POST", "server": "test"},
        body="method PUT not allowed for /users/ada/posts",
    )
    lines = [
        "HTTP/1.1 405 Method Not Allowed",
        "allow: GET, HEAD, POST",
        "content-length: 43",
        "content-type: text/plain",
        "server: test",
        "",
        "method PUT not allowed for /users/ada/posts",
    ]
    assert render(got, "PUT") == "\n".join(lines)
    assert reason(405) == "Method Not Allowed"
    assert reason(404) == "Not Found"
    assert reason(418) == "Unknown"


def test_a_405_skips_the_token_check_and_is_logged():
    server = server_for("GET /users/:name show_user\nDELETE /users/:name delete_user auth\nPOST /jobs health auth")
    patch = server.handle(request("PATCH", "/users/ada"))
    assert patch.status == 405
    assert patch.headers["allow"] == "DELETE, GET, HEAD"
    head = server.handle(request("HEAD", "/jobs"))
    assert head.status == 405
    assert head.headers["allow"] == "POST"
    assert render(head, "HEAD").endswith("server: test\n\n")
    assert server.handle(request("DELETE", "/users/ada")).status == 401
    assert server.handle(request("GET", "/nothing/here")).status == 404
    assert server.log == [
        "PATCH /users/ada -> 405",
        "HEAD /jobs -> 405",
        "DELETE /users/ada -> 401",
        "GET /nothing/here -> 404",
    ]


def test_existing_server_behavior():
    server = server_for(OLD_TABLE)
    assert server.handle(request("GET", "/health")) == plain(200, "ok")
    missing = server.handle(request("POST", "/users"))
    assert missing.status == 401
    assert missing.headers == {"content-type": "text/plain", "www-authenticate": "Bearer", "server": "test"}
    assert missing.body == "missing token"
    wrong = Request(method="POST", target="/users", headers={"authorization": "Bearer nope"}, body="name=ada")
    assert server.handle(wrong).body == "wrong token"
    assert server.handle(authed("POST", "/users", "name=ada&display=Ada")) == plain(201, "created user `ada`")
    assert server.handle(authed("POST", "/users", "name=ada")) == plain(409, "user `ada` already exists")
    assert server.handle(authed("POST", "/users", "name=Ada")) == plain(400, "invalid user name `Ada`")
    assert server.handle(authed("POST", "/users", "display=x")) == plain(400, "missing field `name`")
    assert server.handle(authed("POST", "/users/posts?name=ada", "hi")) == plain(201, "post 1 by `ada`")
    assert server.handle(request("GET", "/users/post?name=ada&number=1")) == plain(200, "hi")
    assert server.handle(request("GET", "/users/show?name=ada")) == plain(200, "ada: Ada (posts: 1)")
    assert server.handle(request("GET", "/missing/../users/./x")) == plain(404, "no route for GET /users/x")
    assert server.handle(request("GET", "/..")) == plain(400, "target `/..` goes above the root")
    assert server.handle(request("GET", "users")) == plain(400, "target `users` must start with `/`")
    assert server.handle(request("GET", "/users/a%zz")) == plain(400, "bad percent-escape in `a%zz`")
    assert len(server.log) == 14
    assert server.log[0] == "GET /health -> 200"
    assert server.log[13] == "GET /users/a%zz -> 400"
    assert server.listing()[2] == "POST /users create_user (auth)"


def test_render():
    response = Response(status=200, headers={"x-b": "2", "a": "1"}, body="héllo")
    assert render(response, "GET") == "HTTP/1.1 200 OK\na: 1\ncontent-length: 6\nx-b: 2\n\nhéllo"
    assert render(response, "HEAD") == "HTTP/1.1 200 OK\na: 1\ncontent-length: 6\nx-b: 2\n\n"
    assert render(Response(status=204), "DELETE") == "HTTP/1.1 204 No Content\ncontent-length: 0\n\n"


def test_parse_target():
    target = parse_target("/a/./b/../c//d%20e?x=1&y=two+words&z&x=3&&q=%C3%A9")
    assert target == Target(segments=["a", "c", "d e"], query={"x": "3", "y": "two words", "z": "", "q": "é"})
    assert parse_target("/") == Target(segments=[], query={})
    assert target_error("x/y") == ("not_absolute", "x/y")
    assert target_error("/a/../..") == ("above_root", "/a/../..")
    assert target_error("/a%2") == ("bad_escape", "a%2")
    assert target_error("/ok?k=%FF") == ("bad_escape", "%FF")


def test_server_rejects_a_conflicting_table():
    try:
        Server("GET /users/:name show_user\nDELETE /users/:id delete_user", [])
    except TableError as e:
        assert (e.kind, e.line, e.details) == (
            "conflict", 2, {"pattern": "/users/:id", "other": "/users/:name", "other_line": 1})
    else:
        raise AssertionError("Server accepted a conflicting table")
    try:
        Server("GET /health health\nGET /health health", [])
    except TableError as e:
        assert (e.kind, e.line, e.details) == ("duplicate", 2, {"method": "GET", "pattern": "/health", "first_line": 1})
    else:
        raise AssertionError("Server accepted a duplicate route")
    assert Server(API_TABLE, []).listing()[3] == "GET /users/:name show_user"


def test_any_id_binds_to_the_parameter():
    rng = random.Random(11)
    ids = [0, 999999, 7, 1] + [rng.randrange(1000000) for _ in range(96)]
    rs = routes("GET /items/7 health\nGET /items/:id show_user\nPUT /items/:id/tags/:tag add_post")
    for id in ids:
        found = find_route(rs, "GET", path(f"/items/{id}"))
        if id == 7:
            assert found == Found(route=rs[0], params={})
        else:
            assert found == Found(route=rs[1], params={"id": str(id)})
        tag = find_route(rs, "PUT", path(f"/items/{id}/tags/t{id % 10}"))
        assert tag == Found(route=rs[2], params={"id": str(id), "tag": f"t{id % 10}"})
        assert find_route(rs, "POST", path(f"/items/{id}")) == MethodNotAllowed(allowed=["GET", "HEAD"])
