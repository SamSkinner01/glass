import random

from solution import Doc, build_index, search

VOCAB = ["Apple", "banana", "CHERRY", "date", "e2e", "Fig9"]
SEPS = [" ", ", ", "-", "! ", "\t", " é ", "..."]
ODD_CHARS = "aZ09 -,.!?\té€😀́ß"


def sample():
    return [
        Doc(id=1, text="The quick brown fox"),
        Doc(id=2, text="the lazy dog"),
        Doc(id=3, text="Quick, quick! The fox."),
    ]


def docs_from_seed(seed, count):
    rng = random.Random(seed)
    out = []
    for _ in range(count):
        used, text = [], ""
        for _ in range(rng.randrange(1, 6)):
            word = rng.choice(VOCAB)
            text += word + rng.choice(SEPS)
            used.append(word.lower())
        out.append((Doc(id=rng.randrange(10), text=text), used))
    return out


def test_builds_the_index():
    assert build_index(sample()) == {
        "the": [1, 2, 3],
        "quick": [1, 3],
        "brown": [1],
        "fox": [1, 3],
        "lazy": [2],
        "dog": [2],
    }


def test_keys_are_in_order_of_first_appearance():
    assert list(build_index(sample()).keys()) == ["the", "quick", "brown", "fox", "lazy", "dog"]
    docs = [Doc(id=1, text="b a"), Doc(id=2, text="c b")]
    assert list(build_index(docs).keys()) == ["b", "a", "c"]


def test_ids_are_sorted_and_listed_once():
    docs = [Doc(id=5, text="a b"), Doc(id=2, text="b a a"), Doc(id=5, text="c")]
    assert build_index(docs) == {"a": [2, 5], "b": [2, 5], "c": [5]}


def test_only_ascii_letters_and_digits_make_words():
    index = build_index([Doc(id=7, text="e-mail: X2@y.com café --- 42nd")])
    assert list(index.keys()) == ["e", "mail", "x2", "y", "com", "caf", "42nd"]


def test_empty_input():
    assert build_index([]) == {}
    assert build_index([Doc(id=1, text=" !? é ")]) == {}


def test_search_requires_every_word():
    index = build_index(sample())
    assert search(index, query="quick fox") == [1, 3]
    assert search(index, query="THE") == [1, 2, 3]
    assert search(index, query="fox,the") == [1, 3]
    assert search(index, query="quick dog") == []
    assert search(index, query="cat") == []
    assert search(index, query="") == []
    assert search(index, query="  ...  ") == []


def test_keys_are_lowercase_ascii_words_that_find_their_own_documents():
    rng = random.Random(20)
    cases = [[], [""]] + [
        ["".join(rng.choice(ODD_CHARS) for _ in range(rng.randrange(size + 1))) for _ in range(rng.randrange(size + 1))]
        for size in range(98)
    ]
    for texts in cases:
        index = build_index([Doc(id=i, text=t) for i, t in enumerate(texts)])
        for key, ids in index.items():
            assert key
            assert all(c in "abcdefghijklmnopqrstuvwxyz0123456789" for c in key)
            assert ids
            assert ids == sorted(set(ids))
            assert search(index, query=key) == ids


def test_every_document_is_found_by_its_own_words():
    rng = random.Random(21)
    for seed, count in [(0, 1), (999_999, 19)] + [(rng.randrange(1_000_000), rng.randrange(1, 20)) for _ in range(98)]:
        cases = docs_from_seed(seed, count)
        index = build_index([doc for doc, _ in cases])
        for doc, used in cases:
            for w in used:
                assert doc.id in index[w]
            assert doc.id in search(index, query=doc.text)
