# Inverted index

Write the Glass module `src/solution.gls`. It builds a search index that maps each word to the documents containing it, and answers queries against it.

## What to implement

```glass
/// A document to index.
pub struct Doc {
    id: Int,
    text: String,
}

/// Maps each word to the ids of the documents that contain it.
pub fn build_index(docs: List[Doc]) -> Map[String, List[Int]]

/// Ids of the documents that contain every word of `query`, ascending.
pub fn search(index: Map[String, List[Int]], query: String) -> List[Int]
```

## Words

A **word** is a maximal run of ASCII letters (`a`–`z`, `A`–`Z`) and ASCII digits (`0`–`9`), lowercased. Every other character, including spaces, punctuation and non-ASCII letters such as `é`, separates words. So `"e-mail: X2@y.com café"` has the words `e`, `mail`, `x2`, `y`, `com` and `caf`.

## `build_index`

- The index has one key per distinct word in any document.
- Each key's list holds the ids of the documents containing that word, ascending, each id once (ids may repeat across documents; a repeated id is still listed once).
- **Key order:** the map's keys are in order of first appearance: documents in the given order, words left to right. For example, documents `[Doc { id: 1, text: "b a" }, Doc { id: 2, text: "c b" }]` give keys `["b", "a", "c"]`.

## `search`

- Split `query` into words with the same rule. If it has no words, return `[]`.
- Return the ids that appear in the list of **every** query word (a word missing from the index matches nothing), ascending, each once.
- `index` is always a map returned by `build_index`.

No capabilities are needed: both functions are pure.
