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
    parts = email.split("@")
    return len(parts) == 2 and parts[0] != "" and parts[1] != ""


def dedupe(contacts: list[Contact]) -> Deduped:
    """Merges contacts that share an email address."""
    merged: dict[str, Contact] = {}
    invalid = []
    for c in contacts:
        email = c.email.strip().lower()
        if not _is_valid(email):
            invalid.append(c)
            continue
        name = c.name.strip()
        tags = [t.strip() for t in c.tags if t.strip()]
        if email in merged:
            m = merged[email]
            new_tags = list(m.tags)
            for t in tags:
                if t not in new_tags:
                    new_tags.append(t)
            merged[email] = Contact(name=m.name or name, email=email, tags=new_tags)
        else:
            unique = []
            for t in tags:
                if t not in unique:
                    unique.append(t)
            merged[email] = Contact(name=name, email=email, tags=unique)
    return Deduped(contacts=list(merged.values()), invalid=invalid)
