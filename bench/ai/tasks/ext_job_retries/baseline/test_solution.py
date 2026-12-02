import random

from config import Config, ConfigError, explain, parse_config
from events import Finish, Outcome, Retry, Start, Submit
from jobs import Job, Step, step_for
from logfmt import format_event, format_time
from metrics import Metrics
from pool import Run, retry_delay_ms, simulate
from report import job_line, summary
from state import Failed, Queued, Retrying, Running, Succeeded, Waiting, label
from timeline import Timeline


def run_text(text):
    return simulate(parse_config(text))


def config_error(text):
    try:
        value = parse_config(text)
    except ConfigError as e:
        return explain(e)
    return f"parsed without an error: {value!r}"


NO_RETRIES = """\
workers = 2
timeout_ms = 1000
job build takes=300
job lint takes=100 priority=5
job test at=50 takes=400 script=fail
job deploy at=100 takes=2000 priority=1
job docs at=100 takes=200
"""

WITH_RETRIES = """\
workers = 2
timeout_ms = 1000
max_retries = 2
backoff_ms = 150
job build takes=300
job lint takes=100 priority=5 script=fail,ok
job test at=50 takes=400 script=fail
job deploy at=100 takes=2000 priority=1
job docs at=100 takes=200
"""


def test_existing_settings_and_jobs_parse():
    text = "# nightly build\nworkers = 3\ntimeout_ms=5000\n\njob build takes=300\n  job test   at=50 takes=400 priority=2 script=fail,ok,fail\n"
    build = Job(name="build", at_ms=0, takes_ms=300, priority=0, script=[Step.PASS])
    test_job = Job(name="test", at_ms=50, takes_ms=400, priority=2, script=[Step.FAIL, Step.PASS, Step.FAIL])
    expected = Config(workers=3, timeout_ms=5000, jobs=[build, test_job], max_retries=0, backoff_ms=1000)
    assert parse_config(text) == expected
    one = Job(name="a-1_b", at_ms=0, takes_ms=1, priority=0, script=[Step.PASS])
    minimal = Config(workers=1, timeout_ms=None, jobs=[one], max_retries=0, backoff_ms=1000)
    assert parse_config("job a-1_b takes=1") == minimal


def test_existing_config_errors():
    assert config_error("") == "no jobs defined"
    assert config_error("workers = 2\n# job a takes=1") == "no jobs defined"
    assert config_error("workers 2\njob a takes=1") == "line 1: cannot parse `workers 2`"
    assert config_error("job a takes=1\nworkers =") == "line 2: cannot parse `workers =`"
    assert config_error("job a takes=1\n= 3") == "line 2: cannot parse `= 3`"
    assert config_error("threads = 2\njob a takes=1") == "line 1: unknown setting `threads`"
    assert config_error("workers = 2\n\nworkers = 3\njob a takes=1") == "line 3: `workers` is set twice"
    assert config_error("workers = two") == "line 1: `workers` must be a whole number, got `two`"
    assert config_error("workers = -1") == "line 1: `workers` must be a whole number, got `-1`"
    assert config_error("workers = 1234567890") == "line 1: `workers` must be a whole number, got `1234567890`"
    assert config_error("workers = 0") == "line 1: `workers` must be from 1 to 16, got 0"
    assert config_error("workers = 17") == "line 1: `workers` must be from 1 to 16, got 17"
    assert config_error("timeout_ms = 3600001") == "line 1: `timeout_ms` must be from 1 to 3600000, got 3600001"
    assert config_error("job") == "line 1: cannot parse `job`"
    assert config_error("job Build takes=1") == "line 1: invalid job name `Build`"
    assert config_error("job 1st takes=1") == "line 1: invalid job name `1st`"
    assert config_error("job a takes=1\njob a takes=2") == "line 2: job `a` is defined twice"
    assert config_error("job a takes=1 at") == "line 1: cannot parse `at`"
    assert config_error("job a takes=1 at=") == "line 1: cannot parse `at=`"
    assert config_error("job a takes=1 retries=2") == "line 1: unknown job field `retries`"
    assert config_error("job a takes=1 at=5 at=6") == "line 1: job field `at` is given twice"
    assert config_error("job a takes=0") == "line 1: `takes` must be from 1 to 3600000, got 0"
    assert config_error("job a takes=1 priority=10") == "line 1: `priority` must be from 0 to 9, got 10"
    assert config_error("job a takes=1 at=soon") == "line 1: `at` must be a whole number, got `soon`"
    assert config_error("job a takes=1 script=ok,maybe") == "line 1: script steps must be `ok` or `fail`, got `maybe`"
    assert config_error("job a takes=1 script=ok,,fail") == "line 1: script steps must be `ok` or `fail`, got ``"
    assert config_error("job a at=5") == "line 1: job `a` needs `takes`"
    assert config_error("workers = 0\njob B takes=1") == "line 1: `workers` must be from 1 to 16, got 0"


