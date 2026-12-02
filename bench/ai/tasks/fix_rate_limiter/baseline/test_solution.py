import copy
import random

from bucket import Bucket
from config import Config, Limit, format_limit, parse_config
from decision import Allow, Deny, Exempt, describe, retry_after_ms
from limiter import Limiter
from names import normalize_route, valid_route
from replay import format_outcome, replay
from request_log import Request, parse_requests
from summary import summarize


def per_second(tokens, burst):
    return Limit(tokens=tokens, period_ms=1000, burst=burst)


def per_minute(tokens, burst):
    return Limit(tokens=tokens, period_ms=60000, burst=burst)


def only_default(limit):
    return Config(default=limit, routes={}, exempt=[])


def config_of(lines):
    return parse_config(lines)


def config_error(lines):
    try:
        parse_config(lines)
    except ValueError as e:
        return str(e)
    return "no error"


def log_error(lines):
    try:
        parse_requests(lines)
    except ValueError as e:
        return str(e)
    return "no error"


def decide(config, log):
    return [format_outcome(o) for o in replay(config, parse_requests(log))]


def allowed(decision):
    return isinstance(decision, (Allow, Exempt))


def test_config_parses_limits():
    lines = [
        "# limits",
        "",
        "default 10/s burst 20",
        "  route /api/search   2/s burst 5",
        "route /login 5/m burst 3",
        "\troute /export 1/h burst 1",
        "exempt ops-bot",
        "   # done",
    ]
    assert parse_config(lines) == Config(
        default=per_second(10, 20),
        routes={
            "/api/search": per_second(2, 5),
            "/login": per_minute(5, 3),
            "/export": Limit(tokens=1, period_ms=3600000, burst=1),
        },
        exempt=["ops-bot"],
    )
    assert format_limit(per_second(2, 5)) == "2/s burst 5"
    assert format_limit(per_minute(30, 10)) == "30/m burst 10"
    assert format_limit(Limit(tokens=1, period_ms=3600000, burst=1)) == "1/h burst 1"
    most = config_of(["default 10000/s burst 10000"])
    assert most.default == per_second(10000, 10000)
    assert most.routes == {}


def test_config_errors():
    d = "default 1/s burst 1"
    assert config_error([]) == "missing default"
    assert config_error(["# nothing", "route /a 1/s burst 1"]) == "missing default"
    assert config_error([d, "default 2/s burst 2"]) == "line 2: duplicate default"
    assert config_error([d, "", "default x burst 2"]) == "line 3: invalid rate `x`"
    assert config_error(["default 1/s"]) == "line 1: expected `default RATE burst N`"
    assert config_error(["default 1/s cap 3"]) == "line 1: expected `default RATE burst N`"
    for bad in ["0/s", "1/d", "1", "10001/s", "1/s/s", "/s", "+1/s", "1/S"]:
        assert config_error([f"default {bad} burst 1"]) == f"line 1: invalid rate `{bad}`"
    assert config_error(["default x burst 0"]) == "line 1: invalid rate `x`"
    for bad in ["0", "10001", "-1", "two"]:
        assert config_error([f"default 1/s burst {bad}"]) == f"line 1: invalid burst `{bad}`"
    assert config_error([d, "route api 1/s burst 1"]) == "line 2: route must start with `/`"
    assert config_error([d, "route /a 1/s"]) == "line 2: expected `route PATH RATE burst N`"
    assert config_error([d, "route api x burst 1"]) == "line 2: route must start with `/`"
    assert config_error([d, "route /a x burst 1"]) == "line 2: invalid rate `x`"
    assert config_error([d, "limit /a"]) == "line 2: unknown directive `limit`"
    assert config_error([d, "exempt"]) == "line 2: expected `exempt CLIENT`"
    assert config_error([d, "exempt a b"]) == "line 2: expected `exempt CLIENT`"
    assert config_error([d, "exempt Ops"]) == "line 2: invalid client `Ops`"
    assert config_error([d, "exempt ops", "exempt ops"]) == "line 3: duplicate exempt client `ops`"


def test_configured_routes_are_stored_normalized():
    config = config_of([
        "default 10/s burst 10",
        "route /Login/ 1/m burst 2",
        "route /API/Search//?v=2 2/s burst 5",
    ])
    assert config.routes == {"/login": per_minute(1, 2), "/api/search": per_second(2, 5)}
    assert config.limit_for("/login") == per_minute(1, 2)
    assert config.limit_for("/LOGIN/?next=/home") == per_minute(1, 2)
    assert config.limit_for("/api/search?q=x") == per_second(2, 5)
    assert config.limit_for("/api") == per_second(10, 10)


