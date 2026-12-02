from errors import Diagnostic
from position import Pos
from values import display, is_int, is_list, is_str, type_name

# The builtin functions, which live in the scope around the program's top level.
BUILTINS = ["len", "print", "push", "range", "str"]


def arity_message(expected: int, got: int) -> str:
    """ "expected 1 argument, got 2", "expected 2 arguments, got 0"."""
    noun = "argument" if expected == 1 else "arguments"
    return f"expected {expected} {noun}, got {got}"


def print_line(args: list) -> str:
    """The line `print(args)` writes: each argument as `display` shows it, separated by spaces,
    then a newline."""
    return " ".join(display(a) for a in args) + "\n"


def call_builtin(name: str, args: list, pos: Pos):
    """Calls a builtin other than `print`; raises Diagnostic. `pos` is the call's `(`, for errors."""
    wanted = 1 if name in ("len", "str") else 2
    if len(args) != wanted:
        raise Diagnostic(pos, arity_message(wanted, len(args)))
    if name == "len":
        if is_list(args[0]) or is_str(args[0]):
            return len(args[0])
        raise Diagnostic(pos, f"`len` needs a list or a string, got {type_name(args[0])}")
    if name == "str":
        return display(args[0])
    if name == "push":
        if is_list(args[0]):
            return args[0] + [args[1]]
        raise Diagnostic(pos, f"`push` needs a list, got {type_name(args[0])}")
    if name == "range":
        for a in args:
            if not is_int(a):
                raise Diagnostic(pos, f"`range` needs ints, got {type_name(a)}")
        return list(range(args[0], args[1]))
    raise AssertionError(f"unknown builtin {name}")
