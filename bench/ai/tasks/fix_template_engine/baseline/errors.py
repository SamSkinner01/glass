from source import Pos


class TemplateError(Exception):
    """Why a template couldn't be compiled or rendered. pos is where the tag's `{{` is.

    kind and details:
      "unclosed_tag": a `{{` with no `}}` after it
      "empty_tag": a tag with nothing but whitespace inside
      "bad_name": name; a tag whose name isn't `.` or a dotted name
      "unknown_filter": name
      "mismatched": expected, found; a closing tag that doesn't match the section opened last
      "stray": name; a closing tag with no section open
      "unclosed": name; a section still open at the end (pos is its opening tag)
      "missing": name; a variable with no value (and no `default` filter)
      "not_text": name; a variable whose value is a list or a record
    """

    def __init__(self, kind: str, pos: Pos, **details):
        super().__init__(kind, pos, details)
        self.kind = kind
        self.pos = pos
        self.details = details


def explain(error: TemplateError) -> str:
    """A message for people, starting with the position: "3:7: no value for `user.name`"."""
    d = error.details
    match error.kind:
        case "unclosed_tag":
            message = "`{{` is never closed"
        case "empty_tag":
            message = "empty tag"
        case "bad_name":
            message = f"invalid name `{d['name']}`"
        case "unknown_filter":
            message = f"unknown filter `{d['name']}`"
        case "mismatched":
            message = f"expected `{{{{/{d['expected']}}}}}`, found `{{{{/{d['found']}}}}}`"
        case "stray":
            message = f"`{{{{/{d['name']}}}}}` closes nothing"
        case "unclosed":
            message = f"section `{d['name']}` is never closed"
        case "missing":
            message = f"no value for `{d['name']}`"
        case "not_text":
            message = f"`{d['name']}` is a list or a record, not text"
        case _:
            raise ValueError(f"unknown TemplateError kind {error.kind!r}")
    return f"{error.pos.line}:{error.pos.column}: {message}"
