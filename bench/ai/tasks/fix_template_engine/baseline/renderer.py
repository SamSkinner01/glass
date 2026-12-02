from context import Context
from errors import TemplateError
from filters import Filter, Piece, apply, html_escape, is_default
from parser import Node, SectionNode, TextNode, VarNode
from source import Pos
from value import Items, to_text, truthy


def render_nodes(nodes: list[Node], ctx: Context) -> str:
    """Renders nodes in a context, in order; raises TemplateError."""
    out = []
    for node in nodes:
        match node:
            case TextNode(text=text):
                out.append(text)
            case VarNode(name=name, path=path, filters=filters, pos=pos):
                out.append(_render_var(name, path, filters, pos, ctx))
            case SectionNode(path=path, inverted=inverted, children=children):
                out.append(_render_section(path, inverted, children, ctx))
    return "".join(out)


def _render_var(name: str, path: list[str], filters: list[Filter], pos: Pos, ctx: Context) -> str:
    """A variable: its value as text ("missing" if it has none, unless a `default` filter is given, in
    which case it starts as ""; "not_text" for a list or record), then each filter from left to
    right, then HTML escaping unless an `escape` or `raw` filter already ran."""
    value = ctx.lookup(path)
    if value is None:
        if not any(is_default(f) for f in filters):
            raise TemplateError("missing", pos, name=name)
        text = ""
    else:
        text = to_text(value)
        if text is None:
            raise TemplateError("not_text", pos, name=name)
    piece = Piece(text=text, escaped=False)
    for f in filters:
        piece = apply(f, piece)
    return piece.text if piece.escaped else html_escape(piece.text)


def _render_section(path: list[str], inverted: bool, children: list[Node], ctx: Context) -> str:
    """A section renders its children once per item of a list, with the item as the innermost frame,
    or once with the value as the innermost frame for any other truthy value; a missing or falsy
    value renders nothing. An inverted section renders its children once, in the same context, when
    the value is missing or falsy."""
    value = ctx.lookup(path)
    if inverted:
        show = value is None or not truthy(value)
        return render_nodes(children, ctx) if show else ""
    if value is None:
        return ""
    if isinstance(value, Items):
        return "".join(render_nodes(children, ctx.with_frame(item)) for item in value.items)
    return render_nodes(children, ctx.with_frame(value)) if truthy(value) else ""
