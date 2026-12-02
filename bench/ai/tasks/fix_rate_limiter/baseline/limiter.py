from bucket import MILLI, Bucket
from config import Config
from decision import Allow, Decision, Deny, Exempt, retry_after_ms
from names import normalize_route


class Limiter:
    """The token buckets of every client and normalized route seen so far."""

    def __init__(self, config: Config):
        """A limiter that has seen no requests."""
        self.config = config
        self.buckets: dict[tuple[str, str], Bucket] = {}

    def check(self, client: str, route: str, now_ms: int) -> Decision:
        """Decides a request from `client` for `route` at `now_ms`, which is never earlier than
        the previous request's time. Exempt clients are let through without a bucket. Otherwise
        the bucket of (client, normalized route) is created full or refilled; then the request
        takes a token if there is a whole one."""
        if self.config.is_exempt(client):
            return Exempt()
        key = (client, normalize_route(route))
        limit = self.config.limit_for(route)
        held = self.buckets.get(key)
        bucket = held.refill(limit, now_ms) if held is not None else Bucket.full(limit, now_ms)
        if bucket.milli_tokens >= MILLI:
            bucket = Bucket(milli_tokens=bucket.milli_tokens - MILLI, updated_ms=bucket.updated_ms)
            decision = Allow(remaining=bucket.whole_tokens())
        else:
            decision = Deny(retry_after_ms=retry_after_ms(bucket.milli_tokens, limit))
        self.buckets[key] = bucket
        return decision

    def bucket(self, client: str, route: str) -> Bucket | None:
        """The bucket of `client` on `route` (normalized) after its latest request, if it has
        made one."""
        return self.buckets.get((client, normalize_route(route)))
