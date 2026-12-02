class QueryError(Exception):
    """Why a query string couldn't be parsed.

    kind is "bad_escape" or "bad_utf8"; position is a 0-based character index into the text.
    """

    def __init__(self, kind: str, position: int):
        super().__init__(kind, position)
        self.kind = kind
        self.position = position


HEX = "0123456789abcdefABCDEF"
UNRESERVED = set("ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-._~")


def _decode_part(text: str, start: int, end: int) -> str:
    out = bytearray()
    i = start
    while i < end:
        c = text[i]
        if c == "+":
            out.append(32)
            i += 1
        elif c == "%":
            if i + 2 >= end or text[i + 1] not in HEX or text[i + 2] not in HEX:
                raise QueryError("bad_escape", i)
            out.append(int(text[i + 1:i + 3], 16))
            i += 3
        else:
            out += c.encode("utf-8")
            i += 1
    try:
        return out.decode("utf-8")
    except UnicodeDecodeError:
        raise QueryError("bad_utf8", start) from None


def parse_query(text: str) -> list[tuple[str, str]]:
    """Parses `text` into (key, value) pairs in order; raises QueryError."""
    pairs = []
    start = 0
    while start <= len(text):
        end = text.find("&", start)
        if end < 0:
            end = len(text)
        if end > start:
            eq = text.find("=", start, end)
            if eq < 0:
                eq = end
            key = _decode_part(text, start, eq)
            value = _decode_part(text, eq + 1, end) if eq < end else ""
            pairs.append((key, value))
        start = end + 1
    return pairs


def _encode_part(text: str) -> str:
    out = []
    for c in text:
        if c in UNRESERVED:
            out.append(c)
        elif c == " ":
            out.append("+")
        else:
            out.extend(f"%{b:02X}" for b in c.encode("utf-8"))
    return "".join(out)


def encode_query(pairs: list[tuple[str, str]]) -> str:
    """Encodes pairs as `key=value` joined by `&`."""
    return "&".join(f"{_encode_part(k)}={_encode_part(v)}" for k, v in pairs)
