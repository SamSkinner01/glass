```glass path=src/solution.gls
/// A document to index.
pub struct Doc {
    id: Int,
    text: String,
}

fn is_word_char(c: Char) -> Bool {
    (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') || (c >= '0' && c <= '9')
}

/// Splits text into lowercased words of ASCII letters and digits.
fn words(text: String) -> List[String] {
    var out: List[String] = []
    var current = ""
    for c in text.chars() {
        if is_word_char(c) {
            current = current + "${c.to_lower()}"
        } else if !current.is_empty() {
            out.push(current)
            current = ""
        }
    }
    if !current.is_empty() {
        out.push(current)
    }
    out
}

/// Maps each word to the ids of the documents that contain it.
pub fn build_index(docs: List[Doc]) -> Map[String, List[Int]] {
    var index: Map[String, List[Int]] = [:]
    for doc in docs {
        for word in words(doc.text) {
            if !index.contains_key(word) {
                index[word] = []
            }
            if !index[word].contains(doc.id) {
                index[word].push(doc.id)
            }
        }
    }
    var result: Map[String, List[Int]] = [:]
    for e in index.entries() {
        result[e.key] = e.value.sorted()
    }
    result
}

/// Ids of the documents that contain every word of `query`, ascending.
pub fn search(index: Map[String, List[Int]], query: String) -> List[Int] {
    let query_words = words(query)
    if query_words.is_empty() {
        return []
    }
    var found: List[Int] = index.get(query_words[0]).unwrap_or([])
    for w in query_words.skip(1) {
        let ids: List[Int] = index.get(w).unwrap_or([])
        found = found.filter(fn(id) => ids.contains(id))
    }
    found.unique().sorted()
}
```
