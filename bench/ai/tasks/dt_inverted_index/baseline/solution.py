from dataclasses import dataclass


@dataclass(frozen=True)
class Doc:
    """A document to index."""
    id: int
    text: str


def _words(text: str) -> list[str]:
    out, cur = [], []
    for c in text:
        if c.isascii() and c.isalnum():
            cur.append(c.lower())
        elif cur:
            out.append("".join(cur))
            cur = []
    if cur:
        out.append("".join(cur))
    return out


def build_index(docs: list[Doc]) -> dict[str, list[int]]:
    """Maps each word to the ids of the documents that contain it."""
    index: dict[str, list[int]] = {}
    for d in docs:
        for w in _words(d.text):
            ids = index.setdefault(w, [])
            if d.id not in ids:
                ids.append(d.id)
    return {w: sorted(ids) for w, ids in index.items()}


def search(index: dict[str, list[int]], query: str) -> list[int]:
    """Ids of the documents that contain every word of `query`, ascending."""
    terms = _words(query)
    if not terms:
        return []
    result = list(index.get(terms[0], []))
    for t in terms[1:]:
        ids = set(index.get(t, []))
        result = [i for i in result if i in ids]
    return result
