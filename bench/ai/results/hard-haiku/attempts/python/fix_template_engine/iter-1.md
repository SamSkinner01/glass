```python path=lexer.py
from dataclasses import dataclass

from errors import TemplateError
from source import Pos, advance, start


@dataclass(frozen=True)
class TextToken:
    """Text to copy to the output, with each `\\{{` already turned into `{{`."""
    text: str


@dataclass(frozen=True)
class TagToken:
    """A tag other than a comment: the text between `{{` and `}}`, trimmed, and where its `{{` is."""
    body: str
    pos: Pos


# A piece of a template's source.
Token = TextToken | TagToken


def tokenize(source: str) -> list[Token]:
    """Splits a template into text and tags; raises TemplateError.
    - A tag runs from `{{` to the next `}}`. A tag whose trimmed text starts with `!` is a comment:
      it may span lines and produces no token.
    - `\\{{` is the text `{{`, and starts no tag. A `\\` anywhere else is an ordinary character.
    - `}}` outside a tag is ordinary text.
    Adjacent text is merged into one token.
    """
    tokens: list[Token] = []
    text = ""
    pos = start()
    i = 0
    while i < len(source):
        if source[i] == "\\" and _opens_tag(source, i + 1):
            text += "{{"
            next = i + 3
        elif not _opens_tag(source, i):
            text += source[i]
            next = i + 1
        else:
            end = source.find("}}", i + 2)
            if end < 0:
                raise TemplateError("unclosed_tag", pos)
            body = source[i + 2:end].strip()
            if not body:
                raise TemplateError("empty_tag", pos)
            if body.startswith("!"):
                # A comment produces nothing and may span lines: step over all of it, keeping the
                # text around it merged.
                next = end + 2
                pos = advance(pos, source[i:next])
                i = next
                continue
            if text:
                tokens.append(TextToken(text=text))
                text = ""
            tokens.append(TagToken(body=body, pos=pos))
            next = end + 2
        pos = advance(pos, source[i:next])
        i = next
    if text:
        tokens.append(TextToken(text=text))
    return tokens


def _opens_tag(source: str, at: int) -> bool:
    return source.startswith("{{", at)
```

```python path=context.py
from value import Items, Record, Value


class Context:
    """The values a template can see while it renders: the data, then the value of each section
    entered, innermost last."""

    def __init__(self, frames: list[Value]):
        self.frames = frames

    @staticmethod
    def new(root: Value) -> "Context":
        """The context at the top of a template: just the data."""
        return Context([root])

    def with_frame(self, value: Value) -> "Context":
        """This context with `value` as the innermost frame (self is not changed)."""
        return Context(self.frames + [value])

    def current(self) -> Value:
        """The innermost frame's value, which `.` names."""
        return self.frames[-1]

    def lookup(self, path: list[str]) -> Value | None:
        """Looks up a dotted name, given as its parts ([] for `.`). The first part is searched for from
        the innermost frame outward; the first record with that field gives the value, and the later
        parts must each be a field of the value found so far."""
        if not path:
            return self.current()
        for frame in reversed(self.frames):
            found = _field(frame, path[0])
            if found is not None:
                return _descend(found, path[1:])
        return None


def _descend(value: Value, path: list[str]) -> Value | None:
    current = value
    for name in path:
        current = _field(current, name)
        if current is None:
            return None
    return current


def _field(value: Value, name: str) -> Value | None:
    if isinstance(value, Record):
        return value.fields.get(name)
    return None
```

```python path=filters.py
from dataclasses import dataclass


@dataclass(frozen=True)
class Upper:
    pass


@dataclass(frozen=True)
class Lower:
    pass


@dataclass(frozen=True)
class Trim:
    pass


@dataclass(frozen=True)
class Default:
    """Replaces empty text (or a missing value) with `text`."""
    text: str


@dataclass(frozen=True)
class Escape:
    """HTML-escapes the text."""


@dataclass(frozen=True)
class Raw:
    """Leaves the text as it is."""


# A filter in a variable tag: `{{ name | upper | default:none }}`.
Filter = Upper | Lower | Trim | Default | Escape | Raw


@dataclass(frozen=True)
class Piece:
    """The text of a variable while its filters run, and whether it's already escaped (or raw)."""
    text: str
    escaped: bool


def parse_filter(text: str) -> Filter | None:
    """Reads a filter as written between `|`s, already trimmed: `upper`, `lower`, `trim`, `escape`,
    `raw`, or `default:TEXT`, where TEXT is the rest of the filter with surrounding whitespace removed."""
    match text:
        case "upper":
            return Upper()
        case "lower":
            return Lower()
        case "trim":
            return Trim()
        case "escape":
            return Escape()
        case "raw":
            return Raw()
    if text.startswith("default:"):
        return Default(text=text[8:].strip())
    return None


def apply(filter: Filter, piece: Piece) -> Piece:
    """Runs one filter."""
    match filter:
        case Upper():
            return Piece(text=piece.text.upper(), escaped=piece.escaped)
        case Lower():
            return Piece(text=piece.text.lower(), escaped=piece.escaped)
        case Trim():
            return Piece(text=piece.text.strip(), escaped=piece.escaped)
        case Default(text=text):
            return Piece(text=text, escaped=piece.escaped) if piece.text == "" else piece
        case Escape():
            return Piece(text=html_escape(piece.text), escaped=True)
        case Raw():
            return Piece(text=piece.text, escaped=True)
    raise TypeError(f"not a filter: {filter!r}")


def is_default(filter: Filter) -> bool:
    """Whether a filter is `default`, which lets a variable have no value."""
    return isinstance(filter, Default)


_ENTITIES = {"&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;"}


def html_escape(text: str) -> str:
    """Replaces `&`, `<`, `>`, `"` and `'` with `&amp;`, `&lt;`, `&gt;`, `&quot;` and `&#39;`."""
    return "".join(_ENTITIES.get(c, c) for c in text)
```

```python path=value.py
import json
import math
from dataclasses import dataclass


@dataclass(frozen=True)
class Text:
    value: str


@dataclass(frozen=True)
class Number:
    value: int


@dataclass(frozen=True)
class Flag:
    value: bool


@dataclass(frozen=True)
class Items:
    items: list


@dataclass(frozen=True)
class Record:
    fields: dict


# The data a template is rendered with.
Value = Text | Number | Flag | Items | Record


def to_text(value: Value) -> str | None:
    """How a value prints: text as is, a number in decimal, a flag as "true" or "false".
    Lists and records don't print (None)."""
    match value:
        case Text(value=v):
            return v
        case Number(value=v):
            return str(v)
        case Flag(value=v):
            return "true" if v else "false"
        case Items() | Record():
            return None
    raise TypeError(f"not a value: {value!r}")


def truthy(value: Value) -> bool:
    """Whether a section shows: false, "", 0 and [] don't; everything else, records included, does."""
    match value:
        case Text(value=v):
            return v != ""
        case Number(value=v):
            return v != 0
        case Flag(value=v):
            return v
        case Items(items=items):
            return len(items) > 0
        case Record():
            return True
    raise TypeError(f"not a value: {value!r}")


def from_json(text: str) -> Value:
    """Converts JSON text: strings, booleans, arrays and objects map to Text, Flag, Items and Record,
    and whole numbers map to Number. `null` and fractional numbers raise ValueError."""
    try:
        parsed = json.loads(text)
    except json.JSONDecodeError as e:
        raise ValueError(f"invalid JSON: {e}") from None
    return _convert(parsed)


def _convert(value) -> Value:
    if value is None:
        raise ValueError("null is not supported")
    if isinstance(value, bool):
        return Flag(value=value)
    if isinstance(value, (int, float)):
        if not math.isfinite(value) or value != math.floor(value):
            raise ValueError(f"{value} is not a whole number")
        return Number(value=int(value))
    if isinstance(value, str):
        return Text(value=value)
    if isinstance(value, list):
        return Items(items=[_convert(item) for item in value])
    return Record(fields={k: _convert(v) for k, v in value.items()})
```
