from dataclasses import dataclass

from config import Config
from decision import Decision, describe
from limiter import Limiter
from names import normalize_route
from request_log import Request


@dataclass(frozen=True)
class Outcome:
    """What happened to one request. `route` is normalized."""
    t_ms: int
    client: str
    route: str
    decision: Decision


def replay(config: Config, requests: list[Request]) -> list[Outcome]:
    """Runs the requests through a new limiter in order and returns one outcome per request."""
    limiter = Limiter(config)
    outcomes = []
    for r in requests:
        decision = limiter.check(r.client, r.route, r.t_ms)
        outcomes.append(Outcome(t_ms=r.t_ms, client=r.client, route=normalize_route(r.route), decision=decision))
    return outcomes


def format_outcome(outcome: Outcome) -> str:
    """"1500 a /x allow remaining=2" or "1600 a /x deny retry_after=400"."""
    return f"{outcome.t_ms} {outcome.client} {outcome.route} {describe(outcome.decision)}"
