# Parse and encode URL query strings

Write the Python module `solution.py`. It turns a URL query string such as `"a=1&b=two%20words&flag"` into a list of key/value pairs, and back. Don't use `urllib.parse`; implement the rules below.

## What to implement

```python
class QueryError(Exception):
    """Why a query string couldn't be parsed.

    kind is "bad_escape" or "bad_utf8"; position is a 0-based character index into the text.
    """

    def __init__(self, kind: str, position: int):
        super().__init__(kind, position)
        self.kind = kind
        self.position = position


def parse_query(text: str) -> list[tuple[str, str]]:
    """Parses `text` into (key, value) pairs, in the order they appear; raises QueryError."""


def encode_query(pairs: list[tuple[str, str]]) -> str:
    """Encodes pairs as `key=value`, joined by `&`."""
```

Include the `QueryError` class exactly as shown.

## Parsing

- Split `text` on `&` into segments. Empty segments are skipped: `"&&a=1&&"` gives one pair, and `""` gives no pairs.
- In a segment, the **first** `=` separates the key from the value. A segment without `=` is a key with the value `""`. Later `=` characters belong to the value: `"eq=a=b"` gives `("eq", "a=b")`. The key may be empty: `"=v"` gives `("", "v")`.
- The key and the value are decoded separately, each into a sequence of bytes:
  - `+` stands for a space (byte 32);
  - `%` followed by two hexadecimal digits (`0-9`, `a-f`, `A-F`) stands for the byte with that value (`%20` is a space, `%c3%a9` is `é`);
  - every other character stands for its own UTF-8 bytes.

  The bytes must then form valid UTF-8, which is the decoded key or value.
- Duplicate keys are kept as separate pairs, in order.

## Errors

Segments are handled from left to right, and in each segment the key is decoded completely (including the UTF-8 check) before the value. Raise for the first problem found:

- `QueryError("bad_escape", position)`: a `%` is not followed by two hexadecimal digits within the same key or value. `position` is the 0-based character index of that `%` in `text`. Examples: `"a=%4g"` → position 2, `"a=%"` → position 2.
- `QueryError("bad_utf8", position)`: the decoded bytes of a key or value are not valid UTF-8. `position` is the character index in `text` where that key or value begins; for a value, that is the index just after its `=`. Examples: `"a=%FF"` → position 2, `"%FF=%G"` → position 0.

## Encoding

- Each pair becomes `key=value`, always with the `=` (`("flag", "")` becomes `"flag="`), and pairs are joined with `&`. No pairs give `""`.
- In keys and values, ASCII letters, ASCII digits and the four characters `-` `.` `_` `~` are written as they are; a space becomes `+`; every other character becomes its UTF-8 bytes, each written as `%` and two **uppercase** hexadecimal digits (`é` → `%C3%A9`, `&` → `%26`).

So `parse_query(encode_query(pairs))` always gives back `pairs`.
