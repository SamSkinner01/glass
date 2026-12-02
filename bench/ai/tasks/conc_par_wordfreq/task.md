# Parallel word frequencies

Write the Glass module `src/solution.gls`. It counts words across many documents, splitting the work over several parallel tasks and merging their counts.

## What to implement

```glass
/// A word and how many times it appears.
pub struct WordCount {
    word: String,
    count: Int,
}

/// Counts the words in `docs`, using up to `workers` parallel tasks.
pub fn word_frequencies(docs: List[String], workers: Int) -> List[WordCount]
```

## Rules

- A **word** is a maximal run of ASCII letters (`A`–`Z`, `a`–`z`) and ASCII digits (`0`–`9`). Every other character separates words: whitespace, punctuation, apostrophes, hyphens, and every non-ASCII character, including accented letters. So `"don't"` is the two words `don` and `t`, `"x2"` is one word, and `"café"` is the word `caf`.
- Words are counted in lowercase (`"The"` and `"the"` are the same word). A word never spans two documents.
- The result has one `WordCount` per distinct word, sorted by `count` from highest to lowest, then by `word` in ascending order (plain string comparison, so `"2x"` comes before `"a"`). No words gives an empty list.
- **Split the work:** divide `docs` into at most `workers` contiguous chunks, count each chunk in its own parallel task (with `par_map` and `max_tasks`, or `scope` and `spawn`), then merge the chunk counts. `workers` is at least 1 and may be larger than the number of documents. The result must not depend on `workers`.

No capabilities are needed: the function is pure.
