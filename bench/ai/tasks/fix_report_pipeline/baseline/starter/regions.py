def region_key(name: str) -> str:
    """The key regions are compared by: lowercase, with the words separated by single spaces,
    so " North   EAST" and "north east" are the same region."""
    return " ".join(name.split()).lower()


def display_region(key: str) -> str:
    """How a region key is shown: each word starts with a capital, so "north east" is "North East"."""
    return " ".join(_capitalize(word) for word in key.split(" "))


def _capitalize(word: str) -> str:
    return word[:1].upper() + word[1:]
