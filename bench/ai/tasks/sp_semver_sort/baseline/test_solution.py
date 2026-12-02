import random

from solution import SemverError, Version, compare, parse_version, sort_versions


def v(text):
    return parse_version(text)


def error_of(text):
    try:
        value = parse_version(text)
    except SemverError as e:
        return (e.kind, e.text)
    raise AssertionError(f"parse_version({text!r}) returned {value!r} instead of raising")


POOL = [
    "0.9.12", "1.0.0", "1.0.0+b", "1.0.0-alpha", "1.0.0-alpha.1", "1.0.0-alpha.beta",
    "1.0.0-beta.2", "1.0.0-beta.11", "1.0.0-rc.1", "1.0.0-rc.1+x", "1.0.0-2", "1.0.0-10",
    "1.2.0", "1.10.0", "2.0.0-0",
]


def pick(n):
    return POOL[n % len(POOL)]


def test_plain_versions():
    assert parse_version("1.2.3") == Version(major=1, minor=2, patch=3, pre=[], build=[])
    assert parse_version("10.20.30") == Version(major=10, minor=20, patch=30, pre=[], build=[])
    assert parse_version("0.0.0") == Version(major=0, minor=0, patch=0, pre=[], build=[])


def test_pre_release_and_build_identifiers():
    assert v("1.0.0-alpha.1+build.5") == Version(major=1, minor=0, patch=0, pre=["alpha", "1"], build=["build", "5"])
    assert v("0.0.0-0.3.7").pre == ["0", "3", "7"]
    assert v("1.0.0-x-y-z.--").pre == ["x-y-z", "--"]
    assert v("1.0.0+001").build == ["001"]
    assert v("1.0.0-0a").pre == ["0a"]
    assert v("1.0.0-rc.1+exp.sha.5114f85").build == ["exp", "sha", "5114f85"]


def test_the_core_must_be_three_numbers():
    for text in ["", "1.2", "1.2.3.4", "v1.2.3", " 1.2.3", "1.2.x", "-1.2.3", "1..3"]:
        assert error_of(text) == ("bad_core", text)


def test_numbers_have_no_leading_zeros():
    assert error_of("01.2.3") == ("leading_zero", "01")
    assert error_of("1.02.3") == ("leading_zero", "02")
    assert error_of("1.2.03") == ("leading_zero", "03")
    assert error_of("1.2.3-01") == ("leading_zero", "01")


def test_identifiers_are_non_empty_and_alphanumeric():
    assert error_of("1.2.3-alpha..1") == ("bad_identifier", "")
    assert error_of("1.2.3-al_pha") == ("bad_identifier", "al_pha")
    assert error_of("1.2.3-") == ("bad_identifier", "")
    assert error_of("1.2.3+") == ("bad_identifier", "")
    assert error_of("1.2.3+a+b") == ("bad_identifier", "a+b")
    assert error_of("1.2.3-+b") == ("bad_identifier", "")


def test_core_first_then_pre_release_then_build():
    assert error_of("01.x.3") == ("bad_core", "01.x.3")
    assert error_of("1.2.3-01+x_y") == ("leading_zero", "01")
    assert error_of("1.2.3-a+b..c") == ("bad_identifier", "")


def test_precedence_follows_the_semver_examples():
    chain = [
        "1.0.0-alpha", "1.0.0-alpha.1", "1.0.0-alpha.beta", "1.0.0-beta", "1.0.0-beta.2",
        "1.0.0-beta.11", "1.0.0-rc.1", "1.0.0", "2.0.0", "2.1.0", "2.1.1",
    ]
    for i in range(len(chain) - 1):
        assert compare(a=v(chain[i]), b=v(chain[i + 1])) == -1
        assert compare(a=v(chain[i + 1]), b=v(chain[i])) == 1


def test_build_metadata_is_ignored():
    assert compare(a=v("1.0.0+a"), b=v("1.0.0+b")) == 0
    assert compare(a=v("1.0.0-rc.1+x"), b=v("1.0.0-rc.1")) == 0


def test_sorting():
    got = sort_versions(["1.10.0", "1.2.0", "1.0.0", "1.0.0-rc.1", "0.9.12", "1.0.0-beta.11", "1.0.0-beta.2"])
    assert got == ["0.9.12", "1.0.0-beta.2", "1.0.0-beta.11", "1.0.0-rc.1", "1.0.0", "1.2.0", "1.10.0"]


def test_numeric_identifiers_compare_as_numbers_others_in_ascii_order():
    got = sort_versions(["1.0.0-B", "1.0.0-a", "1.0.0-10", "1.0.0-2", "1.0.0-a10", "1.0.0-a2"])
    assert got == ["1.0.0-2", "1.0.0-10", "1.0.0-B", "1.0.0-a", "1.0.0-a10", "1.0.0-a2"]


def test_equal_precedence_keeps_the_input_order():
    got = sort_versions(["1.0.0+b", "1.0.0", "1.0.0+a", "0.1.0+z"])
    assert got == ["0.1.0+z", "1.0.0+b", "1.0.0", "1.0.0+a"]


def test_the_first_invalid_version_is_reported():
    try:
        sort_versions(["1.0.0", "bad", "01.0.0"])
    except SemverError as e:
        assert (e.kind, e.text) == ("bad_core", "bad")
    else:
        raise AssertionError("sort_versions accepted an invalid version")
    assert sort_versions([]) == []


def test_compare_is_antisymmetric():
    rng = random.Random(5)
    pairs = [(x, y) for x in range(len(POOL)) for y in range(len(POOL))]
    pairs += [(rng.randrange(1000), rng.randrange(1000)) for _ in range(100)]
    for x, y in pairs:
        a, b = v(pick(x)), v(pick(y))
        assert compare(a=a, b=b) == -compare(a=b, b=a)
        assert compare(a=a, b=a) == 0


def test_sorted_output_is_a_permutation_ordered_by_compare():
    rng = random.Random(6)
    cases = [[], [0], list(range(len(POOL)))]
    cases += [[rng.randrange(1000) for _ in range(rng.randrange(k + 1))] for k in range(97)]
    for picks in cases:
        texts = [pick(n) for n in picks]
        got = sort_versions(texts)
        assert sorted(got) == sorted(texts)
        for i in range(1, len(got)):
            assert compare(a=v(got[i - 1]), b=v(got[i])) <= 0
