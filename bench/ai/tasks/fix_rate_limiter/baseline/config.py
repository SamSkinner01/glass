from dataclasses import dataclass, field

from names import normalize_route, valid_client, valid_route

MAX_COUNT = 10000  # the largest count a rate or a burst may name


@dataclass(frozen=True)
class Limit:
    """A rate limit: on average `tokens` requests every `period_ms` milliseconds, and at most
    `burst` requests at once."""
    tokens: int
    period_ms: int
    burst: int


@dataclass
class Config:
    """The limit of every configured route, by normalized route, the default limit for all
    other routes, and the clients that are never limited, in config order."""
    default: Limit
    routes: dict[str, Limit] = field(default_factory=dict)
    exempt: list[str] = field(default_factory=list)

    def limit_for(self, route: str) -> Limit:
        """The limit for a requested route: the configured limit of its normalized form, or the
        default when that isn't configured."""
        return self.routes.get(normalize_route(route), self.default)

    def is_exempt(self, client: str) -> bool:
        """Whether `client` is exempt from every limit."""
        return client in self.exempt


def parse_config(lines: list[str]) -> Config:
    """Parses the config, one directive per line:

      default RATE burst N
      route PATH RATE burst N
      exempt CLIENT

    Words are separated by any whitespace. Blank lines and lines whose first non-blank
    character is `#` are skipped. RATE is COUNT/UNIT with UNIT `s`, `m` or `h`; COUNT and N
    are whole numbers from 1 to MAX_COUNT. Raises ValueError naming the line:
    "line 3: invalid rate `x`".
    """
    default = None
    routes: dict[str, Limit] = {}
    exempt: list[str] = []
    for i, raw in enumerate(lines):
        line = raw.strip()
        if not line or line.startswith("#"):
            continue
        at = f"line {i + 1}"
        words = line.split()
        match words[0]:
            case "default":
                if len(words) != 4 or words[2] != "burst":
                    raise ValueError(f"{at}: expected `default RATE burst N`")
                limit = _parse_limit(at, words[1], words[3])
                if default is not None:
                    raise ValueError(f"{at}: duplicate default")
                default = limit
            case "route":
                if len(words) != 5 or words[3] != "burst":
                    raise ValueError(f"{at}: expected `route PATH RATE burst N`")
                if not valid_route(words[1]):
                    raise ValueError(f"{at}: route must start with `/`")
                path = normalize_route(words[1])
                limit = _parse_limit(at, words[2], words[4])
                if path in routes:
                    raise ValueError(f"{at}: duplicate route `{path}`")
                routes[path] = limit
            case "exempt":
                if len(words) != 2:
                    raise ValueError(f"{at}: expected `exempt CLIENT`")
                client = words[1]
                if not valid_client(client):
                    raise ValueError(f"{at}: invalid client `{client}`")
                if client in exempt:
                    raise ValueError(f"{at}: duplicate exempt client `{client}`")
                exempt.append(client)
            case other:
                raise ValueError(f"{at}: unknown directive `{other}`")
    if default is None:
        raise ValueError("missing default")
    return Config(default=default, routes=routes, exempt=exempt)


def format_limit(limit: Limit) -> str:
    """A limit written the way the config writes it: "2/s burst 5", "30/m burst 10", "1/h burst 1"."""
    unit = {1000: "s", 60000: "m"}.get(limit.period_ms, "h")
    return f"{limit.tokens}/{unit} burst {limit.burst}"


def _parse_limit(at: str, rate: str, burst: str) -> Limit:
    parts = rate.split("/")
    if len(parts) != 2:
        raise ValueError(f"{at}: invalid rate `{rate}`")
    tokens = _parse_count(parts[0])
    period_ms = {"s": 1000, "m": 60000, "h": 3600000}.get(parts[1])
    if tokens is None or period_ms is None:
        raise ValueError(f"{at}: invalid rate `{rate}`")
    burst_count = _parse_count(burst)
    if burst_count is None:
        raise ValueError(f"{at}: invalid burst `{burst}`")
    return Limit(tokens=tokens, period_ms=period_ms, burst=burst_count)


def _parse_count(text: str) -> int | None:
    """Digits only, from 1 to MAX_COUNT."""
    if not text or len(text) > 5 or not all("0" <= c <= "9" for c in text):
        return None
    n = int(text)
    if n < 1 or n > MAX_COUNT:
        return None
    return n
