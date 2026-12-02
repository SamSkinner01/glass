import json
import os
import urllib.request

from solution import Job, JobError, fetch_job

BASE_URL = os.environ["BENCH_MOCK_URL"]


def requests_for(job):
    with urllib.request.urlopen(f"{BASE_URL}/__stats") as resp:
        stats = json.loads(resp.read())
    return stats.get(job, {}).get("requests", 0)


def error_of(job, max_attempts):
    try:
        value = fetch_job(BASE_URL, job, max_attempts)
    except JobError as e:
        return e
    raise AssertionError(f"fetch_job(..., {job!r}) returned {value!r} instead of raising")


def test_a_finished_job_on_the_first_attempt():
    got = fetch_job(base_url=BASE_URL, id="j-ok", max_attempts=3)
    assert got == Job(id="j-ok", rows=42, file="exports/j-ok.csv")
    assert requests_for("j-ok") == 1


def test_retries_503_and_429():
    got = fetch_job(base_url=BASE_URL, id="j-503", max_attempts=5)
    assert got == Job(id="j-503", rows=7, file="exports/j-503.csv")
    assert requests_for("j-503") == 3
    got = fetch_job(base_url=BASE_URL, id="j-429", max_attempts=2)
    assert got == Job(id="j-429", rows=0, file="exports/j-429.csv")
    assert requests_for("j-429") == 2


def test_polls_while_the_job_is_running():
    got = fetch_job(base_url=BASE_URL, id="j-running", max_attempts=3)
    assert got == Job(id="j-running", rows=1200, file="exports/j-running.csv")
    assert requests_for("j-running") == 3


def test_gives_up_after_max_attempts_with_the_last_status():
    e = error_of("j-giveup", 3)
    assert (e.kind, e.attempts, e.last_status) == ("gave_up", 3, 429)
    assert requests_for("j-giveup") == 3
    e = error_of("j-once", 1)
    assert (e.kind, e.attempts, e.last_status) == ("gave_up", 1, 503)
    assert requests_for("j-once") == 1
    e = error_of("j-stillrunning", 4)
    assert (e.kind, e.attempts, e.last_status) == ("gave_up", 4, 200)
    assert requests_for("j-stillrunning") == 4


def test_404_is_not_found_without_retrying():
    e = error_of("j-missing", 5)
    assert (e.kind, e.id) == ("not_found", "j-missing")
    assert requests_for("j-missing") == 1
    e = error_of("j-late404", 5)
    assert (e.kind, e.id) == ("not_found", "j-late404")
    assert requests_for("j-late404") == 2


def test_other_statuses_fail_at_once():
    e = error_of("j-forbidden", 5)
    assert (e.kind, e.code) == ("status", 403)
    assert requests_for("j-forbidden") == 1
    e = error_of("j-500", 5)
    assert (e.kind, e.code) == ("status", 500)
    assert requests_for("j-500") == 1


def test_malformed_bodies_are_bad_json_at_once():
    for job in ["j-garbled", "j-noresult"]:
        assert error_of(job, 3).kind == "bad_json"
        assert requests_for(job) == 1
