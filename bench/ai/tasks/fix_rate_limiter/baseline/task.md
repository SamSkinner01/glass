# Fix the rate limiter

The package below replays a request log through token-bucket rate limits, one bucket per client and route, and prints a decision for every request and a summary. Users have reported wrong decisions. Find and fix the bugs so that every function behaves as described here. Keep all signatures as they are.

The code is split across nine modules:

- `names.py`: `normalize_route`, `valid_route` and `valid_client`.
- `config.py`: `MAX_COUNT`, the frozen dataclass `Limit(tokens, period_ms, burst)`, the dataclass `Config(default, routes, exempt)` (methods `limit_for` and `is_exempt`), `parse_config(lines) -> Config`, which raises `ValueError`, and `format_limit`.
- `bucket.py`: `MILLI` and the frozen dataclass `Bucket(milli_tokens, updated_ms)` (`Bucket.full(limit, now_ms)`, `refill(limit, now_ms)`, `whole_tokens()`).
- `decision.py`: the frozen dataclasses `Allow(remaining)`, `Deny(retry_after_ms)` and `Exempt()`, their union `Decision`, `retry_after_ms(milli_tokens, limit) -> int` and `describe`.
- `limiter.py`: `Limiter` (`Limiter(config)`, `check(client, route, now_ms) -> Decision`, `bucket(client, route) -> Bucket | None`).
- `request_log.py`: `MAX_TIME_MS`, the frozen dataclass `Request(t_ms, client, route)` and `parse_requests(lines) -> list[Request]`, which raises `ValueError`.
- `replay.py`: the frozen dataclass `Outcome(t_ms, client, route, decision)`, `replay(config, requests) -> list[Outcome]` and `format_outcome`.
- `summary.py`: `summarize(outcomes) -> list[str]`.
- `main.py`: the entry point, which reads the config, a line `---` and the request log from standard input.

## Intended behavior

**Names.** `normalize_route(route)` is the part of `route` before its first `?`, lowercased, with every trailing `/` removed, except that a route made only of slashes becomes `/`: `"/API/Search/?q=x"` becomes `"/api/search"`. `valid_route` requires a leading `/`. A valid client name (`valid_client`) is 1 to 32 characters, each a lowercase ASCII letter, a digit, `-` or `_`.

**Config.** `parse_config` reads one directive per line. Each line is trimmed; blank lines and lines starting with `#` are skipped; words are separated by any whitespace. L below is the line's number, counting every line from 1, and the first error found is raised as `ValueError` with the message given.
- `default RATE burst N` must be exactly four words with `burst` third, or it is ``"line L: expected `default RATE burst N`"``. Then RATE and N are checked, then a second `default` is `"line L: duplicate default"`.
- `route PATH RATE burst N` must be exactly five words with `burst` fourth, or ``"line L: expected `route PATH RATE burst N`"``. Then PATH must start with `/` (``"line L: route must start with `/`"``), then RATE and N are checked. The route is stored in `Config.routes` under `normalize_route(PATH)`; if a route with the same normalized form came before, it is ``"line L: duplicate route `P`"`` with P the normalized form.
- `exempt CLIENT` must be exactly two words (``"line L: expected `exempt CLIENT`"``); CLIENT must be valid (``"line L: invalid client `C`"``) and not already exempt (``"line L: duplicate exempt client `C`"``). `Config.exempt` lists the clients in config order.
- Any other first word is ``"line L: unknown directive `W`"``.
- RATE is `COUNT/UNIT`, where COUNT is digits only with a value from 1 to 10000 and UNIT is `s`, `m` or `h`; anything else is ``"line L: invalid rate `RATE`"``. N is digits only from 1 to 10000, else ``"line L: invalid burst `N`"``. The limit is `Limit(tokens=COUNT, period_ms=P, burst=N)` with P 1000, 60000 or 3600000.
- With no `default` line at all, the error is `"missing default"`.

`config.limit_for(route)` is the limit stored under `normalize_route(route)`, or the default limit. `config.is_exempt(client)` says whether the client is listed. `format_limit` writes a limit back: `"2/s burst 5"`, `"5/m burst 3"`, `"1/h burst 1"`.

**Buckets.** Tokens are counted in milli-tokens (`MILLI` = 1000 per token), and every request costs one token. A `Bucket` holds `milli_tokens` and `updated_ms`, the time it was last refilled.
- `Bucket.full(limit, t)` holds `burst × 1000` milli-tokens, updated at t.
- `bucket.refill(limit, t)` (t is never earlier than `updated_ms`) returns a new bucket with ⌊elapsed × tokens × 1000 / period_ms⌋ milli-tokens added, where elapsed = t − `updated_ms`: fractions of a token carry over to the next refill, and only fractions of a milli-token are dropped. The result is capped at `burst × 1000`: a bucket never holds more than `burst` tokens. `updated_ms` becomes t. For example, at 1 token per second an empty bucket refilled 600 ms later holds 600 milli-tokens, and refilled again 600 ms after that holds 1200 (if the burst allows).
- `whole_tokens()` is `milli_tokens // 1000`.

