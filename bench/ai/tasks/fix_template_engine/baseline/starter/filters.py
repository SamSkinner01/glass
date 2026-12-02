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
            return Piece(text=html_escape(piece.text), escaped=piece.escaped)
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