def test_retry_settings():
    config = parse_config("max_retries = 3\nbackoff_ms = 250\njob a takes=10")
    assert config.max_retries == 3
    assert config.backoff_ms == 250
    defaults = parse_config("job a takes=10")
    assert defaults.max_retries == 0
    assert defaults.backoff_ms == 1000
    only_retries = parse_config("job a takes=10\nmax_retries=10")
    assert only_retries.max_retries == 10
    assert only_retries.backoff_ms == 1000
    low = parse_config("backoff_ms = 1\nmax_retries = 1\njob a takes=10")
    assert low.max_retries == 1
    assert low.backoff_ms == 1
    high = parse_config("max_retries = 1\nbackoff_ms = 600000\njob a takes=10")
    assert high.backoff_ms == 600000
    zero = parse_config("max_retries = 0\njob a takes=10")
    assert zero.max_retries == 0


def test_retry_setting_errors():
    assert config_error("max_retries = 11\njob a takes=1") == "line 1: `max_retries` must be from 0 to 10, got 11"
    assert config_error("max_retries = -1\njob a takes=1") == "line 1: `max_retries` must be a whole number, got `-1`"
    assert config_error("max_retries = 2\nbackoff_ms = 0\njob a takes=1") == (
        "line 2: `backoff_ms` must be from 1 to 600000, got 0")
    assert config_error("max_retries = 2\nbackoff_ms = 600001\njob a takes=1") == (
        "line 2: `backoff_ms` must be from 1 to 600000, got 600001")
    assert config_error("max_retries = 2\nbackoff_ms = 1.5") == "line 2: `backoff_ms` must be a whole number, got `1.5`"
    assert config_error("max_retries = 1\nmax_retries = 2\njob a takes=1") == "line 2: `max_retries` is set twice"
    assert config_error("backoff_ms = 10\nbackoff_ms = 20\nmax_retries = 1\njob a takes=1") == (
        "line 2: `backoff_ms` is set twice")
    assert config_error("max_retries\njob a takes=1") == "line 1: cannot parse `max_retries`"
    assert config_error("job a takes=1 max_retries=2") == "line 1: unknown job field `max_retries`"


def test_backoff_needs_retries():
    needs = "`backoff_ms` needs `max_retries` above 0"
    assert config_error("backoff_ms = 200\njob a takes=1") == f"line 1: {needs}"
    assert config_error("job a takes=1\nmax_retries = 0\n\nbackoff_ms = 200") == f"line 4: {needs}"
    assert config_error("backoff_ms = 200") == f"line 1: {needs}"
    assert config_error("backoff_ms = 200\njob A takes=1") == "line 2: invalid job name `A`"
    try:
        parse_config("backoff_ms = 5\njob a takes=1")
    except ConfigError as e:
        assert (e.kind, e.line, e.fields) == ("needs_retries", 1, {})
    else:
        raise AssertionError("parse_config accepted backoff_ms without max_retries")
    later = parse_config("backoff_ms = 200\nmax_retries = 1\njob a takes=1")
    assert later.max_retries == 1


def test_explain():
    assert explain(ConfigError("needs_retries", 7)) == "line 7: `backoff_ms` needs `max_retries` above 0"
    assert explain(ConfigError("no_jobs")) == "no jobs defined"
    assert explain(ConfigError("unknown_setting", 2, key="retries")) == "line 2: unknown setting `retries`"
    out_of_range = ConfigError("out_of_range", 3, key="max_retries", value=12, min=0, max=10)
    assert explain(out_of_range) == "line 3: `max_retries` must be from 0 to 10, got 12"


def test_retry_delay_doubles():
    assert retry_delay_ms(backoff_ms=100, attempt=1) == 100
    assert retry_delay_ms(backoff_ms=100, attempt=2) == 200
    assert retry_delay_ms(backoff_ms=100, attempt=3) == 400
    assert retry_delay_ms(backoff_ms=150, attempt=4) == 1200
    assert retry_delay_ms(backoff_ms=1, attempt=10) == 512
    assert retry_delay_ms(backoff_ms=600000, attempt=10) == 307200000


