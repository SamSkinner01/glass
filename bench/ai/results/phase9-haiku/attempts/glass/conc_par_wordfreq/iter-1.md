```glass path=src/solution.gls
/// A word and how many times it appears.
pub struct WordCount {
    word: String,
    count: Int,
}

fn is_word_char(c: Char) -> Bool {
    c.is_digit() || (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z')
}

/// Splits `docs` into at most `workers` contiguous chunks.
fn chunk(docs: List[String], workers: Int) -> List[List[String]] {
    let size = (docs.len() + workers - 1) / workers
    var out: List[List[String]] = []
    var start = 0
    while start < docs.len() {
        let stop = (start + size).min(docs.len())
        out.push(docs.slice(start: start, end: stop))
        start = stop
    }
    out
}

/// Counts the lowercase ASCII words of `docs`.
fn count_words(docs: List[String]) -> Map[String, Int] {
    var counts: Map[String, Int] = [:]
    for doc in docs {
        var word = ""
        for c in doc.chars() {
            if is_word_char(c) {
                word = word + "${c.to_lower()}"
            } else if word.len() > 0 {
                counts.update(key: word, default: 0, fn(n) => n + 1)
                word = ""
            }
        }
        if word.len() > 0 {
            counts.update(key: word, default: 0, fn(n) => n + 1)
        }
    }
    counts
}

/// Counts the words in `docs`, using up to `workers` parallel tasks.
pub fn word_frequencies(docs: List[String], workers: Int) -> List[WordCount] {
    let parts = chunk(docs: docs, workers: workers)
    let partial = parts.par_map(fn(p) => count_words(docs: p), max_tasks: workers)
    var total: Map[String, Int] = [:]
    for m in partial {
        for e in m.entries() {
            total.update(key: e.key, default: 0, fn(n) => n + e.value)
        }
    }
    var result: List[WordCount] = []
    for e in total.entries() {
        result.push(WordCount { word: e.key, count: e.value })
    }
    result.sorted_by(fn(w) => (-w.count, w.word))
}
```
