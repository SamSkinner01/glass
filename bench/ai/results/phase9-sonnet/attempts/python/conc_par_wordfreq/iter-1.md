```python path=solution.py
import re
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
from dataclasses import dataclass

_WORD = re.compile(r"[A-Za-z0-9]+")


@dataclass(frozen=True)
class WordCount:
    """A word and how many times it appears."""
    word: str
    count: int


def _count_chunk(chunk: list[str]) -> Counter:
    counter: Counter = Counter()
    for doc in chunk:
        for w in _WORD.findall(doc):
            counter[w.lower()] += 1
    return counter


def word_frequencies(docs: list[str], workers: int) -> list[WordCount]:
    """Counts the words in `docs`, using up to `workers` parallel workers."""
    if not docs:
        return []
    n_chunks = max(1, min(workers, len(docs)))
    base, extra = divmod(len(docs), n_chunks)
    chunks = []
    start = 0
    for i in range(n_chunks):
        size = base + (1 if i < extra else 0)
        chunks.append(docs[start:start + size])
        start += size

    total: Counter = Counter()
    with ThreadPoolExecutor(max_workers=n_chunks) as pool:
        for part in pool.map(_count_chunk, chunks):
            total.update(part)

    items = sorted(total.items(), key=lambda kv: (-kv[1], kv[0]))
    return [WordCount(word=w, count=c) for w, c in items]
```
