import os

from solution import ApiError, RepoStars, top_repos

BASE_URL = os.environ["BENCH_MOCK_URL"]


def error_of(user, limit=5):
    try:
        value = top_repos(BASE_URL, user, limit)
    except ApiError as e:
        return e
    raise AssertionError(f"top_repos(..., {user!r}) returned {value!r} instead of raising")


def test_non_fork_repositories_most_stars_first_ties_by_name():
    got = top_repos(base_url=BASE_URL, user="ada", limit=10)
    assert got == [
        RepoStars(name="engine", stars=340),
        RepoStars(name="analytical", stars=120),
        RepoStars(name="notes", stars=120),
        RepoStars(name="dotfiles", stars=0),
    ]


def test_limit_keeps_the_top_entries():
    got = top_repos(base_url=BASE_URL, user="ada", limit=2)
    assert got == [RepoStars(name="engine", stars=340), RepoStars(name="analytical", stars=120)]


def test_a_limit_of_zero_returns_nothing():
    assert top_repos(base_url=BASE_URL, user="ada", limit=0) == []


def test_empty_and_all_fork_lists():
    assert top_repos(base_url=BASE_URL, user="empty", limit=5) == []
    assert top_repos(base_url=BASE_URL, user="forker", limit=5) == []


def test_404_means_the_user_doesnt_exist():
    e = error_of("nobody")
    assert (e.kind, e.user) == ("not_found", "nobody")


def test_other_statuses_are_reported_with_their_code():
    e = error_of("broken")
    assert (e.kind, e.code) == ("status", 500)


def test_malformed_or_misshapen_json_is_bad_json():
    for user in ["garbled", "wrongshape"]:
        assert error_of(user).kind == "bad_json"
