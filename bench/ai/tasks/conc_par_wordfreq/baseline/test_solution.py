import random
import re

from solution import WordCount, word_frequencies


def oracle(docs):
    counts = {}
    for word in re.findall(r"[A-Za-z0-9]+", " ".join(docs)):
        word = word.lower()
        counts[word] = counts.get(word, 0) + 1
    return [WordCount(w, c) for w, c in sorted(counts.items(), key=lambda kv: (-kv[1], kv[0]))]


def wc(word, count):
    return WordCount(word=word, count=count)


def test_counts_words_case_insensitively_most_frequent_first():
    docs = ["The cat sat.", "the CAT ran", "a dog; a cat!"]
    assert word_frequencies(docs, workers=2) == [
        wc("cat", 3), wc("a", 2), wc("the", 2), wc("dog", 1), wc("ran", 1), wc("sat", 1),
    ]


def test_only_ascii_letters_and_digits_make_words():
    docs = ["don't stop-me now", "x2 2x 42", "naïve café"]
    words = [w.word for w in word_frequencies(docs, workers=3)]
    assert words == ["2x", "42", "caf", "don", "me", "na", "now", "stop", "t", "ve", "x2"]


def test_words_never_span_documents():
    assert word_frequencies(["ab", "cd", "ab"], workers=2) == [wc("ab", 2), wc("cd", 1)]


def test_no_words():
    assert word_frequencies([], workers=4) == []
    assert word_frequencies(["", "  ", "!?", "—"], workers=2) == []


def test_the_number_of_workers_doesnt_change_the_result():
    docs = ["one two two", "three three three", "Two one", "four"]
    one = word_frequencies(docs, workers=1)
    assert one == [wc("three", 3), wc("two", 3), wc("one", 2), wc("four", 1)]
    for workers in [2, 3, 4, 10]:
        assert word_frequencies(docs, workers=workers) == one


def _random_text(rng, size):
    alphabet = "abcXYZ019 .,'-\téü—中"
    return "".join(rng.choice(alphabet) for _ in range(rng.randrange(size + 1)))


def test_matches_a_sequential_count():
    rng = random.Random(5)
    cases = [([], 1), ([""], 8)]
    for k in range(98):
        cases.append(([_random_text(rng, k) for _ in range(rng.randrange(k + 1))], rng.randrange(1, 9)))
    for docs, workers in cases:
        assert word_frequencies(docs, workers=workers) == oracle(docs)


def test_matches_a_sequential_count_on_repeated_words():
    rng = random.Random(6)
    for k in range(100):
        seeds = [rng.randrange(-k * k - 1, k * k + 1) for _ in range(rng.randrange(k + 1))]
        docs = [f"w{x % 7} W{x % 5}! x-{x % 3}" for x in seeds]
        workers = rng.randrange(1, 7)
        assert word_frequencies(docs, workers=workers) == oracle(docs)
