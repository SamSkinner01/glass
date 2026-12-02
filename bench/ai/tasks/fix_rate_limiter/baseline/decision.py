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
    """How many milliseconds until a bucket holding `milli_tokens` (0 <= milli_tokens < MILLI)
    holds a whole token again at the limit's refill rate."""
    assert 0 <= milli_tokens < MILLI
    needed = MILLI - milli_tokens
    per_ms = limit.tokens * MILLI
    return (needed * limit.period_ms + per_ms - 1) // per_ms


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
