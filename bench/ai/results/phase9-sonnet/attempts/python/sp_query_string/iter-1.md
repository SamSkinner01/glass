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
_SAFE = frozenset("ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-._~")


def _decode(text: str, start: int, end: int) -> str:
    """Decodes text[start:end]; positions in errors are indexes into text."""
    out = bytearray()
    i = start
    while i < end:
        c = text[i]
        if c == "+":
            out.append(32)
            i += 1
        elif c == "%":
            if i + 2 >= end:
                raise QueryError("bad_escape", i)
            h1, h2 = text[i + 1], text[i + 2]
            if h1 not in _HEX or h2 not in _HEX:
                raise QueryError("bad_escape", i)
            out.append(int(h1 + h2, 16))
            i += 3
        else:
            out.extend(c.encode("utf-8", "surrogatepass"))
            i += 1
    try:
        return out.decode("utf-8")
    except UnicodeDecodeError:
        raise QueryError("bad_utf8", start) from None


def parse_query(text: str) -> list[tuple[str, str]]:
    """Parses `text` into (key, value) pairs, in the order they appear; raises QueryError."""
    pairs: list[tuple[str, str]] = []
    pos = 0
    n = len(text)
    while pos <= n:
        amp = text.find("&", pos)
        seg_end = n if amp == -1 else amp
        if seg_end > pos:
            eq = text.find("=", pos, seg_end)
            if eq == -1:
                key = _decode(text, pos, seg_end)
                value = ""
            else:
                key = _decode(text, pos, eq)
                value = _decode(text, eq + 1, seg_end)
            pairs.append((key, value))
        pos = seg_end + 1
    return pairs


def _encode_part(s: str) -> str:
    out = []
    for ch in s:
        if ch in _SAFE:
            out.append(ch)
        elif ch == " ":
            out.append("+")
        else:
            for b in ch.encode("utf-8", "surrogatepass"):
                out.append(f"%{b:02X}")
    return "".join(out)


def encode_query(pairs: list[tuple[str, str]]) -> str:
    """Encodes pairs as `key=value`, joined by `&`."""
    return "&".join(f"{_encode_part(k)}={_encode_part(v)}" for k, v in pairs)
```