def test_duplicate_routes_are_found_after_normalizing():
    lines = ["default 1/s burst 1", "route /a 1/s burst 1", "route /A/ 2/s burst 2"]
    assert config_error(lines) == "line 3: duplicate route `/a`"
    query = ["default 1/s burst 1", "route /b?x=1 1/s burst 1", "route /b 1/s burst 1"]
    assert config_error(query) == "line 3: duplicate route `/b`"


def test_routes_are_normalized():
    assert normalize_route("/API/Search/?q=x") == "/api/search"
    assert normalize_route("/") == "/"
    assert normalize_route("///") == "/"
    assert normalize_route("/a//") == "/a"
    assert normalize_route("/a?b/") == "/a"
    assert normalize_route("/?x") == "/"
    assert normalize_route("/a/B") == "/a/b"
    assert valid_route("/x")
    assert not valid_route("x/")
    assert not valid_route("")


def test_unconfigured_routes_use_the_default():
    config = config_of(["route /a 1/s burst 1", "default 5/s burst 7"])
    assert config.limit_for("/b") == per_second(5, 7)
    assert config.limit_for("/a/b") == per_second(5, 7)
    assert config.limit_for("/A") == per_second(1, 1)


def test_a_new_bucket_starts_full():
    assert Bucket.full(per_second(2, 3), 50) == Bucket(milli_tokens=3000, updated_ms=50)
    limiter = Limiter(only_default(per_second(1, 3)))
    assert limiter.check("a", "/x", 10) == Allow(remaining=2)
    assert limiter.check("a", "/x", 10) == Allow(remaining=1)
    assert limiter.check("a", "/x", 10) == Allow(remaining=0)
    assert limiter.check("a", "/x", 10) == Deny(retry_after_ms=1000)
    assert limiter.bucket("a", "/x") == Bucket(milli_tokens=0, updated_ms=10)


def test_fractional_tokens_carry_over_between_requests():
    empty = Bucket(milli_tokens=0, updated_ms=0)
    one = per_second(1, 5)
    assert empty.refill(one, 600) == Bucket(milli_tokens=600, updated_ms=600)
    assert empty.refill(one, 600).refill(one, 1200) == Bucket(milli_tokens=1200, updated_ms=1200)
    assert empty.refill(per_minute(5, 5), 7000) == Bucket(milli_tokens=583, updated_ms=7000)
    assert empty.refill(per_second(3, 2), 1) == Bucket(milli_tokens=3, updated_ms=1)
    limiter = Limiter(only_default(per_second(2, 1)))
    assert limiter.check("a", "/x", 0) == Allow(remaining=0)
    assert limiter.check("a", "/x", 250) == Deny(retry_after_ms=250)
    assert limiter.check("a", "/x", 500) == Allow(remaining=0)


def test_a_bucket_never_holds_more_than_its_burst():
    limit = per_second(1, 2)
    partial = Bucket(milli_tokens=1500, updated_ms=0)
    assert partial.refill(limit, 10000) == Bucket(milli_tokens=2000, updated_ms=10000)
    assert partial.refill(limit, 500) == Bucket(milli_tokens=2000, updated_ms=500)
    assert partial.refill(limit, 499) == Bucket(milli_tokens=1999, updated_ms=499)
    limiter = Limiter(only_default(per_second(1, 3)))
    assert limiter.check("a", "/x", 0) == Allow(remaining=2)
    later = [limiter.check("a", "/x", 10000) for _ in range(5)]
    assert later == [
        Allow(remaining=2),
        Allow(remaining=1),
        Allow(remaining=0),
        Deny(retry_after_ms=1000),
        Deny(retry_after_ms=1000),
    ]


def test_retry_after_rounds_up_to_a_whole_millisecond():
    assert retry_after_ms(0, per_second(1, 1)) == 1000
    assert retry_after_ms(200, per_second(2, 1)) == 400
    assert retry_after_ms(201, per_second(2, 1)) == 400
    assert retry_after_ms(199, per_second(2, 1)) == 401
    assert retry_after_ms(0, per_minute(5, 1)) == 12000
    assert retry_after_ms(583, per_minute(5, 1)) == 5004
    assert retry_after_ms(999, Limit(tokens=3, period_ms=3600000, burst=1)) == 1200
    assert retry_after_ms(0, per_second(7, 1)) == 143
    assert retry_after_ms(999, per_second(1000, 1)) == 1


