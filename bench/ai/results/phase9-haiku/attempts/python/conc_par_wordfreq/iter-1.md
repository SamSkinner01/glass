```python path=solution.py
import re
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
from dataclasses import dataclass


@dataclass(frozen=True)
class WordCount:
    """A word and how many times it appears."""
    word: str
    count: int


_WORD_RE = re.compile(r"[A-Za-z0-9]+")


def _count_chunk(chunk: list[str]) -> Counter:
    counts: Counter = Counter()
    for doc in chunk:
        counts.update(w.lower() for w in _WORD_RE.findall(doc))
    return counts


def word_frequencies(docs: list[str], workers: int) -> list[WordCount]:
    """Counts the words in `docs`, using up to `workers` parallel workers."""
    if not docs:
        return []
    n_chunks = min(workers, len(docs))
    size = -(-len(docs) // n_chunks)
    chunks = [docs[i:i + size] for i in range(0, len(docs), size)]
    with ThreadPoolExecutor(max_workers=len(chunks)) as pool:
        partial = list(pool.map(_count_chunk, chunks))
    total: Counter = Counter()
    for counts in partial:
        total.update(counts)
    result = [WordCount(word=w, count=c) for w, c in total.items()]
    result.sort(key=lambda wc: (-wc.count, wc.word))
    return result
```
