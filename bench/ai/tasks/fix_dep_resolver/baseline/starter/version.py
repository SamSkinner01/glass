from dataclasses import dataclass


@dataclass(frozen=True)
class Version:
    """A release version, MAJOR.MINOR.PATCH."""

    major: int
    minor: int
    patch: int


def parse_version(text: str) -> Version | None:
    """Parses a release version, "MAJOR.MINOR.PATCH" (see `parse_partial` for the parts)."""
    parsed = parse_partial(text)
    if parsed is None or parsed[1] != 3:
        return None
    return parsed[0]


def parse_partial(text: str) -> tuple[Version, int] | None:
    """Parses a version with one to three parts, as constraints write them: "1", "1.2" or "1.2.3".

    Each part is 1 to 6 ASCII digits, without a leading zero unless the part is "0". Missing parts
    are 0. Also returns how many parts were given.
    """
    pieces = text.split(".")
    if len(pieces) > 3:
        return None
    numbers = []
    for piece in pieces:
        n = _part(piece)
        if n is None:
            return None
        numbers.append(n)
    given = len(numbers)
    while len(numbers) < 3:
        numbers.append(0)
    return Version(major=numbers[0], minor=numbers[1], patch=numbers[2]), given


def format_version(version: Version) -> str:
    """"1.10.0"."""
    return f"{version.major}.{version.minor}.{version.patch}"


def compare(a: Version, b: Version) -> int:
    """Orders two versions: negative when `a` is older than `b`, 0 when they're the same, positive
    when `a` is newer."""
    if a.major != b.major:
        return a.major - b.major
    left = f"{a.minor}.{a.patch}"
    right = f"{b.minor}.{b.patch}"
    if left < right:
        return -1
    if left > right:
        return 1
    return 0


def _part(text: str) -> int | None:
    if not text or len(text) > 6 or not all("0" <= c <= "9" for c in text):
        return None
    if len(text) > 1 and text[0] == "0":
        return None
    return int(text)
