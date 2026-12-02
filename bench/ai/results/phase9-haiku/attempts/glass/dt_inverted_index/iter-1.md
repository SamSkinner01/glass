```glass path=src/solution.gls
/// A document to index.
pub struct Doc {
    id: Int,
    text: String,
}

fn is_ascii_word(c: Char) -> Bool {
    (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') || (c >= '0' && c <= '9')
}

/// The words of `text`: maximal runs of ASCII letters and digits, lowercased.
fn words(text: String) -> List[String] {
    var out: List[String] = []
    var current = ""
    for c in text.chars() {
        if is_ascii_word(c) {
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
    var raw: Map[String, List[Int]] = [:]
    for doc in docs {
        for word in words(text: doc.text) {
            let ids = raw.get(word).unwrap_or([])
            if !ids.contains(doc.id) {
                raw[word] = ids + [doc.id]
            }
        }
    }
    var index: Map[String, List[Int]] = [:]
    for entry in raw.entries() {
        index[entry.key] = entry.value.sorted()
    }
    index
}

/// Ids of the documents that contain every word of `query`, ascending.
pub fn search(index: Map[String, List[Int]], query: String) -> List[Int] {
    let query_words = words(text: query)
    if query_words.is_empty() {
        return []
    }
    var result: List[Int] = index.get(query_words[0]).unwrap_or([])
    for word in query_words.skip(1) {
        let ids = index.get(word).unwrap_or([])
        result = result.filter(fn(id) => ids.contains(id))
    }
    result
}
```