def test_time_format():
    assert format_time(0) == "00:00.000"
    assert format_time(1100) == "00:01.100"
    assert format_time(59999) == "00:59.999"
    assert format_time(60000) == "01:00.000"
    assert format_time(3723004) == "62:03.004"
    assert format_time(6000000) == "100:00.000"


def test_log_lines():
    assert format_event(0, Submit(job="build")) == "[00:00.000] submit build"
    assert format_event(250, Start(job="lint", worker=2, attempt=2)) == "[00:00.250] start lint on w2 (attempt 2)"
    ok = Finish(job="lint", worker=2, attempt=2, outcome=Outcome.SUCCEEDED)
    assert format_event(400, ok) == "[00:00.400] lint succeeded on w2 (attempt 2)"
    failed = Finish(job="test", worker=1, attempt=1, outcome=Outcome.FAILED)
    assert format_event(800, failed) == "[00:00.800] test failed on w1 (attempt 1)"
    slow = Finish(job="deploy", worker=3, attempt=3, outcome=Outcome.TIMED_OUT)
    assert format_event(61100, slow) == "[01:01.100] deploy timed out on w3 (attempt 3)"
    assert format_event(1700, Retry(job="test", attempt=3)) == "[00:01.700] retry test (attempt 3)"


def test_state_labels():
    assert label(Waiting()) == "waiting"
    assert label(Queued(since_ms=5, attempt=1)) == "queued"
    assert label(Running(worker=1, attempt=1, since_ms=5)) == "running"
    assert label(Succeeded(at_ms=5, attempts=1)) == "succeeded"
    assert label(Failed(at_ms=5, attempts=2)) == "failed"
    assert label(Retrying(attempt=2, at_ms=700)) == "retrying"


def test_job_lines():
    assert job_line("a", Waiting()) == "a: waiting"
    assert job_line("a", Queued(since_ms=100, attempt=1)) == "a: queued since 00:00.100 (attempt 1)"
    assert job_line("a", Running(worker=2, attempt=3, since_ms=1250)) == "a: running on w2 since 00:01.250 (attempt 3)"
    assert job_line("a", Succeeded(at_ms=300, attempts=1)) == "a: succeeded at 00:00.300 after 1 attempt"
    assert job_line("a", Failed(at_ms=2100, attempts=3)) == "a: failed at 00:02.100 after 3 attempts"
    assert job_line("test", Retrying(attempt=2, at_ms=950)) == "test: retrying at 00:00.950 (attempt 2)"


def test_a_run_without_retries_is_unchanged():
    run = run_text(NO_RETRIES)
    assert run.log == [
        "[00:00.000] submit build",
        "[00:00.000] submit lint",
        "[00:00.000] start lint on w1 (attempt 1)",
        "[00:00.000] start build on w2 (attempt 1)",
        "[00:00.050] submit test",
        "[00:00.100] submit deploy",
        "[00:00.100] submit docs",
        "[00:00.100] lint succeeded on w1 (attempt 1)",
        "[00:00.100] start deploy on w1 (attempt 1)",
        "[00:00.300] build succeeded on w2 (attempt 1)",
        "[00:00.300] start test on w2 (attempt 1)",
        "[00:00.700] test failed on w2 (attempt 1)",
        "[00:00.700] start docs on w2 (attempt 1)",
        "[00:00.900] docs succeeded on w2 (attempt 1)",
        "[00:01.100] deploy timed out on w1 (attempt 1)",
    ]
    assert run.states == {
        "build": Succeeded(at_ms=300, attempts=1),
        "lint": Succeeded(at_ms=100, attempts=1),
        "test": Failed(at_ms=700, attempts=1),
        "deploy": Failed(at_ms=1100, attempts=1),
        "docs": Succeeded(at_ms=900, attempts=1),
    }
    assert run.metrics == Metrics(submitted=5, started=5, succeeded=3, failed=2, retries=0, busy_ms=2000,
                                  wait_ms=850, makespan_ms=1100)


