```python path=solution.py
class QueryError(Exception):
    """Why a query string couldn't be parsed.

    kind is "bad_escape" or "bad_utf8"; position is a 0-based character index into the text.
    """

    def __init__(self, kind: str, position: int):
        super().__init__(kind, position)
        self.kind = kind
        self.position = position


_HEX = "0123456789abcdefABCDEF"
_SAFE = set("abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789-._~")


def _decode(text: str, lo: int, hi: int, error_position: int) -> str:
    """Decodes text[lo:hi] (a key or a value); error_position is where it begins."""
    out = bytearray()
    i = lo
    while i < hi:
        c = text[i]
        if c == "+":
            out.append(32)
            i += 1
        elif c == "%":
            if i + 2 >= hi or text[i + 1] not in _HEX or text[i + 2] not in _HEX:
                raise QueryError("bad_escape", i)
            out.append(int(text[i + 1:i + 3], 16))
            i += 3
        else:
            out.extend(c.encode("utf-8"))
            i += 1
    try:
        return out.decode("utf-8")
    except UnicodeDecodeError:
        raise QueryError("bad_utf8", error_position) from None


def parse_query(text: str) -> list[tuple[str, str]]:
    """Parses `text` into (key, value) pairs, in the order they appear; raises QueryError."""
    pairs: list[tuple[str, str]] = []
    offset = 0
    for seg in text.split("&"):
        start = offset
        offset += len(seg) + 1
        if not seg:
            continue
        eq = seg.find("=")
        key_end = len(seg) if eq == -1 else eq
        key = _decode(text, start, start + key_end, start)
        if eq == -1:
            value = ""
        else:
            value = _decode(text, start + eq + 1, start + len(seg), start + eq + 1)
        pairs.append((key, value))
    return pairs


def _encode_part(s: str) -> str:
    out = []
    for ch in s:
        if ch in _SAFE:
            out.append(ch)
        elif ch == " ":
            out.append("+")
        else:
            for b in ch.encode("utf-8"):
                out.append(f"%{b:02X}")
    return "".join(out)


def encode_query(pairs: list[tuple[str, str]]) -> str:
    """Encodes pairs as `key=value`, joined by `&`."""
    return "&".join(f"{_encode_part(k)}={_encode_part(v)}" for k, v in pairs)
```
