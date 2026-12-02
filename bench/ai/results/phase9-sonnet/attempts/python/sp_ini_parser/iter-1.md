```python path=solution.py
class IniError(Exception):
    """Why INI text couldn't be parsed.

    kind is "bad_section", "missing_equals" or "empty_key"; line is 1-based.
    """

    def __init__(self, kind: str, line: int):
        super().__init__(kind, line)
        self.kind = kind
        self.line = line


def parse_ini(text: str) -> dict[str, dict[str, str]]:
    """Parses INI text into sections of key/value pairs; raises IniError."""
    result: dict[str, dict[str, str]] = {}
    current = ""
    for number, raw in enumerate(text.split("\n"), start=1):
        line = raw.strip()
        if not line or line[0] in ";#":
            continue
        if line[0] == "[":
            if not line.endswith("]") or len(line) < 2:
                raise IniError("bad_section", number)
            name = line[1:-1].strip()
            if not name:
                raise IniError("bad_section", number)
            current = name
            result.setdefault(current, {})
            continue
        if "=" not in line:
            raise IniError("missing_equals", number)
        key, _, value = line.partition("=")
        key = key.strip()
        if not key:
            raise IniError("empty_key", number)
        value = value.strip()
        if len(value) >= 2 and value[0] == '"' and value[-1] == '"':
            value = value[1:-1]
        result.setdefault(current, {})[key] = value
    return result


def lookup(ini: dict[str, dict[str, str]], section: str, key: str) -> str | None:
    """The value of `key` in `section`, or None if either is missing."""
    sec = ini.get(section)
    if sec is None:
        return None
    return sec.get(key)
```