def test_summary_without_retries():
    config = parse_config(NO_RETRIES)
    assert summary(config, simulate(config)) == [
        "jobs: 5 on 2 workers",
        "succeeded: 3",
        "failed: 2",
        "retries: 0",
        "makespan: 00:01.100",
        "utilization: 90%",
        "average wait: 170 ms",
        "build: succeeded at 00:00.300 after 1 attempt",
        "lint: succeeded at 00:00.100 after 1 attempt",
        "test: failed at 00:00.700 after 1 attempt",
        "deploy: failed at 00:01.100 after 1 attempt",
        "docs: succeeded at 00:00.900 after 1 attempt",
    ]


def test_summary_of_a_run_that_has_not_started():
    config = parse_config("job a takes=5")
    run = Run(
        log=[],
        states={"a": Waiting()},
        metrics=Metrics(submitted=0, started=0, succeeded=0, failed=0, retries=0, busy_ms=0, wait_ms=0,
                        makespan_ms=0),
    )
    assert summary(config, run) == [
        "jobs: 1 on 1 worker",
        "succeeded: 0",
        "failed: 0",
        "retries: 0",
        "makespan: 00:00.000",
        "utilization: 0%",
        "average wait: 0 ms",
        "a: waiting",
    ]


def test_failed_and_timed_out_attempts_are_retried_with_backoff():
    assert run_text(WITH_RETRIES).log == [
        "[00:00.000] submit build",
        "[00:00.000] submit lint",
        "[00:00.000] start lint on w1 (attempt 1)",
        "[00:00.000] start build on w2 (attempt 1)",
        "[00:00.050] submit test",
        "[00:00.100] submit deploy",
        "[00:00.100] submit docs",
        "[00:00.100] lint failed on w1 (attempt 1)",
        "[00:00.100] start deploy on w1 (attempt 1)",
        "[00:00.250] retry lint (attempt 2)",
        "[00:00.300] build succeeded on w2 (attempt 1)",
        "[00:00.300] start lint on w2 (attempt 2)",
        "[00:00.400] lint succeeded on w2 (attempt 2)",
        "[00:00.400] start test on w2 (attempt 1)",
        "[00:00.800] test failed on w2 (attempt 1)",
        "[00:00.800] start docs on w2 (attempt 1)",
        "[00:00.950] retry test (attempt 2)",
        "[00:01.000] docs succeeded on w2 (attempt 1)",
        "[00:01.000] start test on w2 (attempt 2)",
        "[00:01.100] deploy timed out on w1 (attempt 1)",
        "[00:01.250] retry deploy (attempt 2)",
        "[00:01.250] start deploy on w1 (attempt 2)",
        "[00:01.400] test failed on w2 (attempt 2)",
        "[00:01.700] retry test (attempt 3)",
        "[00:01.700] start test on w2 (attempt 3)",
        "[00:02.100] test failed on w2 (attempt 3)",
        "[00:02.250] deploy timed out on w1 (attempt 2)",
        "[00:02.550] retry deploy (attempt 3)",
        "[00:02.550] start deploy on w1 (attempt 3)",
        "[00:03.550] deploy timed out on w1 (attempt 3)",
    ]


def test_final_states_after_retries():
    assert run_text(WITH_RETRIES).states == {
        "build": Succeeded(at_ms=300, attempts=1),
        "lint": Succeeded(at_ms=400, attempts=2),
        "test": Failed(at_ms=2100, attempts=3),
        "deploy": Failed(at_ms=3550, attempts=3),
        "docs": Succeeded(at_ms=1000, attempts=1),
    }


def test_metrics_count_retries_and_final_failures():
    assert run_text(WITH_RETRIES).metrics == Metrics(submitted=5, started=10, succeeded=3, failed=2, retries=5,
                                                     busy_ms=4900, wait_ms=1150, makespan_ms=3550)


def test_summary_with_retries():
    config = parse_config(WITH_RETRIES)
    assert summary(config, simulate(config)) == [
        "jobs: 5 on 2 workers",
        "succeeded: 3",
        "failed: 2",
        "retries: 5",
        "makespan: 00:03.550",
        "utilization: 69%",
        "average wait: 115 ms",
        "build: succeeded at 00:00.300 after 1 attempt",
        "lint: succeeded at 00:00.400 after 2 attempts",
        "test: failed at 00:02.100 after 3 attempts",
        "deploy: failed at 00:03.550 after 3 attempts",
        "docs: succeeded at 00:01.000 after 1 attempt",
    ]


