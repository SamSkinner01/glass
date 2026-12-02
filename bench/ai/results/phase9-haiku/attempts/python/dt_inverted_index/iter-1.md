```python path=solution.py
import re
from dataclasses import dataclass


@dataclass(frozen=True)
class Doc:
    """A document to index."""
    id: int
    text: str


_WORD_RE = re.compile(r"[A-Za-z0-9]+")


def _words(text: str) -> list[str]:
    return [w.lower() for w in _WORD_RE.findall(text)]


def build_index(docs: list[Doc]) -> dict[str, list[int]]:
    """Maps each word to the ids of the documents that contain it."""
    postings: dict[str, set[int]] = {}
    for doc in docs:
        for word in _words(doc.text):
            postings.setdefault(word, set()).add(doc.id)
    return {word: sorted(ids) for word, ids in postings.items()}


def search(index: dict[str, list[int]], query: str) -> list[int]:
    """Ids of the documents that contain every word of `query`, ascending."""
    words = _words(query)
    if not words:
        return []
    result: set[int] | None = None
    for word in words:
        ids = set(index.get(word, []))
        result = ids if result is None else result & ids
        if not result:
            return []
    return sorted(result)
```