**Decisions.** `limiter.check(c, r, t)` (t is never earlier than the time of the limiter's previous request):
- If c is exempt, the decision is `Exempt()`, and no bucket is created or changed.
- Otherwise it uses the bucket of (c, `normalize_route(r)`) and the limit `config.limit_for(r)`. On the first request of that pair the bucket is created full at t; otherwise it is refilled to t. If it then holds at least 1000 milli-tokens, the request takes 1000 and the decision is `Allow(remaining=W)`, W being the whole tokens left. Otherwise nothing is taken and the decision is `Deny(retry_after_ms=retry_after_ms(milli_tokens, limit))`. Either way the bucket is kept with its new contents and time.
- `retry_after_ms(m, limit)`, for 0 ≤ m < 1000, is the smallest whole number of milliseconds after which a refill brings the bucket to at least 1000 milli-tokens: ⌈(1000 − m) × period_ms / (tokens × 1000)⌉. So a client that waits exactly the retry-after is allowed, and one that comes back a millisecond sooner is denied.
- `limiter.bucket(c, r)` is the stored bucket of (c, `normalize_route(r)`), or `None` if there is none.
- `describe` gives `"allow remaining=2"`, `"deny retry_after=400"` or `"exempt"`.

**Request log.** `parse_requests` trims each line and skips blank lines and lines starting with `#`. A request line is words separated by any whitespace, each `key=value`, split at the first `=`; the keys are `t`, `client` and `route`, in any order. Errors, raised as `ValueError` with the prefix `"line L: "` and checked in this order: each word from left to right, a word without `=` (``"expected `key=value`, got `W`"``), an unknown key (``"unknown field `K`"``) or a repeated key (``"duplicate field `K`"``); then ``"missing field `t`"``, ``"missing field `client`"``, ``"missing field `route`"``; then the values: ``"invalid time `V`"`` unless the time is 1 to 10 digits with a value of at most 1000000000, ``"invalid client `V`"``, ``"invalid route `V`"``; then `"time T is before T0"` when T is earlier than the previous request's time T0. `Request.route` is the route as written.

**Replay and summary.** `replay` runs the requests in order through a new limiter. Each `Outcome` holds the request's time, client, normalized route and decision. `format_outcome` gives `"1500 a /x allow remaining=2"`. `summarize` gives one line per client and route, sorted by client, then route, `"a /login: 2 allowed, 3 denied, longest retry 59000 ms"` (the largest retry-after of its denied requests; from `", longest"` on is left out when none were denied), then `"total: 5 allowed, 3 denied"`. Exempt requests count as allowed.

## Reported problems

1. With the config `default 1/s burst 1`, the log

   ```
   t=0 client=a route=/x
   t=600 client=a route=/x
   t=1200 client=a route=/x
   ```

   is decided `0 a /x allow remaining=0`, `600 a /x deny retry_after=1001`, `1200 a /x deny retry_after=1001`. The client sends one request every 0.6 s against a limit of one per second, and only the first one gets through.
2. With the config

   ```
   default 10/s burst 10
   route /Login/ 1/m burst 2
   ```

   client `b` sends four requests to `/login` at t=0, 1, 2 and 3, and they are decided `allow remaining=9`, `allow remaining=8`, `allow remaining=7` and `allow remaining=6`.
3. With the config `default 1/s burst 1`, requests from `a` to `/x` at t=0, t=0 and t=1000 are decided `allow remaining=0`, `deny retry_after=1001` and `allow remaining=0`: the client was told to wait 1001 ms but was let through after 1000.

There may be more than one bug behind these reports, and the reports may not show every bug. The hidden tests call `parse_config`, `format_limit`, `limit_for`, `is_exempt`, `normalize_route`, `valid_route`, `Bucket.full`, `refill`, `retry_after_ms`, `describe`, `Limiter`, `check`, `bucket`, `parse_requests`, `replay`, `format_outcome` and `summarize` (positionally, in the parameter order above), deep-copy a `Limiter` with `copy.deepcopy`, and compare against `Limit`, `Config`, `Bucket`, `Request`, `Allow`, `Deny` and `Exempt` values built with keyword arguments. Reply with every file you change, in full.
