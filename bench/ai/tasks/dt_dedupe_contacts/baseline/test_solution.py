import random

from solution import Contact, Deduped, dedupe


def sample():
    return [
        Contact(name="Ada Lovelace", email=" Ada@Example.com ", tags=["math", "vip"]),
        Contact(name="", email="grace@navy.mil", tags=["navy"]),
        Contact(name="A. Lovelace", email="ada@example.com", tags=["vip", " poetry ", ""]),
        Contact(name="  Grace Hopper ", email="GRACE@NAVY.MIL", tags=["cobol", "navy"]),
        Contact(name="Bad", email="no-at-sign", tags=["x"]),
        Contact(name="Worse", email="two@@signs.com", tags=[]),
        Contact(name="Edge", email="@example.com", tags=[]),
        Contact(name="Edge2", email="user@", tags=[]),
        Contact(name="Alan", email="alan@bletchley.uk", tags=[]),
    ]


def contacts_from_seed(seed, count):
    rng = random.Random(seed)
    names = ["", " ", "Ada", "Grace ", "alan"]
    emails = ["a@x.org", " A@X.ORG", "b@y.com", "B@y.com ", "nope", "c@@z", "@q", "d@w"]
    tags = ["t1", " t2", "", "T1", "t3 "]
    return [
        Contact(name=rng.choice(names), email=rng.choice(emails), tags=[rng.choice(tags) for _ in range(rng.randrange(4))])
        for _ in range(count)
    ]


def test_merges_by_normalized_email():
    assert dedupe(sample()).contacts == [
        Contact(name="Ada Lovelace", email="ada@example.com", tags=["math", "vip", "poetry"]),
        Contact(name="Grace Hopper", email="grace@navy.mil", tags=["navy", "cobol"]),
        Contact(name="Alan", email="alan@bletchley.uk", tags=[]),
    ]


def test_invalid_emails_are_set_aside_unchanged():
    assert dedupe(sample()).invalid == [
        Contact(name="Bad", email="no-at-sign", tags=["x"]),
        Contact(name="Worse", email="two@@signs.com", tags=[]),
        Contact(name="Edge", email="@example.com", tags=[]),
        Contact(name="Edge2", email="user@", tags=[]),
    ]


def test_first_non_empty_name_case_sensitive_tags():
    contacts = [
        Contact(name="", email="x@y", tags=["A", "a", "A "]),
        Contact(name="   ", email="X@Y", tags=[]),
        Contact(name="Zed", email="x@y", tags=["b"]),
    ]
    assert dedupe(contacts) == Deduped(contacts=[Contact(name="Zed", email="x@y", tags=["A", "a", "b"])], invalid=[])


def test_empty_input_and_a_blank_email():
    assert dedupe([]) == Deduped(contacts=[], invalid=[])
    blank = Contact(name="  ", email=" ", tags=[])
    assert dedupe([blank]) == Deduped(contacts=[], invalid=[blank])


def test_every_valid_address_appears_once_normalized():
    rng = random.Random(40)
    for seed, count in [(0, 0), (1, 1), (999_999, 29)] + [(rng.randrange(1_000_000), rng.randrange(30)) for _ in range(97)]:
        contacts = contacts_from_seed(seed, count)
        got = dedupe(contacts)
        emails = [c.email for c in got.contacts]
        assert len(set(emails)) == len(emails)
        assert len(got.contacts) + len(got.invalid) <= len(contacts)
        for c in got.contacts:
            assert c.email == c.email.strip().lower()
            assert c.name == c.name.strip()
            assert len(set(c.tags)) == len(c.tags)
            assert all(t and t == t.strip() for t in c.tags)
        for c in contacts:
            listed = c.email.strip().lower() in emails
            rejected = c in got.invalid
            assert listed != rejected
