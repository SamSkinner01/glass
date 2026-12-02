from dataclasses import dataclass

from context import Context
from errors import TemplateError, explain
from lexer import tokenize
from parser import Node, parse
from renderer import render_nodes
from value import Value


@dataclass(frozen=True)
class Template:
    """A compiled template, ready to render with any data."""
    nodes: list[Node]


def compile_template(source: str) -> Template:
    """Compiles a template's source; raises TemplateError."""
    return Template(nodes=parse(tokenize(source)))


def render(template: Template, data: Value) -> str:
    """Renders a compiled template with `data` as the outermost frame; raises TemplateError."""
    return render_nodes(template.nodes, Context.new(data))


def render_string(source: str, data: Value) -> str:
    """Compiles and renders in one step; raises ValueError with the error as `explain` puts it."""
    try:
        return render(compile_template(source), data)
    except TemplateError as e:
        raise ValueError(explain(e)) from None
