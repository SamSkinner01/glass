# Parallel word frequencies

Write the Python module `solution.py`. It counts words across many documents, splitting the work over several parallel workers and merging their counts.

## What to implement

```python
from dataclasses import dataclass


@dataclass(frozen=True)
class WordCount:
    """A word and how many times it appears."""
    word: str
    count: int


def word_frequencies(docs: list[str], workers: int) -> list[WordCount]:
    """Counts the words in `docs`, using up to `workers` parallel workers."""
```

Include `WordCount` exactly as shown. Use only the standard library.

## Rules

- A **word** is a maximal run of ASCII letters (`A`–`Z`, `a`–`z`) and ASCII digits (`0`–`9`). Every other character separates words: whitespace, punctuation, apostrophes, hyphens, and every non-ASCII character, including accented letters. So `"don't"` is the two words `don` and `t`, `"x2"` is one word, and `"café"` is the word `caf`.
- Words are counted in lowercase (`"The"` and `"the"` are the same word). A word never spans two documents.
- The result has one `WordCount` per distinct word, sorted by `count` from highest to lowest, then by `word` in ascending order (plain string comparison, so `"2x"` comes before `"a"`). No words gives an empty list.
- **Split the work:** divide `docs` into at most `workers` contiguous chunks, count each chunk in its own parallel worker (with `concurrent.futures`), then merge the chunk counts. `workers` is at least 1 and may be larger than the number of documents. The result must not depend on `workers`.
