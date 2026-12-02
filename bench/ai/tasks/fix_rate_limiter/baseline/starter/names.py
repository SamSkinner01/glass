def normalize_route(route: str) -> str:
    """The form of a route that limits and buckets are keyed by: the part before the first `?`,
    lowercased, with every trailing `/` removed, except that a route of only slashes is "/".
    "/API/Search/?q=x" becomes "/api/search"."""
    path = route.split("?", 1)[0]
    out = path.lower()
    while len(out) > 1 and out.endswith("/"):
        out = out[:-1]
    return out


def valid_route(route: str) -> bool:
    """Whether `route` can be configured or requested: it starts with `/`."""
    return route.startswith("/")


def valid_client(name: str) -> bool:
    """A client name is 1 to 32 characters, each a lowercase ASCII letter, a digit, `-` or `_`."""
    return 1 <= len(name) <= 32 and all("a" <= c <= "z" or "0" <= c <= "9" or c in "-_" for c in name)
