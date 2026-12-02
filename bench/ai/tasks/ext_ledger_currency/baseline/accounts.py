ROOTS = ["Assets", "Liabilities", "Equity", "Income", "Expenses"]
"""The top-level accounts every account name starts with."""


def valid_account(name: str) -> bool:
    """Whether `name` is a valid account name: segments separated by `:`, the first one of ROOTS,
    each an uppercase ASCII letter followed by ASCII letters, digits or `-`."""
    segments = name.split(":")
    return segments[0] in ROOTS and all(_valid_segment(s) for s in segments)


def depth(name: str) -> int:
    """How deep an account is: "Assets" is 0, "Assets:Bank:Checking" is 2."""
    return name.count(":")


def leaf(name: str) -> str:
    """The last segment of an account name: "Checking" for "Assets:Bank:Checking"."""
    return name.split(":")[-1]


def lineage(name: str) -> list[str]:
    """The account and its ancestors, top level first:
    ["Assets", "Assets:Bank", "Assets:Bank:Checking"] for "Assets:Bank:Checking"."""
    segments = name.split(":")
    return [":".join(segments[: i + 1]) for i in range(len(segments))]


def within(name: str, root: str) -> bool:
    """Whether `name` is `root` itself or an account below it."""
    return name == root or name.startswith(root + ":")


def tree_key(name: str) -> list[str]:
    """The sort key that lists every account right after its parent."""
    return name.split(":")


def _valid_segment(segment: str) -> bool:
    if not segment or not ("A" <= segment[0] <= "Z"):
        return False
    return all("A" <= c <= "Z" or "a" <= c <= "z" or "0" <= c <= "9" or c == "-" for c in segment)