def test_decisions_are_described():
    assert describe(Allow(remaining=2)) == "allow remaining=2"
    assert describe(Deny(retry_after_ms=400)) == "deny retry_after=400"
    assert describe(Exempt()) == "exempt"


def test_buckets_are_kept_per_client_and_route():
    limiter = Limiter(only_default(per_second(1, 1)))
    assert limiter.check("a", "/x", 0) == Allow(remaining=0)
    assert limiter.check("a", "/x", 0) == Deny(retry_after_ms=1000)
    assert limiter.check("b", "/x", 0) == Allow(remaining=0)
    assert limiter.check("a", "/y", 0) == Allow(remaining=0)
    assert limiter.check("a", "/X/?page=2", 0) == Deny(retry_after_ms=1000)
    assert limiter.bucket("a", "/x/") == Bucket(milli_tokens=0, updated_ms=0)
    assert limiter.bucket("c", "/x") is None


def test_denied_requests_take_no_tokens():
    limiter = Limiter(only_default(per_second(2, 1)))
    assert limiter.check("a", "/x", 0) == Allow(remaining=0)
    assert limiter.check("a", "/x", 100) == Deny(retry_after_ms=400)
    assert limiter.check("a", "/x", 300) == Deny(retry_after_ms=200)
    assert limiter.bucket("a", "/x") == Bucket(milli_tokens=600, updated_ms=300)
    assert limiter.check("a", "/x", 500) == Allow(remaining=0)


def test_exempt_clients_are_never_limited():
    config = config_of(["default 1/s burst 1", "exempt ops", "exempt ci-2"])
    limiter = Limiter(config)
    for _ in range(5):
        assert limiter.check("ops", "/x", 0) == Exempt()
    assert limiter.bucket("ops", "/x") is None
    assert config.is_exempt("ci-2")
    assert not config.is_exempt("ops2")
    assert decide(config, ["t=0 client=ops route=/x", "t=0 client=ops route=/x"]) == [
        "0 ops /x exempt",
        "0 ops /x exempt",
    ]


def test_the_request_log_parses():
    lines = [
        "# replay",
        "t=0 client=a route=/x",
        "",
        "  route=/S?q=a=b   client=x_1 t=5  ",
        "client=a t=5 route=/x",
        "t=1000000000 client=b-2 route=/",
    ]
    assert parse_requests(lines) == [
        Request(t_ms=0, client="a", route="/x"),
        Request(t_ms=5, client="x_1", route="/S?q=a=b"),
        Request(t_ms=5, client="a", route="/x"),
        Request(t_ms=1000000000, client="b-2", route="/"),
    ]
    assert parse_requests([]) == []


def test_request_log_errors():
    assert log_error(["hello"]) == "line 1: expected `key=value`, got `hello`"
    assert log_error(["t=1 user=a route=/x"]) == "line 1: unknown field `user`"
    assert log_error(["t=1 client=a t=2 route=/x"]) == "line 1: duplicate field `t`"
    assert log_error(["client=a route=/x"]) == "line 1: missing field `t`"
    assert log_error(["t=1 route=/x"]) == "line 1: missing field `client`"
    assert log_error(["t=1 client=a"]) == "line 1: missing field `route`"
    for bad in ["-5", "1.5", "1000000001", "", "x"]:
        assert log_error([f"t={bad} client=a route=/x"]) == f"line 1: invalid time `{bad}`"
    assert log_error(["t=1 client=A route=/x"]) == "line 1: invalid client `A`"
    assert log_error(["t=1 client= route=/x"]) == "line 1: invalid client ``"
    assert log_error(["t=1 client=a route=x"]) == "line 1: invalid route `x`"
    assert log_error(["t=x client=B route=y"]) == "line 1: invalid time `x`"
    backwards = ["t=1000 client=a route=/x", "# later", "t=900 client=a route=/x"]
    assert log_error(backwards) == "line 3: time 900 is before 1000"


