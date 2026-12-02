from dataclasses import dataclass, field

from errors import TemplateError
from filters import Filter, parse_filter
from lexer import TagToken, TextToken, Token
from source import Pos, start


@dataclass(frozen=True)
class TextNode:
    text: str


@dataclass(frozen=True)
class VarNode:
    """`{{ name | filter | ... }}`. name is as written; path is its parts, [] for `.`."""
    name: str
    path: list[str]
    filters: list[Filter]
    pos: Pos


@dataclass(frozen=True)
class SectionNode:
    """`{{#name}}...{{/name}}`, or `{{^name}}...{{/name}}` when inverted."""
    name: str
    path: list[str]
    inverted: bool
    children: list
    pos: Pos


# A compiled piece of a template.
Node = TextNode | VarNode | SectionNode


@dataclass
class _Open:
    """A section whose closing tag hasn't been read yet."""
    name: str
    path: list[str]
    inverted: bool
    pos: Pos
    nodes: list = field(default_factory=list)


def parse(tokens: list[Token]) -> list[Node]:
    """Builds the tree of nodes from the tokens; raises TemplateError.
    - `{{#name}}` and `{{^name}}` open a section, and `{{/name}}` closes the section opened last,
      whose name must be written the same way ("mismatched" otherwise, "stray" if none is open).
      A section still open at the end is "unclosed", reported at the section opened last.
    - Any other tag is a variable: a name, then filters, separated by `|`.
    - A name is `.` or ASCII identifiers (a letter or `_`, then letters, digits and `_`) joined by
      `.`, with no spaces: `user.address.city`.
    """
    stack = [_Open(name="", path=[], inverted=False, pos=start())]
    for token in tokens:
        top = stack[-1]
        match token:
            case TextToken(text=text):
                top.nodes.append(TextNode(text=text))
            case TagToken(body=body, pos=pos):
                rest = body[1:].strip()
                if body.startswith("#") or body.startswith("^"):
                    path = parse_path(rest)
                    if path is None:
                        raise TemplateError("bad_name", pos, name=rest)
                    stack.append(_Open(name=rest, path=path, inverted=body.startswith("^"), pos=pos))
                elif body.startswith("/"):
                    if len(stack) == 1:
                        raise TemplateError("stray", pos, name=rest)
                    if top.name != rest:
                        raise TemplateError("mismatched", pos, expected=top.name, found=rest)
                    stack.pop()
                    stack[-1].nodes.append(SectionNode(name=top.name, path=top.path, inverted=top.inverted,
                                                       children=top.nodes, pos=top.pos))
                else:
                    top.nodes.append(_parse_var(body, pos))
    last = stack[-1]
    if len(stack) > 1:
        raise TemplateError("unclosed", last.pos, name=last.name)
    return last.nodes


def parse_path(name: str) -> list[str] | None:
    """The parts of a name: [] for `.`, ["user", "name"] for `user.name`; None if it isn't a valid name."""
    if name == ".":
        return []
    parts = name.split(".")
    return parts if all(_identifier(p) for p in parts) else None


def _parse_var(body: str, pos: Pos) -> VarNode:
    pieces = [p.strip() for p in body.split("|")]
    name = pieces[0]
    path = parse_path(name)
    if path is None:
        raise TemplateError("bad_name", pos, name=name)
    filters = []
    for text in pieces[1:]:
        f = parse_filter(text)
        if f is None:
            raise TemplateError("unknown_filter", pos, name=text)
        filters.append(f)
    return VarNode(name=name, path=path, filters=filters, pos=pos)


def _letter(c: str) -> bool:
    return "a" <= c <= "z" or "A" <= c <= "Z" or c == "_"


def _identifier(text: str) -> bool:
    return text != "" and _letter(text[0]) and all(_letter(c) or "0" <= c <= "9" for c in text)
