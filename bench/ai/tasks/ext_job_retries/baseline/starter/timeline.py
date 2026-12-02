from dataclasses import dataclass

from events import Event


@dataclass(frozen=True)
class Scheduled:
    """An event and the virtual time it is due at."""

    at_ms: int
    event: Event


class Timeline:
    """Pending events in time order. Events due at the same time come out in the order they were pushed."""

    def __init__(self) -> None:
        self.items: list[Scheduled] = []

    def push(self, at_ms: int, event: Event) -> None:
        """Adds `event`, due at `at_ms`, after every pending event due at the same time or earlier."""
        i = len(self.items)
        while i > 0 and self.items[i - 1].at_ms > at_ms:
            i -= 1
        self.items.insert(i, Scheduled(at_ms=at_ms, event=event))

    def next_time(self) -> int | None:
        """When the earliest pending event is due."""
        return self.items[0].at_ms if self.items else None

    def pop(self) -> Scheduled | None:
        """Removes and returns the earliest pending event."""
        return self.items.pop(0) if self.items else None

    def __len__(self) -> int:
        """The number of pending events."""
        return len(self.items)
