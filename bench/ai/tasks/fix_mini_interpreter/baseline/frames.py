class Frame:
    """The variables of one scope while it runs, and the frame around it (None for the outermost).
    A frame stays as long as something refers to it, so a function can keep using the frame it was
    created in."""

    def __init__(self, parent: "Frame | None"):
        self.parent = parent
        self.vars: dict = {}

    def define(self, name: str, value):
        """Creates `name` in this frame, or replaces its value here."""
        self.vars[name] = value

    def get(self, depth: int, name: str):
        """The value of `name` in the frame `depth` frames out from this one."""
        return self._outward(depth).vars[name]

    def set(self, depth: int, name: str, value):
        """Changes `name` in the frame `depth` frames out from this one."""
        self._outward(depth).vars[name] = value

    def _outward(self, depth: int) -> "Frame":
        f = self
        for _ in range(depth):
            f = f.parent
        return f
