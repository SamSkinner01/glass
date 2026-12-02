# Inverted index

Write the Python module `solution.py`. It builds a search index that maps each word to the documents containing it, and answers queries against it.

## What to implement

```python
from dataclasses import dataclass


@dataclass(frozen=True)
class Doc:
    """A document to index."""
    id: int
    text: str


def build_index(docs: list[Doc]) -> dict[str, list[int]]:
    """Maps each word to the ids of the documents that contain it."""


def search(index: dict[str, list[int]], query: str) -> list[int]:
    """Ids of the documents that contain every word of `query`, ascending."""
```

Include `Doc` exactly as shown.

## Words

A **word** is a maximal run of ASCII letters (`a`–`z`, `A`–`Z`) and ASCII digits (`0`–`9`), lowercased. Every other character, including spaces, punctuation and non-ASCII letters such as `é`, separates words. So `"e-mail: X2@y.com café"` has the words `e`, `mail`, `x2`, `y`, `com` and `caf`.

## `build_index`

- The index has one key per distinct word in any document.
- Each key's list holds the ids of the documents containing that word, ascending, each id once (ids may repeat across documents; a repeated id is still listed once).
- **Key order:** the dict's keys are in order of first appearance: documents in the given order, words left to right. For example, documents `[Doc(id=1, text="b a"), Doc(id=2, text="c b")]` give keys `["b", "a", "c"]`.

## `search`

- Split `query` into words with the same rule. If it has no words, return `[]`.
- Return the ids that appear in the list of **every** query word (a word missing from the index matches nothing), ascending, each once.
- `index` is always a dict returned by `build_index`.
