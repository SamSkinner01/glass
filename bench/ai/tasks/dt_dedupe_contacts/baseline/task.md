# Deduplicate contacts

Write the Python module `solution.py`. It merges contacts that share an email address and sets aside the ones whose address is invalid.

## What to implement

```python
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


def dedupe(contacts: list[Contact]) -> Deduped:
    """Merges contacts that share an email address."""
```

Include `Contact` and `Deduped` exactly as shown.

## Rules

- **Normalized email:** the `email` with leading and trailing whitespace removed, then lowercased. Tests use ASCII addresses.
- **Valid:** the normalized email contains exactly one `@`, with at least one character before it and at least one after it. Nothing else is checked.
- **Invalid contacts** go to `invalid` exactly as they were given (not normalized), in input order.
- **Valid contacts** with the same normalized email become one contact in `contacts`. `contacts` is ordered by where each address first appeared among the input.
- **A merged contact** (also when an address appears only once):
  - `email` is the normalized email;
  - `name` is the first of the group's names that isn't empty after trimming whitespace, trimmed; `""` if there is none;
  - `tags` is every tag of the group, trimmed, in order of first appearance (contacts in input order, tags in list order), without empty tags and without duplicates. Tags compare exactly after trimming, so `"A"` and `"a"` are different tags.
- Don't modify the input contacts or their lists.
