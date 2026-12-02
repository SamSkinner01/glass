import random

from solution import QueryError, encode_query, parse_query


def error_of(text):
    try:
        value = parse_query(text)
    except QueryError as e:
        return (e.kind, e.position)
    raise AssertionError(f"parse_query({text!r}) returned {value!r} instead of raising")


def test_keys_values_and_bare_keys_in_order():
    assert parse_query("a=1&b=two&a=3&flag") == [("a", "1"), ("b", "two"), ("a", "3"), ("flag", "")]


def test_empty_segments_are_skipped():
    assert parse_query("") == []
    assert parse_query("&") == []
    assert parse_query("&&a=1&&") == [("a", "1")]


def test_only_the_first_equals_splits():
    assert parse_query("eq=a=b&=v&k=") == [("eq", "a=b"), ("", "v"), ("k", "")]


def test_plus_signs_and_percent_escapes():
    assert parse_query("b=two%20words") == [("b", "two words")]
    assert parse_query("q=a+b%2Bc") == [("q", "a b+c")]
    assert parse_query("%41%62c=%7e") == [("Abc", "~")]
    assert parse_query("x=%c3%a9") == [("x", "é")]
    assert parse_query("name=J%C3%BCrgen") == [("name", "Jürgen")]
    assert parse_query("k%26=v%3D") == [("k&", "v=")]


def test_other_characters_pass_through():
    assert parse_query("city=Zürich&emoji=😀") == [("city", "Zürich"), ("emoji", "😀")]


def test_bad_escapes_report_the_position_of_the_percent_sign():
    assert error_of("a=%") == ("bad_escape", 2)
    assert error_of("a=%4") == ("bad_escape", 2)
    assert error_of("a=%4g") == ("bad_escape", 2)
    assert error_of("ok=1&b%zz=2") == ("bad_escape", 6)
    assert error_of("é=1&x=%G0") == ("bad_escape", 6)


def test_invalid_utf8_reports_where_the_key_or_value_begins():
    assert error_of("a=%FF") == ("bad_utf8", 2)
    assert error_of("x=1&%C3=2") == ("bad_utf8", 4)
    assert error_of("%C3%A9=ok&v=%C3%28") == ("bad_utf8", 12)
    assert error_of("=%FF") == ("bad_utf8", 1)


def test_the_first_problem_wins():
    assert error_of("%FF=%G") == ("bad_utf8", 0)
    assert error_of("a=%G&%FF=1") == ("bad_escape", 2)


def test_encoding():
    assert encode_query([]) == ""
    assert encode_query([("a", "1"), ("b", "two words")]) == "a=1&b=two+words"
    assert encode_query([("flag", "")]) == "flag="
    assert encode_query([("", "")]) == "="
    assert encode_query([("k&=", "a+b/c?")]) == "k%26%3D=a%2Bb%2Fc%3F"
    assert encode_query([("name", "Jürgen"), ("safe", "AZaz09-._~")]) == "name=J%C3%BCrgen&safe=AZaz09-._~"
    assert encode_query([("e", "😀")]) == "e=%F0%9F%98%80"


POOL = "aZ09-._~ +%=&?/#\x00\té中😀​"


def random_pairs(rng, size):
    def word():
        return "".join(rng.choice(POOL) for _ in range(rng.randrange(size + 1)))
    return [(word(), word()) for _ in range(rng.randrange(size + 1))]


def cases():
    rng = random.Random(4)
    yield []
    yield [("", "")]
    yield [("&", "="), ("+", "%")]
    for k in range(97):
        yield random_pairs(rng, k % 12)


def test_decoding_undoes_encoding():
    for pairs in cases():
        assert parse_query(encode_query(pairs)) == pairs


def test_encoded_text_uses_only_safe_characters():
    allowed = set("ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-._~+%=&")
    for pairs in cases():
        assert set(encode_query(pairs)) <= allowed
