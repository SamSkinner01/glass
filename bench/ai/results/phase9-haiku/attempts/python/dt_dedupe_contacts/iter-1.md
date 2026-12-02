```python path=solution.py
from dataclasses import dataclass, field


@dataclass(frozen=True)
class Contact:
    """A contact as entered."""
    name: str
    email: str
    tags: list[str]


@dataclass(frozen=True)
class Deduped:
    """Merged contacts, and the ones whose email is invalid."""
    contacts: list[Contact]
    invalid: list[Contact]


def dedupe(contacts: list[Contact]) -> Deduped:
    """Merges contacts that share an email address."""
    groups: dict[str, dict] = {}
    invalid: list[Contact] = []
    for c in contacts:
        email = c.email.strip().lower()
        parts = email.split("@")
        if len(parts) != 2 or not parts[0] or not parts[1]:
            invalid.append(c)
            continue
        group = groups.setdefault(email, {"names": [], "tags": []})
        group["names"].append(c.name)
        for tag in c.tags:
            t = tag.strip()
            if t and t not in group["tags"]:
                group["tags"].append(t)

    merged: list[Contact] = []
    for email, group in groups.items():
        name = next((n.strip() for n in group["names"] if n.strip()), "")
        merged.append(Contact(name=name, email=email, tags=group["tags"]))
    return Deduped(contacts=merged, invalid=invalid)
```
