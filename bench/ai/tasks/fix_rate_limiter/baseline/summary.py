from dataclasses import dataclass

from decision import Allow, Deny, Exempt
from replay import Outcome


def summarize(outcomes: list[Outcome]) -> list[str]:
    """One line per client and route, sorted by client, then route:
    "a /login: 2 allowed, 3 denied, longest retry 59000 ms" (the largest retry_after of its
    denied requests; the part from ", longest" on is left out when none were denied), then a
    last line "total: 5 allowed, 3 denied". Exempt requests count as allowed."""
    counts: dict[tuple[str, str], _Counts] = {}
    for o in outcomes:
        c = counts.setdefault((o.client, o.route), _Counts())
        match o.decision:
            case Allow() | Exempt():
                c.allowed += 1
            case Deny(retry_after_ms=retry):
                c.denied += 1
                c.longest_retry = max(c.longest_retry, retry)
    lines = []
    for key in sorted(counts):
        c = counts[key]
        line = f"{key[0]} {key[1]}: {c.allowed} allowed, {c.denied} denied"
        if c.denied > 0:
            line += f", longest retry {c.longest_retry} ms"
        lines.append(line)
    allowed = sum(c.allowed for c in counts.values())
    denied = sum(c.denied for c in counts.values())
    lines.append(f"total: {allowed} allowed, {denied} denied")
    return lines


@dataclass
class _Counts:
    allowed: int = 0
    denied: int = 0
    longest_retry: int = 0
