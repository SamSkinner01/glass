```glass path=src/solution.gls
/// A word and how many times it appears.
pub struct WordCount {
    word: String,
    count: Int,
}

fn is_word_char(c: Char) -> Bool {
    let k = c.code()
    (k >= 48 && k <= 57) || (k >= 65 && k <= 90) || (k >= 97 && k <= 122)
}

fn words_of(doc: String) -> List[String] {
    var found: List[String] = []
    var cur = ""
    for c in doc.chars() {
        if is_word_char(c) {
            cur = cur + "${c.to_lower()}"
        } else if !cur.is_empty() {
            found.push(cur)
            cur = ""
        }
    }
    if !cur.is_empty() {
        found.push(cur)
    }
    found
}

fn count_chunk(docs: List[String]) -> Map[String, Int] {
    var counts: Map[String, Int] = [:]
    for doc in docs {
        for w in words_of(doc) {
            counts.update(key: w, default: 0, fn(n) => n + 1)
        }
    }
    counts
}

/// Counts the words in `docs`, using up to `workers` parallel tasks.
pub fn word_frequencies(docs: List[String], workers: Int) -> List[WordCount] {
    let n = docs.len()
    if n == 0 {
        return []
    }
    let size = (n + workers - 1) / workers
    var chunks: List[List[String]] = []
    var i = 0
    while i < n {
        chunks.push(docs.slice(start: i, end: (i + size).min(n)))
        i += size
    }
    let partials = chunks.par_map(fn(chunk) => count_chunk(chunk), max_tasks: workers)
    var total: Map[String, Int] = [:]
    for p in partials {
        for e in p.entries() {
            total.update(key: e.key, default: 0, fn(c) => c + e.value)
        }
    }
    total.entries()
        .map(fn(e) => WordCount { word: e.key, count: e.value })
        .sorted_by(fn(w) => (-w.count, w.word))
}
```
