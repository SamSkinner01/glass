from dataclasses import dataclass, field

from jobs import Job, Step, parse_step, valid_name

# The longest time a config file may name, in milliseconds (one hour).
MAX_MS = 3_600_000


@dataclass
class Config:
    """A parsed config file.

    workers: how many workers run jobs; timeout_ms: an attempt that would run longer than this is
    stopped after this long and times out (None: no timeout); jobs: the jobs, in file order;
    max_retries: how many times a failed or timed-out job is tried again; backoff_ms: the wait
    before the first retry, each later retry waiting twice as long as the one before.
    """

    workers: int = 1
    timeout_ms: int | None = None
    jobs: list[Job] = field(default_factory=list)
    max_retries: int = 0
    backoff_ms: int = 1000


class ConfigError(Exception):
    """Why a config file was rejected.

    kind is one of "syntax" (text), "unknown_setting" (key), "duplicate_setting" (key),
    "bad_number" (key, value), "out_of_range" (key, value, min, max), "bad_name" (name),
    "duplicate_job" (name), "unknown_field" (field), "duplicate_field" (field), "bad_step" (step),
    "missing_field" (job, field), "needs_retries" or "no_jobs"; the names in parentheses are the keys of `fields`.
    line counts from 1, and is None for "no_jobs".
    """

    def __init__(self, kind: str, line: int | None = None, **fields):
        super().__init__(kind, line, fields)
        self.kind = kind
        self.line = line
        self.fields = fields


def explain(error: ConfigError) -> str:
    """A message for people, such as "line 2: unknown setting `retries`"."""
    f = error.fields
    line = error.line
    match error.kind:
        case "syntax":
            return f"line {line}: cannot parse `{f['text']}`"
        case "unknown_setting":
            return f"line {line}: unknown setting `{f['key']}`"
        case "duplicate_setting":
            return f"line {line}: `{f['key']}` is set twice"
        case "bad_number":
            return f"line {line}: `{f['key']}` must be a whole number, got `{f['value']}`"
        case "out_of_range":
            return f"line {line}: `{f['key']}` must be from {f['min']} to {f['max']}, got {f['value']}"
        case "bad_name":
            return f"line {line}: invalid job name `{f['name']}`"
        case "duplicate_job":
            return f"line {line}: job `{f['name']}` is defined twice"
        case "unknown_field":
            return f"line {line}: unknown job field `{f['field']}`"
        case "duplicate_field":
            return f"line {line}: job field `{f['field']}` is given twice"
        case "bad_step":
            return f"line {line}: script steps must be `ok` or `fail`, got `{f['step']}`"
        case "missing_field":
            return f"line {line}: job `{f['job']}` needs `{f['field']}`"
        case "needs_retries":
            return f"line {line}: `backoff_ms` needs `max_retries` above 0"
        case "no_jobs":
            return "no jobs defined"
    raise ValueError(f"unknown ConfigError kind {error.kind!r}")


def parse_config(text: str) -> Config:
    """Parses a config file: settings (`KEY = VALUE`) and jobs (`job NAME FIELD=VALUE ...`), one per
    line. Blank lines and lines starting with `#` are skipped. Raises ConfigError for the first
    problem in file order."""
    settings: dict[str, int] = {}
    set_on: dict[str, int] = {}
    jobs: list[Job] = []
    for i, raw in enumerate(text.splitlines()):
        line = i + 1
        trimmed = raw.strip()
        if not trimmed or trimmed.startswith("#"):
            continue
        if trimmed.split()[0] == "job":
            jobs.append(_parse_job(line, trimmed, [j.name for j in jobs]))
        else:
            key, value = _parse_setting(line, trimmed, settings)
            settings[key] = value
            set_on[key] = line
    max_retries = settings.get("max_retries", 0)
    if "backoff_ms" in set_on and max_retries == 0:
        raise ConfigError("needs_retries", set_on["backoff_ms"])
    if not jobs:
        raise ConfigError("no_jobs")
    return Config(
        workers=settings.get("workers", 1),
        timeout_ms=settings.get("timeout_ms"),
        jobs=jobs,
        max_retries=max_retries,
        backoff_ms=settings.get("backoff_ms", 1000),
    )


def _setting_range(key: str) -> tuple[int, int] | None:
    """The smallest and largest value of each setting."""
    match key:
        case "workers":
            return (1, 16)
        case "timeout_ms":
            return (1, MAX_MS)
        case "max_retries":
            return (0, 10)
        case "backoff_ms":
            return (1, 600_000)
    return None


def _parse_setting(line: int, text: str, seen: dict[str, int]) -> tuple[str, int]:
    pair = _split_pair(text)
    if pair is None:
        raise ConfigError("syntax", line, text=text)
    key, value = pair
    bounds = _setting_range(key)
    if bounds is None:
        raise ConfigError("unknown_setting", line, key=key)
    if key in seen:
        raise ConfigError("duplicate_setting", line, key=key)
    return key, _number(line, key, value, bounds[0], bounds[1])


def _parse_job(line: int, text: str, taken: list[str]) -> Job:
    words = text.split()
    if len(words) < 2:
        raise ConfigError("syntax", line, text=text)
    name = words[1]
    if not valid_name(name):
        raise ConfigError("bad_name", line, name=name)
    if name in taken:
        raise ConfigError("duplicate_job", line, name=name)
    at_ms, takes_ms, priority, script = 0, 0, 0, [Step.PASS]
    seen: list[str] = []
    for word in words[2:]:
        pair = _split_pair(word)
        if pair is None:
            raise ConfigError("syntax", line, text=word)
        key, value = pair
        if key in seen:
            raise ConfigError("duplicate_field", line, field=key)
        seen.append(key)
        match key:
            case "at":
                at_ms = _number(line, key, value, 0, MAX_MS)
            case "takes":
                takes_ms = _number(line, key, value, 1, MAX_MS)
            case "priority":
                priority = _number(line, key, value, 0, 9)
            case "script":
                script = _parse_script(line, value)
            case _:
                raise ConfigError("unknown_field", line, field=key)
    if "takes" not in seen:
        raise ConfigError("missing_field", line, job=name, field="takes")
    return Job(name=name, at_ms=at_ms, takes_ms=takes_ms, priority=priority, script=script)


def _split_pair(text: str) -> tuple[str, str] | None:
    """Splits `key=value` at the first `=`. Both sides are stripped and must not be empty."""
    if "=" not in text:
        return None
    key, value = text.split("=", 1)
    key, value = key.strip(), value.strip()
    if not key or not value:
        return None
    return key, value


def _number(line: int, key: str, value: str, low: int, high: int) -> int:
    """A whole number of at most nine digits, from `low` to `high`."""
    if not value or len(value) > 9 or not all("0" <= c <= "9" for c in value):
        raise ConfigError("bad_number", line, key=key, value=value)
    n = int(value)
    if n < low or n > high:
        raise ConfigError("out_of_range", line, key=key, value=n, min=low, max=high)
    return n


def _parse_script(line: int, text: str) -> list[Step]:
    """A comma-separated list of steps, `ok` or `fail`."""
    steps = []
    for word in text.split(","):
        step = parse_step(word)
        if step is None:
            raise ConfigError("bad_step", line, step=word)
        steps.append(step)
    return steps
