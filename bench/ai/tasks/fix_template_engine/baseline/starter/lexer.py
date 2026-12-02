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
        next = i + 1
        if source[i] == "\\" and _opens_tag(source, i + 1):
            text += "{{"
            next = i + 2
        elif not _opens_tag(source, i):
            text += source[i]
        else:
            end = source.find("}}", i + 2)
            if end < 0:
                raise TemplateError("unclosed_tag", pos)
            body = source[i + 2:end].strip()
            if not body:
                raise TemplateError("empty_tag", pos)
            if text:
                tokens.append(TextToken(text=text))
                text = ""
            if body.startswith("!"):
                # Comments can be long: step over the whole comment at once.
                newlines = body.count("\n")
                pos = Pos(line=pos.line + newlines, column=pos.column + end + 2 - i)
                i = end + 2
                continue
            tokens.append(TagToken(body=body, pos=pos))
            next = end + 2
        pos = advance(pos, source[i:next])
        i = next
    if text:
        tokens.append(TextToken(text=text))
    return tokens


def _opens_tag(source: str, at: int) -> bool:
    return source.startswith("{{", at)
