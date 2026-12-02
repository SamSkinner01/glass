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
    and numbers must be whole (Number). `null` and fractional numbers raise ValueError."""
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
        if not math.isfinite(value) or value != math.floor(value) or abs(value) > 1.0e15:
            raise ValueError(f"{value} is not a whole number")
        return Number(value=int(value))
    if isinstance(value, str):
        return Text(value=value)
    if isinstance(value, list):
        return Items(items=[_convert(item) for item in value])
    return Record(fields={k: _convert(v) for k, v in value.items()})
