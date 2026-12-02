from dataclasses import dataclass

from names import valid_client, valid_route

MAX_TIME_MS = 1_000_000_000  # the latest time a request may have, in milliseconds


@dataclass(frozen=True)
class Request:
    """One request from the log: when it arrived, who sent it and the route as written."""
    t_ms: int
    client: str
    route: str


def parse_requests(lines: list[str]) -> list[Request]:
    """Parses a request log, one request per line: fields `t=MS`, `client=NAME` and
    `route=PATH` in any order, separated by any whitespace. Blank lines and lines whose first
    non-blank character is `#` are skipped. Times must not go backwards. Raises ValueError
    naming the line: "line 4: missing field `route`"."""
    requests = []
    last = 0
    for i, raw in enumerate(lines):
        line = raw.strip()
        if not line or line.startswith("#"):
            continue
        at = f"line {i + 1}"
        try:
            request = _parse_request(line)
        except ValueError as e:
            raise ValueError(f"{at}: {e}") from None
        if request.t_ms < last:
            raise ValueError(f"{at}: time {request.t_ms} is before {last}")
        last = request.t_ms
        requests.append(request)
    return requests


def _parse_request(line: str) -> Request:
    fields: dict[str, str] = {}
    for word in line.split():
        if "=" not in word:
            raise ValueError(f"expected `key=value`, got `{word}`")
        key, value = word.split("=", 1)
        if key not in ("t", "client", "route"):
            raise ValueError(f"unknown field `{key}`")
        if key in fields:
            raise ValueError(f"duplicate field `{key}`")
        fields[key] = value
    for key in ("t", "client", "route"):
        if key not in fields:
            raise ValueError(f"missing field `{key}`")
    t, client, route = fields["t"], fields["client"], fields["route"]
    t_ms = _parse_time(t)
    if t_ms is None:
        raise ValueError(f"invalid time `{t}`")
    if not valid_client(client):
        raise ValueError(f"invalid client `{client}`")
    if not valid_route(route):
        raise ValueError(f"invalid route `{route}`")
    return Request(t_ms=t_ms, client=client, route=route)


def _parse_time(text: str) -> int | None:
    """Digits only, from 0 to MAX_TIME_MS."""
    if not text or len(text) > 10 or not all("0" <= c <= "9" for c in text):
        return None
    n = int(text)
    if n > MAX_TIME_MS:
        return None
    return n
