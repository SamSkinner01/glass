The bugs: refill divided before multiplying and never capped at the burst, route configs were keyed by the raw path instead of the normalized one, `retry_after_ms` rounded down and added 1 instead of rounding up, and counts with leading zeros longer than five digits were rejected.

```glass path=src/bucket.gls
use config.{Limit}

/// Milli-tokens per token. A request costs one token.
pub const MILLI: Int = 1000

/// A token bucket for one client on one route. It counts milli-tokens, so the fraction of a
/// token that refills between two requests isn't lost.
pub struct Bucket {
    milli_tokens: Int,
    updated_ms: Int,
}

impl Bucket {
    /// A full bucket at `now_ms`, as at a client's first request on a route.
    pub fn full(limit: Limit, now_ms: Int) -> Self {
        Bucket { milli_tokens: limit.burst * MILLI, updated_ms: now_ms }
    }

    /// The bucket at `now_ms`, refilled at the limit's rate for the time since it was last
    /// updated, and never holding more than `burst` tokens.
    pub fn refill(self, limit: Limit, now_ms: Int) -> Bucket
        requires now_ms >= self.updated_ms
    {
        let elapsed = now_ms - self.updated_ms
        let added = elapsed * limit.tokens * MILLI / limit.period_ms
        let cap = limit.burst * MILLI
        let total = (self.milli_tokens + added).min(cap)
        Bucket { milli_tokens: total, updated_ms: now_ms }
    }

    /// The whole tokens in the bucket.
    pub fn whole_tokens(self) -> Int {
        self.milli_tokens / MILLI
    }
}
```

```glass path=src/config.gls
use names.{normalize_route, valid_client, valid_route}

/// The largest count a rate or a burst may name.
pub const MAX_COUNT: Int = 10000

/// A rate limit: on average `tokens` requests every `period_ms` milliseconds, and at most
/// `burst` requests at once.
pub struct Limit {
    tokens: Int,
    period_ms: Int,
    burst: Int,
}

/// The limit of every configured route, by normalized route, the default limit for all
/// other routes, and the clients that are never limited, in config order.
pub struct Config {
    default: Limit,
    routes: Map[String, Limit],
    exempt: List[String],
}

impl Config {
    /// The limit for a requested route: the configured limit of its normalized form, or the
    /// default when that isn't configured.
    pub fn limit_for(self, route: String) -> Limit {
        self.routes.get(normalize_route(route)).unwrap_or(self.default)
    }

    /// Whether `client` is exempt from every limit.
    pub fn is_exempt(self, client: String) -> Bool {
        self.exempt.contains(client)
    }
}

/// Parses the config, one directive per line:
///
///   default RATE burst N
///   route PATH RATE burst N
///   exempt CLIENT
///
/// Words are separated by any whitespace. Blank lines and lines whose first non-blank
/// character is `#` are skipped. RATE is COUNT/UNIT with UNIT `s`, `m` or `h`; COUNT and N
/// are whole numbers from 1 to MAX_COUNT. Errors name the line: "line 3: invalid rate `x`".
pub fn parse_config(lines: List[String]) -> Result[Config, String] {
    var default: Option[Limit] = None
    var routes: Map[String, Limit] = [:]
    var exempt: List[String] = []
    for (i, raw) in lines.enumerate() {
        let line = raw.trim()
        if line.is_empty() || line.starts_with("#") {
            continue
        }
        let at = "line ${i + 1}"
        let words = line.split_whitespace()
        match words[0] {
            "default" => {
                if words.len() != 4 || words[2] != "burst" {
                    return Err("${at}: expected `default RATE burst N`")
                }
                let limit = parse_limit(rate: words[1], burst: words[3])
                    .map_err(fn(e) => "${at}: ${e}")?
                if default.is_some() {
                    return Err("${at}: duplicate default")
                }
                default = Some(limit)
            },
            "route" => {
                if words.len() != 5 || words[3] != "burst" {
                    return Err("${at}: expected `route PATH RATE burst N`")
                }
                let path = words[1]
                if !valid_route(path) {
                    return Err("${at}: route must start with `/`")
                }
                let limit = parse_limit(rate: words[2], burst: words[4])
                    .map_err(fn(e) => "${at}: ${e}")?
                let key = normalize_route(path)
                if routes.contains_key(key) {
                    return Err("${at}: duplicate route `${key}`")
                }
                routes[key] = limit
            },
            "exempt" => {
                if words.len() != 2 {
                    return Err("${at}: expected `exempt CLIENT`")
                }
                let client = words[1]
                if !valid_client(client) {
                    return Err("${at}: invalid client `${client}`")
                }
                if exempt.contains(client) {
                    return Err("${at}: duplicate exempt client `${client}`")
                }
                exempt.push(client)
            },
            other => return Err("${at}: unknown directive `${other}`"),
        }
    }
    let default = default.ok_or("missing default")?
    Ok(Config { default, routes, exempt })
}

/// A limit written the way the config writes it: "2/s burst 5", "30/m burst 10", "1/h burst 1".
pub fn format_limit(limit: Limit) -> String {
    let unit = match limit.period_ms {
        1000 => "s",
        60000 => "m",
        _ => "h",
    }
    "${limit.tokens}/${unit} burst ${limit.burst}"
}

fn parse_limit(rate: String, burst: String) -> Result[Limit, String] {
    let parts = rate.split("/")
    if parts.len() != 2 {
        return Err("invalid rate `${rate}`")
    }
    let tokens = parse_count(parts[0]).ok_or("invalid rate `${rate}`")?
    let period_ms = match parts[1] {
        "s" => 1000,
        "m" => 60000,
        "h" => 3600000,
        _ => return Err("invalid rate `${rate}`"),
    }
    let burst = parse_count(burst).ok_or("invalid burst `${burst}`")?
    Ok(Limit { tokens, period_ms, burst })
}

/// Digits only, from 1 to MAX_COUNT.
fn parse_count(text: String) -> Option[Int] {
    if text.is_empty() || !text.chars().all(fn(c) => c.is_digit()) {
        return None
    }
    let n = text.parse_int()?
    if n < 1 || n > MAX_COUNT {
        return None
    }
    Some(n)
}
```

```glass path=src/decision.gls
use bucket.{MILLI}
use config.{Limit}

/// What the limiter decided for one request.
pub enum Decision {
    /// Let through; `remaining` whole tokens are left in the bucket.
    Allow(remaining: Int),
    /// Turned away; the bucket holds a whole token again after `retry_after_ms`.
    Deny(retry_after_ms: Int),
    /// Let through without a bucket: the client is exempt.
    Exempt,
}

/// How many milliseconds until a bucket holding `milli_tokens` (less than one token) holds a
/// whole token again at the limit's refill rate: the smallest whole number of milliseconds.
pub fn retry_after_ms(milli_tokens: Int, limit: Limit) -> Int
    requires milli_tokens >= 0, milli_tokens < MILLI
{
    let needed = MILLI - milli_tokens
    let divisor = limit.tokens * MILLI
    let total = needed * limit.period_ms
    (total + divisor - 1) / divisor
}

/// "allow remaining=2", "deny retry_after=400" or "exempt".
pub fn describe(decision: Decision) -> String {
    match decision {
        Decision.Allow(remaining) => "allow remaining=${remaining}",
        Decision.Deny(retry_after_ms) => "deny retry_after=${retry_after_ms}",
        Decision.Exempt => "exempt",
    }
}
```