def test_replay_decides_every_request():
    config = config_of(["default 2/s burst 2", "route /login 1/m burst 1", "exempt ops"])
    log = [
        "t=0 client=a route=/Login",
        "t=0 client=a route=/home",
        "t=10 client=a route=/login/",
        "t=20 client=b route=/login",
        "t=30 client=a route=/home?tab=1",
        "t=40 client=a route=/HOME",
        "t=40 client=ops route=/login",
        "t=290 client=a route=/home",
        "t=60010 client=a route=/login",
    ]
    assert decide(config, log) == [
        "0 a /login allow remaining=0",
        "0 a /home allow remaining=1",
        "10 a /login deny retry_after=60000",
        "20 b /login allow remaining=0",
        "30 a /home allow remaining=0",
        "40 a /home deny retry_after=460",
        "40 ops /login exempt",
        "290 a /home deny retry_after=210",
        "60010 a /login allow remaining=0",
    ]


def test_the_summary_adds_up():
    config = config_of(["default 1/s burst 2", "exempt ops"])
    requests = parse_requests([
        "t=0 client=b route=/x",
        "t=0 client=a route=/y",
        "t=0 client=b route=/x",
        "t=0 client=b route=/x",
        "t=100 client=b route=/x",
        "t=100 client=ops route=/x",
        "t=200 client=a route=/Y/",
    ])
    assert summarize(replay(config, requests)) == [
        "a /y: 2 allowed, 0 denied",
        "b /x: 2 allowed, 2 denied, longest retry 1000 ms",
        "ops /x: 1 allowed, 0 denied",
        "total: 5 allowed, 2 denied",
    ]
    assert summarize([]) == ["total: 0 allowed, 0 denied"]


def test_reported_requests_600_ms_apart():
    log = ["t=0 client=a route=/x", "t=600 client=a route=/x", "t=1200 client=a route=/x"]
    assert decide(config_of(["default 1/s burst 1"]), log) == [
        "0 a /x allow remaining=0",
        "600 a /x deny retry_after=400",
        "1200 a /x allow remaining=0",
    ]


def test_reported_a_route_configured_with_capitals_and_a_slash():
    config = config_of(["default 10/s burst 10", "route /Login/ 1/m burst 2"])
    log = [
        "t=0 client=b route=/login",
        "t=1 client=b route=/login",
        "t=2 client=b route=/login",
        "t=3 client=b route=/login",
    ]
    assert decide(config, log) == [
        "0 b /login allow remaining=1",
        "1 b /login allow remaining=0",
        "2 b /login deny retry_after=60000",
        "3 b /login deny retry_after=60000",
    ]


def test_reported_retry_after_at_an_exact_boundary():
    log = ["t=0 client=a route=/x", "t=0 client=a route=/x", "t=1000 client=a route=/x"]
    assert decide(config_of(["default 1/s burst 1"]), log) == [
        "0 a /x allow remaining=0",
        "0 a /x deny retry_after=1000",
        "1000 a /x allow remaining=0",
    ]


def test_waiting_exactly_the_retry_after_is_enough():
    rng = random.Random(3)
    cases = [(1, 0, 1, []), (19, 2, 4, [0] * 10), (1, 2, 1, [2999] * 20), (7, 0, 3, [1] * 50), (2, 0, 1, [250] * 30)]
    for _ in range(95):
        gaps = [rng.randrange(0, 3000) for _ in range(rng.randrange(0, 40))]
        cases.append((rng.randrange(1, 20), rng.randrange(0, 3), rng.randrange(1, 5), gaps))
    for tokens, unit, burst, gaps in cases:
        period_ms = [1000, 60000, 3600000][unit]
        limiter = Limiter(only_default(Limit(tokens=tokens, period_ms=period_ms, burst=burst)))
        now = 0
        for g in gaps:
            now += g
            decision = limiter.check("a", "/x", now)
            if isinstance(decision, Allow):
                assert 0 <= decision.remaining < burst
            else:
                assert isinstance(decision, Deny)
                retry = decision.retry_after_ms
                assert retry >= 1
                early = copy.deepcopy(limiter)
                assert not allowed(early.check("a", "/x", now + retry - 1))
                on_time = copy.deepcopy(limiter)
                assert allowed(on_time.check("a", "/x", now + retry))
            held = limiter.bucket("a", "/x")
            assert held is not None
            assert 0 <= held.milli_tokens <= burst * 1000
            assert held.updated_ms == now
