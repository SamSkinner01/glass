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
        """The bucket at `now_ms` (not earlier than `updated_ms`), refilled at the limit's rate
        for the time since it was last updated."""
        assert now_ms >= self.updated_ms
        elapsed = now_ms - self.updated_ms
        added = elapsed * limit.tokens * MILLI // limit.period_ms
        return Bucket(milli_tokens=min(self.milli_tokens + added, limit.burst * MILLI), updated_ms=now_ms)

    def whole_tokens(self) -> int:
        """The whole tokens in the bucket."""
        return self.milli_tokens // MILLI
