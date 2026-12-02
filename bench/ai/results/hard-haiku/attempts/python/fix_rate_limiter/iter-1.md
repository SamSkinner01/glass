```python path=bucket.py
from dataclasses import dataclass

from config import Limit

MILLI = 1000  # milli-tokens per token; a request costs one token


@dataclass(frozen=True)
class Bucket:
    """A token bucket for one client on one route. It counts milli-tokens, so the fraction of a
    token that refills between two requests isn't lost."""
    milli_tokens: int
    updated_ms: int

    @staticmethod
    def full(limit: Limit, now_ms: int) -> "Bucket":
        """A full bucket at `now_ms`, as at a client's first request on a route."""
        return Bucket(milli_tokens=limit.burst * MILLI, updated_ms=now_ms)

    def refill(self, limit: Limit, now_ms: int) -> "Bucket":
        """The bucket at `now_ms` (not earlier than `updated_ms`), refilled at the limit's rate for the
        time since it was last updated, and capped at the burst."""
        assert now_ms >= self.updated_ms
        elapsed = now_ms - self.updated_ms
        added = elapsed * limit.tokens * MILLI // limit.period_ms
        capped = min(self.milli_tokens + added, limit.burst * MILLI)
        return Bucket(milli_tokens=capped, updated_ms=now_ms)

    def whole_tokens(self) -> int:
        """The whole tokens in the bucket."""
        return self.milli_tokens // MILLI
```

```python path=decision.py
from dataclasses import dataclass

from bucket import MILLI
from config import Limit


@dataclass(frozen=True)
class Allow:
    """Let through; `remaining` whole tokens are left in the bucket."""
    remaining: int


@dataclass(frozen=True)
class Deny:
    """Turned away; the bucket holds a whole token again after `retry_after_ms`."""
    retry_after_ms: int


@dataclass(frozen=True)
class Exempt:
    """Let through without a bucket: the client is exempt."""


Decision = Allow | Deny | Exempt


def retry_after_ms(milli_tokens: int, limit: Limit) -> int:
    """The smallest whole number of milliseconds after which a refill brings a bucket holding
    `milli_tokens` (0 <= milli_tokens < MILLI) to at least one token: ceil((MILLI - m) * period / (tokens * MILLI))."""
    assert 0 <= milli_tokens < MILLI
    needed = MILLI - milli_tokens
    per_token = limit.tokens * MILLI
    return (needed * limit.period_ms + per_token - 1) // per_token


def describe(decision: Decision) -> str:
    """"allow remaining=2", "deny retry_after=400" or "exempt"."""
    match decision:
        case Allow(remaining=remaining):
            return f"allow remaining={remaining}"
        case Deny(retry_after_ms=retry):
            return f"deny retry_after={retry}"
        case Exempt():
            return "exempt"
    raise TypeError(f"not a decision: {decision!r}")
```

```python path=config.py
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
    are whole numbers from 1 to MAX_COUNT. A route is stored under its normalized form. Raises
    ValueError naming the line: "line 3: invalid rate `x`".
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
                path = words[1]
                if not valid_route(path):
                    raise ValueError(f"{at}: route must start with `/`")
                limit = _parse_limit(at, words[2], words[4])
                key = normalize_route(path)
                if key in routes:
                    raise ValueError(f"{at}: duplicate route `{key}`")
                routes[key] = limit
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
    """Digits only, with a value from 1 to MAX_COUNT (leading zeros don't count towards the value)."""
    if not text or not all("0" <= c <= "9" for c in text):
        return None
    digits = text.lstrip("0")
    if len(digits) > 5:
        return None
    n = int(digits or "0")
    if n < 1 or n > MAX_COUNT:
        return None
    return n
```
