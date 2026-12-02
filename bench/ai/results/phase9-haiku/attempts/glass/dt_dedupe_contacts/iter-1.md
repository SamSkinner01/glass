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

fn valid_email(email: String) -> Bool {
    let parts = email.split("@")
    parts.len() == 2 && !parts[0].is_empty() && !parts[1].is_empty()
}

/// Merges contacts that share an email address.
pub fn dedupe(contacts: List[Contact]) -> Deduped {
    var groups: Map[String, List[Contact]] = [:]
    var order: List[String] = []
    var invalid: List[Contact] = []
    for c in contacts {
        let email = c.email.trim().to_lower()
        if !valid_email(email) {
            invalid.push(c)
            continue
        }
        if !groups.contains_key(email) {
            order.push(email)
            groups[email] = []
        }
        groups[email].push(c)
    }
    var merged: List[Contact] = []
    for email in order {
        let group = groups[email]
        var name = ""
        var tags: List[String] = []
        for c in group {
            let trimmed = c.name.trim()
            if name.is_empty() && !trimmed.is_empty() {
                name = trimmed
            }
            for tag in c.tags {
                let t = tag.trim()
                if !t.is_empty() && !tags.contains(t) {
                    tags.push(t)
                }
            }
        }
        merged.push(Contact { name: name, email: email, tags: tags })
    }
    Deduped { contacts: merged, invalid: invalid }
}
```
