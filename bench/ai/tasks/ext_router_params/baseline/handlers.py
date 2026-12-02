import re

from context import Context, Reject
from message import Response, empty, text
from paths import TargetError, explain_target, parse_query
from store import Store, StoreError, explain_store, store_status

# The handler names a route table may use.
HANDLERS = [
    "health",
    "list_users",
    "create_user",
    "show_user",
    "delete_user",
    "list_posts",
    "add_post",
    "show_post",
]


def dispatch(handler: str, ctx: Context, store: Store) -> Response:
    """Runs the named handler, which may change `store` (never when it fails), and returns the response.
    Handlers read their inputs with ctx.require(...):
    - health: 200 "ok".
    - list_users: 200, one line "NAME: DISPLAY" per user, or "no users".
    - create_user: reads a form body `name=...&display=...` (display defaults to the name); 201
      "created user `NAME`". A name is 1 to 20 lowercase ASCII letters and digits.
    - show_user (argument `name`): 200 "NAME: DISPLAY (posts: N)".
    - delete_user (argument `name`): 204 with no body.
    - list_posts (argument `name`): 200, one line "N. TEXT" per post, or "no posts".
    - add_post (argument `name`): the trimmed body is the post; 201 "post N by `NAME`".
    - show_post (arguments `name` and `number`): 200 with the post's text.
    """
    try:
        match handler:
            case "health":
                return text(200, "ok")
            case "list_users":
                return _list_users(store)
            case "create_user":
                return _create_user(ctx, store)
            case "show_user":
                return _show_user(ctx, store)
            case "delete_user":
                return _delete_user(ctx, store)
            case "list_posts":
                return _list_posts(ctx, store)
            case "add_post":
                return _add_post(ctx, store)
            case "show_post":
                return _show_post(ctx, store)
            case _:
                return text(500, f"no handler `{handler}`")
    except Reject as e:
        return e.response
    except StoreError as e:
        return text(store_status(e), explain_store(e))


def _list_users(store: Store) -> Response:
    if not store.users:
        return text(200, "no users")
    return text(200, "\n".join(f"{u.name}: {u.display}" for u in store.users.values()))


def _create_user(ctx: Context, store: Store) -> Response:
    try:
        form = parse_query(ctx.request.body)
    except TargetError as e:
        raise Reject(text(400, explain_target(e))) from None
    if "name" not in form:
        raise Reject(text(400, "missing field `name`"))
    name = form["name"]
    if not _valid_name(name):
        raise Reject(text(400, f"invalid user name `{name}`"))
    store.add_user(name=name, display=form.get("display", name))
    return text(201, f"created user `{name}`")


def _show_user(ctx: Context, store: Store) -> Response:
    user = store.user(ctx.require("name"))
    return text(200, f"{user.name}: {user.display} (posts: {len(user.posts)})")


def _delete_user(ctx: Context, store: Store) -> Response:
    store.remove_user(ctx.require("name"))
    return empty(204)


def _list_posts(ctx: Context, store: Store) -> Response:
    user = store.user(ctx.require("name"))
    if not user.posts:
        return text(200, "no posts")
    return text(200, "\n".join(f"{i + 1}. {p}" for i, p in enumerate(user.posts)))


def _add_post(ctx: Context, store: Store) -> Response:
    name = ctx.require("name")
    post = ctx.request.body.strip()
    if not post:
        raise Reject(text(400, "empty post"))
    number = store.add_post(name=name, text=post)
    return text(201, f"post {number} by `{name}`")


def _show_post(ctx: Context, store: Store) -> Response:
    name = ctx.require("name")
    raw = ctx.require("number")
    if not re.fullmatch(r"[+-]?[0-9]+", raw) or int(raw) < 1:
        raise Reject(text(400, f"invalid post number `{raw}`"))
    return text(200, store.post(name=name, number=int(raw)))


def _valid_name(name: str) -> bool:
    return 1 <= len(name) <= 20 and all("a" <= c <= "z" or "0" <= c <= "9" for c in name)