def test_a_retry_rejoins_the_queue_behind_jobs_that_were_already_waiting():
    run = run_text("workers = 1\nmax_retries = 1\nbackoff_ms = 10\njob a takes=100 script=fail,ok\n"
                   "job b takes=50\njob c at=105 takes=50 priority=1\n")
    assert run.log == [
        "[00:00.000] submit a",
        "[00:00.000] submit b",
        "[00:00.000] start a on w1 (attempt 1)",
        "[00:00.100] a failed on w1 (attempt 1)",
        "[00:00.100] start b on w1 (attempt 1)",
        "[00:00.105] submit c",
        "[00:00.110] retry a (attempt 2)",
        "[00:00.150] b succeeded on w1 (attempt 1)",
        "[00:00.150] start c on w1 (attempt 1)",
        "[00:00.200] c succeeded on w1 (attempt 1)",
        "[00:00.200] start a on w1 (attempt 2)",
        "[00:00.300] a succeeded on w1 (attempt 2)",
    ]
    assert run.metrics == Metrics(submitted=3, started=4, succeeded=3, failed=0, retries=1, busy_ms=300,
                                  wait_ms=235, makespan_ms=300)


def test_events_due_at_the_same_time_keep_their_scheduling_order():
    run = run_text("workers = 1\nmax_retries = 1\nbackoff_ms = 50\njob late at=150 takes=10\n"
                   "job early takes=100 script=fail,ok\n")
    assert run.log == [
        "[00:00.000] submit early",
        "[00:00.000] start early on w1 (attempt 1)",
        "[00:00.100] early failed on w1 (attempt 1)",
        "[00:00.150] submit late",
        "[00:00.150] retry early (attempt 2)",
        "[00:00.150] start late on w1 (attempt 1)",
        "[00:00.160] late succeeded on w1 (attempt 1)",
        "[00:00.160] start early on w1 (attempt 2)",
        "[00:00.260] early succeeded on w1 (attempt 2)",
    ]


def test_max_retries_0_keeps_failures_final():
    run = run_text("workers = 1\nmax_retries = 0\njob flaky takes=100 script=fail,ok\njob slow takes=100")
    assert run.states == {
        "flaky": Failed(at_ms=100, attempts=1),
        "slow": Succeeded(at_ms=200, attempts=1),
    }
    assert run.metrics.retries == 0
    assert run.metrics.failed == 1
    assert len(run.log) == 6


def test_timeline_orders_by_time_then_by_push_order():
    timeline = Timeline()
    timeline.push(300, Submit(job="c"))
    timeline.push(100, Submit(job="a"))
    timeline.push(300, Retry(job="d", attempt=2))
    timeline.push(100, Submit(job="b"))
    assert len(timeline) == 4
    assert timeline.next_time() == 100
    order = []
    while len(timeline) > 0:
        item = timeline.pop()
        order.append(format_event(item.at_ms, item.event))
    assert order == [
        "[00:00.100] submit a",
        "[00:00.100] submit b",
        "[00:00.300] submit c",
        "[00:00.300] retry d (attempt 2)",
    ]
    assert timeline.next_time() is None


def test_step_for_repeats_the_last_step():
    job = Job(name="a", at_ms=0, takes_ms=1, priority=0, script=[Step.FAIL, Step.PASS])
    assert step_for(job, 1) == Step.FAIL
    assert step_for(job, 2) == Step.PASS
    assert step_for(job, 7) == Step.PASS


def test_a_job_is_tried_until_it_passes_or_runs_out_of_retries():
    rng = random.Random(11)
    cases = [(0, 0, 1), (10, 12, 1000), (0, 12, 1), (10, 0, 1000), (3, 3, 7), (3, 4, 7)]
    cases += [(rng.randint(0, 10), rng.randint(0, 12), rng.randint(1, 1000)) for _ in range(94)]
    for retries, fails, backoff in cases:
        settings = f"max_retries = {retries}\nbackoff_ms = {backoff}\n" if retries > 0 else ""
        run = run_text(f"{settings}job solo takes=10 script={'fail,' * fails}ok")
        attempts = min(fails, retries) + 1
        end = attempts * 10 + backoff * (2 ** (attempts - 1) - 1)
        passed = fails <= retries
        state = Succeeded(at_ms=end, attempts=attempts) if passed else Failed(at_ms=end, attempts=attempts)
        assert run.states == {"solo": state}
        assert run.metrics == Metrics(submitted=1, started=attempts, succeeded=1 if passed else 0,
                                      failed=0 if passed else 1, retries=attempts - 1, busy_ms=10 * attempts,
                                      wait_ms=0, makespan_ms=end)
        assert len(run.log) == 3 * attempts
