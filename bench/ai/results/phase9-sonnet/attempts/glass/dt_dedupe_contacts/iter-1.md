```glass path=src/solution.gls
/// A contact as entered.
pub struct Contact {
    name: String,
    email: String,
    tags: List[String],
}

/// Merged contacts, and the ones whose email is invalid.
pub struct Deduped {
    contacts: List[Contact],
    invalid: List[Contact],
}

fn is_valid(email: String) -> Bool {
    let parts = email.split("@")
    parts.len() == 2 && !parts[0].is_empty() && !parts[1].is_empty()
}

fn merge(email: String, group: List[Contact]) -> Contact {
    let names = group.map(fn(c) => c.name.trim()).filter(fn(n) => !n.is_empty())
    let name = names.first().unwrap_or("")
    var tags: List[String] = []
    for c in group {
        for raw in c.tags {
            let t = raw.trim()
            if !t.is_empty() && !tags.contains(t) {
                tags.push(t)
            }
        }
    }
    Contact { name, email, tags }
}

/// Merges contacts that share an email address.
pub fn dedupe(contacts: List[Contact]) -> Deduped {
    var groups: Map[String, List[Contact]] = [:]
    var invalid: List[Contact] = []
    for c in contacts {
        let e = c.email.trim().to_lower()
        if is_valid(e) {
            groups.update(key: e, default: [], fn(g) => g + [c])
        } else {
            invalid.push(c)
        }
    }
    var merged: List[Contact] = []
    for entry in groups.entries() {
        merged.push(merge(entry.key, entry.value))
    }
    Deduped { contacts: merged, invalid }
}
```
