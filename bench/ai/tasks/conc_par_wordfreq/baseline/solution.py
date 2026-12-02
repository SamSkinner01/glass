from collections import Counter
from concurrent.futures import ThreadPoolExecutor
from dataclasses import dataclass


@dataclass(frozen=True)
class WordCount:
    """A word and how many times it appears."""
    word: str
    count: int


def _is_word_char(c: str) -> bool:
    return c.isascii() and c.isalnum()


def _count_chunk(docs: list[str]) -> Counter:
    counts = Counter()
    for doc in docs:
        word = []
        for c in doc:
            if _is_word_char(c):
                word.append(c.lower())
            elif word:
                counts["".join(word)] += 1
                word = []
        if word:
            counts["".join(word)] += 1
    return counts


def word_frequencies(docs: list[str], workers: int) -> list[WordCount]:
    """Counts the words in `docs`, using up to `workers` parallel workers."""
    n = len(docs)
    size = (n + workers - 1) // workers
    chunks = [docs[i * size:(i + 1) * size] for i in range(workers)] if size else []
    chunks = [c for c in chunks if c]
    total = Counter()
    if chunks:
        with ThreadPoolExecutor(max_workers=workers) as pool:
            for part in pool.map(_count_chunk, chunks):
                total.update(part)
    return [WordCount(w, c) for w, c in sorted(total.items(), key=lambda kv: (-kv[1], kv[0]))]
