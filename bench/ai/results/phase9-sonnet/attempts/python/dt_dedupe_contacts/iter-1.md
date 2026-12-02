```python path=solution.py
from dataclasses import dataclass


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


def _is_valid(email: str) -> bool:
    if email.count("@") != 1:
        return False
    local, _, domain = email.partition("@")
    return bool(local) and bool(domain)


def dedupe(contacts: list[Contact]) -> Deduped:
    """Merges contacts that share an email address."""
    groups: dict[str, list[Contact]] = {}
    invalid: list[Contact] = []
    for c in contacts:
        email = c.email.strip().lower()
        if not _is_valid(email):
            invalid.append(c)
            continue
        groups.setdefault(email, []).append(c)

    merged = []
    for email, group in groups.items():
        name = ""
        for c in group:
            if c.name.strip():
                name = c.name.strip()
                break
        tags: list[str] = []
        seen = set()
        for c in group:
            for t in c.tags:
                t = t.strip()
                if t and t not in seen:
                    seen.add(t)
                    tags.append(t)
        merged.append(Contact(name=name, email=email, tags=tags))
    return Deduped(contacts=merged, invalid=invalid)
```
