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
        """Looks up a dotted name, given as its parts ([] for `.`)."""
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
