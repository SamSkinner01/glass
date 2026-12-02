def page_count(items: int, size: int) -> int:
    """How many pages `items` items fill at `size` per page. An empty list still has one page."""
    if items == 0:
        return 1
    return (items + size - 1) // size


def paginate(items: list, size: int) -> list[list]:
    """`items` in pages of `size`, the last one possibly shorter; `[[]]` when `items` is empty."""
    return [items[p * size:(p + 1) * size] for p in range(page_count(len(items), size))]
