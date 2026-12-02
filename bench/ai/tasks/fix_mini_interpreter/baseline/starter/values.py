"""The values a program computes with: Python ints, bools, strs, None (nil) and lists, plus
Closure and Builtin. Lists are never changed in place."""
from dataclasses import dataclass

from tokens import quote


@dataclass(eq=False)
class Closure:
    """A function written in the program. name is "" for a function literal; env is the frame it
    was created in. A closure equals only itself."""
    name: str
    params: list
    body: list
    env: object


@dataclass(frozen=True)
class Builtin:
    """A builtin function."""
    name: str


def is_int(v) -> bool:
    return type(v) is int


def is_bool(v) -> bool:
    return type(v) is bool


def is_str(v) -> bool:
    return type(v) is str


def is_list(v) -> bool:
    return type(v) is list


def type_name(v) -> str:
    """The name of a value's type in error messages."""
    if is_bool(v):
        return "bool"
    if is_int(v):
        return "int"
    if is_str(v):
        return "string"
    if v is None:
        return "nil"
    if is_list(v):
        return "list"
    return "function"


def display(v) -> str:
    """How `print` and `str` show a value. A string shows as itself, except inside a list, where it
    is quoted."""
    if is_bool(v):
        return "true" if v else "false"
    if is_int(v) or is_str(v):
        return str(v)
    if v is None:
        return "nil"
    if is_list(v):
        return "[" + ", ".join(quote(x) if is_str(x) else display(x) for x in v) + "]"
    if isinstance(v, Closure):
        return f"<fn {v.name}>" if v.name else "<fn>"
    return f"<builtin {v.name}>"


def equal(a, b) -> bool:
    """`==` on values: the same type and the same value, item by item for lists. A function equals
    only itself, and a builtin equals the builtin of the same name."""
    if type(a) is not type(b):
        return False
    if is_list(a):
        return len(a) == len(b) and all(equal(x, y) for x, y in zip(a, b))
    if isinstance(a, Closure):
        return a is b
    return a == b
