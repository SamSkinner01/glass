import random
from datetime import date

from recurrence import RuleError, between, format_date, occurrences, parse_date, parse_rule

# Rules for the property test that compares `occurrences` with `between`.
RULES = [
    "FREQ=DAILY;INTERVAL=3;BYDAY=MO,FR",
    "FREQ=WEEKLY;INTERVAL=2;BYDAY=TU,SU;WKST=SU",
    "FREQ=WEEKLY;BYDAY=MO,WE,FR;BYSETPOS=-1",
    "FREQ=MONTHLY;BYMONTHDAY=31",
    "FREQ=MONTHLY;BYDAY=-1FR,1MO",
    "FREQ=MONTHLY;BYDAY=MO,TU,WE,TH,FR;BYSETPOS=-2,3",
    "FREQ=MONTHLY;INTERVAL=4;BYMONTHDAY=-1,15;COUNT=25",
    "FREQ=YEARLY;BYMONTH=2;BYMONTHDAY=29",
    "FREQ=YEARLY;BYDAY=20MO,-1SU",
    "FREQ=YEARLY;BYMONTH=3,10;BYDAY=-1SU",
    "FREQ=DAILY;BYMONTHDAY=13;BYDAY=FR",
    "FREQ=MONTHLY;UNTIL=20300101;BYDAY=5TH",
    "FREQ=YEARLY;INTERVAL=2;BYMONTHDAY=1;BYMONTH=1,7",
    "FREQ=WEEKLY;INTERVAL=3;BYMONTH=6,7,8",
    "FREQ=YEARLY;BYWEEKNO=1,-1;BYDAY=TH,SU;WKST=SU",
    "FREQ=YEARLY;BYYEARDAY=1,100,-1,366",
    "FREQ=MONTHLY;BYMONTHDAY=1,-1;EXDATE=20240101,20240131,20300301;RDATE=19950505,20240615,20300101",
    "FREQ=WEEKLY;BYDAY=TU;COUNT=12;EXDATE=20000104,20250107;RDATE=20000101,20251231",
]


def d(text):
    y, m, dd = text.split("-")
    return date(int(y), int(m), int(dd))


def ds(texts):
    return [d(t) for t in texts]


def rule(text):
    return parse_rule(text)


def occ(text, start, limit):
    return occurrences(rule(text), start=start, limit=limit)


def within(text, start, first, last):
    return between(rule(text), start=start, first=first, last=last)


def error_of(text):
    try:
        parse_rule(text)
    except RuleError as e:
        return (e.kind, e.index, e.name, e.value)
    return None


def bad(name, value):
    return ("bad_value", 0, name, value)


def malformed(index):
    return ("malformed", index, "", "")


def unknown(name):
    return ("unknown_part", 0, name, "")


def duplicate(name):
    return ("duplicate_part", 0, name, "")


def not_allowed(name):
    return ("part_not_allowed", 0, name, "")


def ordinal(value):
    return ("ordinal_not_allowed", 0, "", value)


MISSING_FREQ = ("missing_freq", 0, "", "")
COUNT_AND_UNTIL = ("count_and_until", 0, "", "")


def is_leap(year):
    return year % 4 == 0 and (year % 100 != 0 or year % 400 == 0)


# ---------------------------------------------------------------------------
# Dates
# ---------------------------------------------------------------------------


def test_dates_parse_and_format():
    assert parse_date("2024-02-29") == date(2024, 2, 29)
    assert parse_date("0001-01-01") == date(1, 1, 1)
    assert parse_date("9999-12-31") == date(9999, 12, 31)
    assert parse_date("2000-02-29") == date(2000, 2, 29)
    assert format_date(date(5, 3, 9)) == "0005-03-09"
    assert format_date(date(2024, 12, 1)) == "2024-12-01"
    assert format_date(d("0999-10-10")) == "0999-10-10"


def test_parse_date_rejects_everything_but_real_yyyy_mm_dd_dates():
    rejected = [
        "2024-2-03",
        "2024-02-3",
        "2024-02-30",
        "2023-02-29",
        "1900-02-29",
        "2100-02-29",
        "0000-01-01",
        "2024-13-01",
        "2024-00-10",
        "2024-04-31",
        "2024-01-00",
        "20240203",
        " 2024-02-03",
        "2024-02-03 ",
        "2024/02/03",
        "+202-01-01",
        "2024-+1-05",
        "2024-02-29T00:00:00Z",
        "",
    ]
    for text in rejected:
        assert parse_date(text) is None, text


# ---------------------------------------------------------------------------
# Basic expansion
# ---------------------------------------------------------------------------


def test_daily_rules_with_an_interval_a_count_and_a_limit():
    assert occ("FREQ=DAILY;COUNT=3", d("2024-02-27"), 10) == ds(["2024-02-27", "2024-02-28", "2024-02-29"])
    assert occ("FREQ=DAILY;INTERVAL=10", d("2024-01-25"), 4) == ds(
        ["2024-01-25", "2024-02-04", "2024-02-14", "2024-02-24"]
    )
    assert occ("FREQ=DAILY;COUNT=5", d("2024-01-01"), 2) == ds(["2024-01-01", "2024-01-02"])
    assert occ("FREQ=DAILY", d("2024-01-01"), 0) == []


def test_the_start_is_an_occurrence_only_if_the_rule_produces_it():
    assert occ("FREQ=MONTHLY;BYDAY=FR", d("2024-01-03"), 3) == ds(["2024-01-05", "2024-01-12", "2024-01-19"])
    assert occ("FREQ=WEEKLY;BYDAY=MO,WE", d("2024-01-02"), 3) == ds(["2024-01-03", "2024-01-08", "2024-01-10"])
    assert occ("FREQ=YEARLY;BYMONTH=6", d("2024-01-15"), 2) == ds(["2024-06-15", "2025-06-15"])


def test_weekly_rules_default_to_the_starts_weekday():
    assert occ("FREQ=WEEKLY;COUNT=3", d("2024-02-29"), 5) == ds(["2024-02-29", "2024-03-07", "2024-03-14"])
    assert occ("FREQ=WEEKLY;INTERVAL=3", d("2024-12-25"), 3) == ds(["2024-12-25", "2025-01-15", "2025-02-05"])


def test_wkst_decides_which_weeks_an_interval_visits():
    mo = ["2024-01-06", "2024-01-15", "2024-01-20", "2024-01-29", "2024-02-03", "2024-02-12"]
    assert occ("FREQ=WEEKLY;INTERVAL=2;BYDAY=MO,SA", d("2024-01-03"), 6) == ds(mo)
    tu = ["2024-01-06", "2024-01-08", "2024-01-20", "2024-01-22", "2024-02-03", "2024-02-05"]
    assert occ("FREQ=WEEKLY;INTERVAL=2;BYDAY=MO,SA;WKST=TU", d("2024-01-03"), 6) == ds(tu)
    su = ["2024-03-06", "2024-03-17", "2024-03-20", "2024-03-31", "2024-04-03", "2024-04-14"]
    assert occ("FREQ=WEEKLY;INTERVAL=2;BYDAY=WE,SU;WKST=SU", d("2024-03-06"), 6) == ds(su)
    default = ["2024-03-06", "2024-03-10", "2024-03-20", "2024-03-24", "2024-04-03", "2024-04-07"]
    assert occ("FREQ=WEEKLY;INTERVAL=2;BYDAY=WE,SU", d("2024-03-06"), 6) == ds(default)


def test_wkst_decides_which_days_share_a_week_for_bysetpos():
    assert occ("FREQ=WEEKLY;BYDAY=MO,SU;BYSETPOS=1", d("2024-01-01"), 3) == ds(
        ["2024-01-01", "2024-01-08", "2024-01-15"]
    )
    assert occ("FREQ=WEEKLY;BYDAY=MO,SU;BYSETPOS=1;WKST=SU", d("2024-01-01"), 3) == ds(
        ["2024-01-07", "2024-01-14", "2024-01-21"]
    )


# ---------------------------------------------------------------------------
# Monthly rules
# ---------------------------------------------------------------------------


def test_monthly_days_that_dont_exist_are_skipped_never_clamped():
    assert occ("FREQ=MONTHLY;COUNT=4", d("2023-08-31"), 10) == ds(
        ["2023-08-31", "2023-10-31", "2023-12-31", "2024-01-31"]
    )
    assert occ("FREQ=MONTHLY;BYMONTHDAY=30", d("2024-01-30"), 3) == ds(["2024-01-30", "2024-03-30", "2024-04-30"])
    assert occ("FREQ=MONTHLY;BYMONTHDAY=29", d("2023-01-29"), 3) == ds(["2023-01-29", "2023-03-29", "2023-04-29"])


def test_a_monthly_interval_counts_months_not_occurrences():
    expected = ["2024-01-31", "2024-03-31", "2024-05-31", "2024-07-31", "2025-01-31"]
    assert occ("FREQ=MONTHLY;INTERVAL=2", d("2024-01-31"), 5) == ds(expected)
    assert occ("FREQ=MONTHLY;INTERVAL=5;BYMONTH=1", d("2024-01-15"), 3) == ds(
        ["2024-01-15", "2029-01-15", "2034-01-15"]
    )


def test_negative_month_days_count_back_from_the_end_of_the_month():
    assert occ("FREQ=MONTHLY;BYMONTHDAY=-1", d("2024-01-15"), 4) == ds(
        ["2024-01-31", "2024-02-29", "2024-03-31", "2024-04-30"]
    )
    assert occ("FREQ=MONTHLY;BYMONTHDAY=-30", d("2024-01-01"), 4) == ds(
        ["2024-01-02", "2024-03-02", "2024-04-01", "2024-05-02"]
    )
    assert occ("FREQ=MONTHLY;BYMONTHDAY=1,-1", d("2024-02-10"), 4) == ds(
        ["2024-02-29", "2024-03-01", "2024-03-31", "2024-04-01"]
    )
    assert occ("FREQ=YEARLY;BYMONTH=2;BYMONTHDAY=-1", d("2099-01-01"), 3) == ds(
        ["2099-02-28", "2100-02-28", "2101-02-28"]
    )


def test_ordinal_weekdays_count_within_the_month():
    assert occ("FREQ=MONTHLY;BYDAY=2MO,-1FR", d("2024-01-01"), 4) == ds(
        ["2024-01-08", "2024-01-26", "2024-02-12", "2024-02-23"]
    )
    firsts = ["2024-01-01", "2024-01-05", "2024-01-12", "2024-01-19", "2024-01-26", "2024-02-02", "2024-02-05"]
    assert occ("FREQ=MONTHLY;BYDAY=1MO,FR", d("2024-01-01"), 7) == ds(firsts)


def test_a_fifth_weekday_only_in_months_that_have_five():
    assert occ("FREQ=MONTHLY;BYDAY=5FR", d("2024-01-01"), 4) == ds(
        ["2024-03-29", "2024-05-31", "2024-08-30", "2024-11-29"]
    )
    expected = ["2024-01-01", "2024-04-01", "2024-07-01", "2024-09-02", "2024-12-02"]
    assert occ("FREQ=MONTHLY;BYDAY=-5MO", d("2024-01-01"), 5) == ds(expected)


def test_byday_and_bymonthday_must_both_match():
    assert occ("FREQ=MONTHLY;BYDAY=FR;BYMONTHDAY=13", d("2024-01-01"), 4) == ds(
        ["2024-09-13", "2024-12-13", "2025-06-13", "2026-02-13"]
    )


# ---------------------------------------------------------------------------
# BYSETPOS
# ---------------------------------------------------------------------------


def test_bysetpos_picks_from_each_periods_candidates():
    assert occ("FREQ=MONTHLY;BYDAY=MO,TU,WE,TH,FR;BYSETPOS=-2", d("2024-05-01"), 3) == ds(
        ["2024-05-30", "2024-06-27", "2024-07-30"]
    )
    assert occ("FREQ=MONTHLY;BYDAY=SA,SU;BYSETPOS=-1", d("2024-01-01"), 3) == ds(
        ["2024-01-28", "2024-02-25", "2024-03-31"]
    )


def test_bysetpos_results_are_sorted_without_repeats_or_missing_positions():
    assert occ("FREQ=MONTHLY;BYDAY=MO;BYSETPOS=-1,1,1", d("2024-01-01"), 4) == ds(
        ["2024-01-01", "2024-01-29", "2024-02-05", "2024-02-26"]
    )
    assert occ("FREQ=MONTHLY;BYMONTHDAY=15;BYSETPOS=1,-1", d("2024-01-01"), 2) == ds(["2024-01-15", "2024-02-15"])

    fifth = ["2024-01-29", "2024-04-29", "2024-07-29", "2024-09-30", "2024-12-30"]
    assert occ("FREQ=MONTHLY;BYDAY=MO;BYSETPOS=5", d("2024-01-01"), 5) == ds(fifth)
    assert occ("FREQ=MONTHLY;BYMONTHDAY=29,30,31;BYSETPOS=-1", d("2023-01-01"), 4) == ds(
        ["2023-01-31", "2023-03-31", "2023-04-30", "2023-05-31"]
    )


def test_bysetpos_applies_before_dates_before_the_start_are_removed():
    assert occ("FREQ=MONTHLY;BYDAY=TU,TH;BYSETPOS=2", d("2024-04-05"), 3) == ds(
        ["2024-05-07", "2024-06-06", "2024-07-04"]
    )


def test_bysetpos_applies_before_until():
    text = "FREQ=MONTHLY;BYDAY=MO,TU,WE,TH,FR;BYSETPOS=-1;UNTIL=20240325"
    assert occ(text, d("2024-01-01"), 10) == ds(["2024-01-31", "2024-02-29"])


# ---------------------------------------------------------------------------
# Yearly rules
# ---------------------------------------------------------------------------


def test_yearly_on_february_29_skips_years_that_arent_leap_years():
    assert occ("FREQ=YEARLY", d("2096-02-29"), 3) == ds(["2096-02-29", "2104-02-29", "2108-02-29"])
    assert occ("FREQ=YEARLY", d("1896-02-29"), 2) == ds(["1896-02-29", "1904-02-29"])
    assert occ("FREQ=YEARLY", d("1996-02-29"), 3) == ds(["1996-02-29", "2000-02-29", "2004-02-29"])


def test_a_yearly_interval_counts_years_not_occurrences():
    assert occ("FREQ=YEARLY;INTERVAL=2", d("2024-02-29"), 3) == ds(["2024-02-29", "2028-02-29", "2032-02-29"])
    assert occ("FREQ=YEARLY;INTERVAL=3", d("2024-02-29"), 3) == ds(["2024-02-29", "2036-02-29", "2048-02-29"])


def test_yearly_defaults_come_from_the_start_only_without_day_parts():
    assert occ("FREQ=YEARLY", d("2024-07-04"), 2) == ds(["2024-07-04", "2025-07-04"])
    assert occ("FREQ=YEARLY;BYMONTH=3,9", d("2024-01-31"), 3) == ds(["2024-03-31", "2025-03-31", "2026-03-31"])

    assert occ("FREQ=YEARLY;BYMONTHDAY=31", d("2024-06-01"), 4) == ds(
        ["2024-07-31", "2024-08-31", "2024-10-31", "2024-12-31"]
    )
    assert occ("FREQ=YEARLY;BYMONTHDAY=-1;INTERVAL=2;COUNT=3", d("2024-11-15"), 5) == ds(
        ["2024-11-30", "2024-12-31", "2026-01-31"]
    )


def test_yearly_ordinals_count_within_the_year_without_bymonth():
    assert occ("FREQ=YEARLY;BYDAY=20MO", d("2024-01-01"), 2) == ds(["2024-05-13", "2025-05-19"])
    assert occ("FREQ=YEARLY;BYDAY=-1FR", d("2024-01-01"), 2) == ds(["2024-12-27", "2025-12-26"])
    assert occ("FREQ=YEARLY;BYDAY=53MO", d("2019-01-01"), 2) == ds(["2024-12-30", "2029-12-31"])
    assert occ("FREQ=YEARLY;BYDAY=-53MO", d("2019-01-01"), 2) == ds(["2024-01-01", "2029-01-01"])


def test_yearly_ordinals_count_within_the_month_with_bymonth():
    assert occ("FREQ=YEARLY;BYMONTH=11;BYDAY=4TH", d("2024-01-01"), 3) == ds(
        ["2024-11-28", "2025-11-27", "2026-11-26"]
    )
    assert occ("FREQ=YEARLY;BYMONTH=1;BYDAY=-1MO", d("2024-01-01"), 2) == ds(["2024-01-29", "2025-01-27"])


def test_byyearday_counts_days_of_the_year_from_either_end():
    assert occ("FREQ=YEARLY;BYYEARDAY=366", d("2023-01-01"), 3) == ds(["2024-12-31", "2028-12-31", "2032-12-31"])
    assert occ("FREQ=YEARLY;BYYEARDAY=-366", d("2023-01-01"), 2) == ds(["2024-01-01", "2028-01-01"])
    assert occ("FREQ=YEARLY;BYYEARDAY=1,-1", d("2024-06-01"), 3) == ds(["2024-12-31", "2025-01-01", "2025-12-31"])
    assert occ("FREQ=YEARLY;BYYEARDAY=60", d("2023-01-01"), 2) == ds(["2023-03-01", "2024-02-29"])
    assert occ("FREQ=YEARLY;BYYEARDAY=100,200,300;BYMONTH=4,10", d("2023-01-01"), 4) == ds(
        ["2023-04-10", "2023-10-27", "2024-04-09", "2024-10-26"]
    )


def test_byweekno_uses_iso_weeks_by_default():
    assert occ("FREQ=YEARLY;BYWEEKNO=20;BYDAY=MO", d("2024-01-01"), 3) == ds(["2024-05-13", "2025-05-12", "2026-05-11"])
    week_one = [
        "2024-12-30",
        "2024-12-31",
        "2025-01-01",
        "2025-01-02",
        "2025-01-03",
        "2025-01-04",
        "2025-01-05",
        "2025-12-29",
        "2025-12-30",
    ]
    assert occ("FREQ=YEARLY;BYWEEKNO=1", d("2024-12-01"), 9) == ds(week_one)


def test_days_near_new_year_keep_the_week_number_of_their_own_week_numbering_year():
    assert occ("FREQ=YEARLY;BYWEEKNO=1;BYDAY=MO", d("2024-01-01"), 4) == ds(
        ["2024-01-01", "2024-12-30", "2025-12-29", "2027-01-04"]
    )
    assert occ("FREQ=YEARLY;BYWEEKNO=-1;BYDAY=FR", d("2026-06-01"), 3) == ds(["2027-01-01", "2027-12-31", "2028-12-29"])
    assert occ("FREQ=YEARLY;BYWEEKNO=53;BYDAY=TH", d("2019-01-01"), 3) == ds(["2020-12-31", "2026-12-31", "2032-12-30"])
    thursdays = ["2024-01-04", "2024-12-26", "2026-01-01", "2026-12-31", "2028-01-06", "2028-12-28"]
    assert occ("FREQ=YEARLY;INTERVAL=2;BYWEEKNO=1,-1;BYDAY=TH", d("2024-01-01"), 6) == ds(thursdays)


def test_wkst_shifts_week_numbers():
    assert occ("FREQ=YEARLY;BYWEEKNO=1;BYDAY=SU", d("2024-01-01"), 3) == ds(["2024-01-07", "2025-01-05", "2026-01-04"])
    assert occ("FREQ=YEARLY;BYWEEKNO=1;BYDAY=SU;WKST=SU", d("2024-01-01"), 3) == ds(
        ["2024-12-29", "2026-01-04", "2027-01-03"]
    )
    assert occ("FREQ=YEARLY;BYWEEKNO=53;WKST=SU;BYDAY=SA", d("2019-01-01"), 3) == ds(
        ["2021-01-02", "2026-01-03", "2032-01-03"]
    )
    assert occ("FREQ=YEARLY;BYWEEKNO=-1;WKST=SU;BYDAY=SA", d("2019-01-01"), 3) == ds(
        ["2019-12-28", "2021-01-02", "2022-01-01"]
    )


# ---------------------------------------------------------------------------
# Filters that limit
# ---------------------------------------------------------------------------


def test_parts_coarser_than_the_frequency_limit_it():
    expected = ["2024-01-05", "2024-01-09", "2024-01-11", "2024-01-15", "2024-01-17"]
    assert occ("FREQ=DAILY;BYDAY=MO,TU,WE,TH,FR;INTERVAL=2", d("2024-01-05"), 5) == ds(expected)
    assert occ("FREQ=DAILY;INTERVAL=10;BYMONTHDAY=1", d("2024-01-01"), 3) == ds(
        ["2024-01-01", "2024-03-01", "2025-11-01"]
    )

    assert occ("FREQ=WEEKLY;BYMONTH=1", d("2024-01-29"), 3) == ds(["2024-01-29", "2025-01-06", "2025-01-13"])
    assert occ("FREQ=WEEKLY;BYMONTHDAY=1,15", d("2024-01-01"), 4) == ds(
        ["2024-01-01", "2024-01-15", "2024-02-01", "2024-02-15"]
    )


# ---------------------------------------------------------------------------
# UNTIL, COUNT and between
# ---------------------------------------------------------------------------


def test_until_is_included():
    five = ["2024-01-01", "2024-01-02", "2024-01-03", "2024-01-04", "2024-01-05"]
    assert occ("FREQ=DAILY;UNTIL=20240105", d("2024-01-01"), 10) == ds(five)
    assert occ("FREQ=WEEKLY;UNTIL=20240101", d("2024-01-01"), 10) == ds(["2024-01-01"])
    assert occ("FREQ=DAILY;UNTIL=20240229", d("2024-02-28"), 5) == ds(["2024-02-28", "2024-02-29"])
    assert occ("FREQ=DAILY;UNTIL=20231231", d("2024-01-01"), 10) == []


def test_count_counts_only_dates_in_the_sequence():
    assert occ("FREQ=MONTHLY;BYMONTHDAY=1,15;COUNT=3", d("2024-01-10"), 10) == ds(
        ["2024-01-15", "2024-02-01", "2024-02-15"]
    )
    assert occ("FREQ=MONTHLY;BYMONTHDAY=31;COUNT=3", d("2024-02-01"), 10) == ds(
        ["2024-03-31", "2024-05-31", "2024-07-31"]
    )


def test_between_has_inclusive_bounds_and_count_still_counts_from_the_start():
    text = "FREQ=MONTHLY;COUNT=5"
    start = d("2024-01-15")
    assert within(text, start=start, first=d("2024-03-15"), last=d("2024-12-31")) == ds(
        ["2024-03-15", "2024-04-15", "2024-05-15"]
    )
    assert within(text, start=start, first=d("2023-01-01"), last=d("2024-02-15")) == ds(["2024-01-15", "2024-02-15"])
    assert within(text, start=start, first=d("2024-03-15"), last=d("2024-04-14")) == ds(["2024-03-15"])
    assert within(text, start=start, first=d("2024-04-14"), last=d("2024-03-15")) == []
    assert within(text, start=start, first=d("2023-01-01"), last=d("2024-01-14")) == []


# ---------------------------------------------------------------------------
# RDATE and EXDATE
# ---------------------------------------------------------------------------


def test_exdate_removes_dates_that_still_count():
    assert occ("FREQ=WEEKLY;COUNT=4;EXDATE=20240108,20240301", d("2024-01-01"), 10) == ds(
        ["2024-01-01", "2024-01-15", "2024-01-22"]
    )
    assert occ("FREQ=MONTHLY;BYMONTHDAY=1;EXDATE=20240101", d("2024-01-01"), 2) == ds(["2024-02-01", "2024-03-01"])
    text = "FREQ=DAILY;BYMONTH=6;BYMONTHDAY=15;EXDATE=20250615,20260615"
    assert occ(text, d("2024-06-01"), 3) == ds(["2024-06-15", "2027-06-15", "2028-06-15"])


def test_exdate_applies_after_bysetpos():
    text = "FREQ=MONTHLY;BYDAY=MO,TU,WE,TH,FR;BYSETPOS=-1;EXDATE=20240229"
    assert occ(text, d("2024-01-01"), 3) == ds(["2024-01-31", "2024-03-29", "2024-04-30"])


def test_rdate_adds_dates_from_the_start_on_outside_count_and_until():
    counted = "FREQ=MONTHLY;COUNT=2;RDATE=20240110,20231231,20240115,20250101"
    assert occ(counted, d("2024-01-15"), 10) == ds(["2024-01-15", "2024-02-15", "2025-01-01"])
    assert occ("FREQ=DAILY;RDATE=20240105;UNTIL=20240102", d("2024-01-01"), 10) == ds(
        ["2024-01-01", "2024-01-02", "2024-01-05"]
    )
    excluded = "FREQ=DAILY;UNTIL=20240103;RDATE=20240110;EXDATE=20240102,20240110"
    assert occ(excluded, d("2024-01-01"), 10) == ds(["2024-01-01", "2024-01-03"])
    assert occ("FREQ=MONTHLY;BYMONTH=2;BYMONTHDAY=30;RDATE=20300101,20240505", d("2024-01-01"), 5) == ds(
        ["2024-05-05", "2030-01-01"]
    )
    assert occ("FREQ=WEEKLY;RDATE=20240103,20240104", d("2024-01-01"), 3) == ds(["2024-01-01", "2024-01-03", "2024-01-04"])
    assert within(
        "FREQ=YEARLY;RDATE=20240704,20240101", start=d("2024-01-01"), first=d("2024-06-01"), last=d("2025-12-31")
    ) == ds(["2024-07-04", "2025-01-01"])


# ---------------------------------------------------------------------------
# Where sequences end
# ---------------------------------------------------------------------------


def test_rule_dates_end_after_1000_visited_periods_without_one():
    assert occ("FREQ=MONTHLY;BYMONTH=2;BYMONTHDAY=30", d("2024-01-01"), 5) == []
    assert occ("FREQ=MONTHLY;BYDAY=6FR", d("2024-01-01"), 5) == []
    assert occ("FREQ=WEEKLY;BYMONTHDAY=31;BYMONTH=4", d("2024-01-01"), 5) == []
    assert occ("FREQ=YEARLY;BYMONTH=4;BYMONTHDAY=31", d("2024-01-01"), 5) == []

    text = "FREQ=DAILY;BYMONTH=2;BYMONTHDAY=29"
    assert occ(text, d("2023-03-01"), 3) == ds(["2024-02-29"])
    assert occ(text, d("2101-06-05"), 3) == ds(["2104-02-29"])
    assert occ(text, d("2101-06-04"), 3) == []
    every_other_day = "FREQ=DAILY;INTERVAL=2;BYMONTH=2;BYMONTHDAY=29"
    assert occ(every_other_day, d("2098-09-09"), 3) == ds(["2104-02-29"])
    assert occ(every_other_day, d("2098-09-07"), 3) == []


def test_sequences_end_at_9999_12_31():
    assert occ("FREQ=DAILY", d("9999-12-30"), 5) == ds(["9999-12-30", "9999-12-31"])
    assert occ("FREQ=YEARLY", d("9997-03-01"), 5) == ds(["9997-03-01", "9998-03-01", "9999-03-01"])
    assert occ("FREQ=MONTHLY;BYMONTHDAY=-1", d("9999-11-01"), 5) == ds(["9999-11-30", "9999-12-31"])
    assert occ("FREQ=WEEKLY;BYDAY=FR,SA,SU", d("9999-12-20"), 5) == ds(
        ["9999-12-24", "9999-12-25", "9999-12-26", "9999-12-31"]
    )
    assert occ("FREQ=YEARLY;BYDAY=-1MO", d("9998-06-01"), 5) == ds(["9998-12-28", "9999-12-27"])
    assert within("FREQ=DAILY", start=d("9999-12-25"), first=d("9999-12-30"), last=d("9999-12-31")) == ds(
        ["9999-12-30", "9999-12-31"]
    )


def test_days_before_0001_01_01_are_never_candidates():
    assert occ("FREQ=WEEKLY;WKST=SU;BYDAY=SU,SA", d("0001-01-01"), 3) == ds(
        ["0001-01-06", "0001-01-07", "0001-01-13"]
    )
    assert occ("FREQ=WEEKLY;WKST=SU;BYDAY=SU,MO;BYSETPOS=1", d("0001-01-01"), 3) == ds(
        ["0001-01-01", "0001-01-07", "0001-01-14"]
    )


def test_weekdays_far_from_the_start():
    fourth_thursdays = [
        "0001-07-26",
        "1001-07-23",
        "2001-07-26",
        "3001-07-23",
        "4001-07-26",
        "5001-07-23",
        "6001-07-26",
        "7001-07-23",
        "8001-07-26",
        "9001-07-23",
    ]
    assert occ("FREQ=YEARLY;INTERVAL=1000;BYMONTH=7;BYDAY=4TH", d("0001-01-01"), 20) == ds(fourth_thursdays)
    assert occ("FREQ=DAILY;BYDAY=SU", d("0001-01-01"), 2) == ds(["0001-01-07", "0001-01-14"])
    assert occ("FREQ=MONTHLY;INTERVAL=1000;BYDAY=1MO", d("1600-02-01"), 4) == ds(
        ["1600-02-07", "1683-06-07", "1766-10-06", "1850-02-04"]
    )


# ---------------------------------------------------------------------------
# Parsing
# ---------------------------------------------------------------------------


def test_valid_number_forms():
    assert occ("FREQ=MONTHLY;INTERVAL=007", d("2024-01-01"), 3) == ds(["2024-01-01", "2024-08-01", "2025-03-01"])
    assert occ("FREQ=MONTHLY;BYDAY=+2MO,05TH", d("2024-01-01"), 3) == ds(["2024-01-08", "2024-02-12", "2024-02-29"])
    assert occ("FREQ=MONTHLY;BYMONTHDAY=+5;BYSETPOS=+1", d("2024-01-01"), 3) == ds(
        ["2024-01-05", "2024-02-05", "2024-03-05"]
    )
    assert occ("FREQ=DAILY;BYMONTH=03", d("2024-01-01"), 2) == ds(["2024-03-01", "2024-03-02"])
    assert error_of("FREQ=YEARLY;INTERVAL=1000;COUNT=100000;BYSETPOS=366,-366;BYDAY=53SU,-53SA") is None
    assert error_of("WKST=SU;BYMONTHDAY=31,-31,1,1;FREQ=WEEKLY;UNTIL=99991231") is None
    assert error_of("FREQ=YEARLY;BYWEEKNO=53,-53,+1;BYYEARDAY=366,-366;RDATE=00010101;EXDATE=99991231") is None


def test_malformed_parts():
    assert error_of("") == malformed(1)
    assert error_of("FREQ=DAILY;") == malformed(2)
    assert error_of("FREQ=DAILY;;COUNT=2") == malformed(2)
    assert error_of("FREQ=DAILY;COUNT=2;BYDAY") == malformed(3)
    assert error_of("=DAILY") == malformed(1)
    assert error_of("FREQ") == malformed(1)


def test_unknown_and_duplicate_parts():
    assert error_of("freq=DAILY") == unknown("freq")
    assert error_of("FREQ=DAILY; COUNT=2") == unknown(" COUNT")
    assert error_of("FREQ=DAILY;BYHOUR=1") == unknown("BYHOUR")
    assert error_of("RRULE:FREQ=DAILY") == unknown("RRULE:FREQ")
    assert error_of("FREQ=DAILY;COUNT=2;COUNT=3") == duplicate("COUNT")
    assert error_of("FREQ=DAILY;FREQ=DAILY") == duplicate("FREQ")
    assert error_of("FREQ=DAILY;COUNT=2;COUNT=x") == duplicate("COUNT")


def test_bad_single_values():
    assert error_of("FREQ=daily") == bad("FREQ", "daily")
    assert error_of("FREQ=DAILY=2") == bad("FREQ", "DAILY=2")
    assert error_of("FREQ=HOURLY") == bad("FREQ", "HOURLY")
    assert error_of("FREQ=") == bad("FREQ", "")
    assert error_of("FREQ=DAILY;INTERVAL=0") == bad("INTERVAL", "0")
    assert error_of("FREQ=DAILY;INTERVAL=1001") == bad("INTERVAL", "1001")
    assert error_of("FREQ=DAILY;INTERVAL=-1") == bad("INTERVAL", "-1")
    assert error_of("FREQ=DAILY;COUNT=100001") == bad("COUNT", "100001")
    assert error_of("FREQ=DAILY;COUNT=0") == bad("COUNT", "0")
    assert error_of("FREQ=DAILY;COUNT=99999999999999999999") == bad("COUNT", "99999999999999999999")
    assert error_of("FREQ=WEEKLY;WKST=mo") == bad("WKST", "mo")
    assert error_of("FREQ=WEEKLY;WKST=MON") == bad("WKST", "MON")


def test_numbers_are_ascii_digits_with_a_sign_only_where_allowed():
    assert error_of("FREQ=DAILY;INTERVAL=+2") == bad("INTERVAL", "+2")
    assert error_of("FREQ=DAILY;COUNT= 3") == bad("COUNT", " 3")
    assert error_of("FREQ=DAILY;COUNT=3 ") == bad("COUNT", "3 ")
    assert error_of("FREQ=DAILY;COUNT=1_0") == bad("COUNT", "1_0")
    assert error_of("FREQ=DAILY;COUNT=３") == bad("COUNT", "３")
    assert error_of("FREQ=DAILY;BYMONTH=+3") == bad("BYMONTH", "+3")
    assert error_of("FREQ=MONTHLY;BYMONTHDAY=1,-0") == bad("BYMONTHDAY", "-0")
    assert error_of("FREQ=MONTHLY;BYMONTHDAY=+-5") == bad("BYMONTHDAY", "+-5")


def test_bad_list_items():
    assert error_of("FREQ=YEARLY;BYMONTH=1,13,0") == bad("BYMONTH", "13")
    assert error_of("FREQ=YEARLY;BYMONTH=") == bad("BYMONTH", "")
    assert error_of("FREQ=YEARLY;BYMONTH=1,") == bad("BYMONTH", "")
    assert error_of("FREQ=MONTHLY;BYMONTHDAY=0") == bad("BYMONTHDAY", "0")
    assert error_of("FREQ=MONTHLY;BYMONTHDAY=-32") == bad("BYMONTHDAY", "-32")
    assert error_of("FREQ=MONTHLY;BYDAY=MO;BYSETPOS=367") == bad("BYSETPOS", "367")
    assert error_of("FREQ=MONTHLY;BYDAY=MO;BYSETPOS=-367") == bad("BYSETPOS", "-367")
    assert error_of("FREQ=MONTHLY;BYDAY=MO,+MO") == bad("BYDAY", "+MO")
    assert error_of("FREQ=MONTHLY;BYDAY=54MO") == bad("BYDAY", "54MO")
    assert error_of("FREQ=MONTHLY;BYDAY=0MO") == bad("BYDAY", "0MO")
    assert error_of("FREQ=MONTHLY;BYDAY=mo") == bad("BYDAY", "mo")
    assert error_of("FREQ=MONTHLY;BYDAY=MON") == bad("BYDAY", "MON")
    assert error_of("FREQ=MONTHLY;BYDAY=1 MO") == bad("BYDAY", "1 MO")
    assert error_of("FREQ=MONTHLY;BYDAY=MO,,TU") == bad("BYDAY", "")
    assert error_of("FREQ=YEARLY;BYWEEKNO=54") == bad("BYWEEKNO", "54")
    assert error_of("FREQ=YEARLY;BYWEEKNO=1,0") == bad("BYWEEKNO", "0")
    assert error_of("FREQ=YEARLY;BYYEARDAY=-367") == bad("BYYEARDAY", "-367")
    assert error_of("FREQ=DAILY;RDATE=20240101,2024-01-02") == bad("RDATE", "2024-01-02")
    assert error_of("FREQ=DAILY;EXDATE=20230229") == bad("EXDATE", "20230229")


def test_until_is_written_yyyymmdd():
    assert error_of("FREQ=DAILY;UNTIL=2024-01-01") == bad("UNTIL", "2024-01-01")
    assert error_of("FREQ=DAILY;UNTIL=20230229") == bad("UNTIL", "20230229")
    assert error_of("FREQ=DAILY;UNTIL=00000101") == bad("UNTIL", "00000101")
    assert error_of("FREQ=DAILY;UNTIL=2024010") == bad("UNTIL", "2024010")
    assert error_of("FREQ=DAILY;UNTIL=+0240101") == bad("UNTIL", "+0240101")


def test_rule_level_errors_and_the_order_of_all_checks():
    assert error_of("COUNT=3") == MISSING_FREQ
    assert error_of("INTERVAL=2;COUNT=3;UNTIL=20240101") == MISSING_FREQ
    assert error_of("FREQ=DAILY;COUNT=3;UNTIL=20240101") == COUNT_AND_UNTIL
    assert error_of("UNTIL=20240101;FREQ=WEEKLY;BYDAY=1MO;COUNT=1") == COUNT_AND_UNTIL
    assert error_of("FREQ=WEEKLY;BYDAY=MO,+1TU,2WE") == ordinal("+1TU")
    assert error_of("FREQ=DAILY;BYDAY=-1SU") == ordinal("-1SU")
    assert error_of("BYDAY=1MO;FREQ=DAILY;COUNT=0") == bad("COUNT", "0")
    assert error_of("FREQ=DAILY;BYDAY=2MO;X=1") == unknown("X")
    assert error_of("FOO;FREQ=DAILY") == malformed(1)
    assert error_of("FREQ=MONTHLY;BYDAY=-1SU;BYMONTHDAY=-31") is None
    assert error_of("FREQ=MONTHLY;BYYEARDAY=1;BYWEEKNO=1") == not_allowed("BYYEARDAY")
    assert error_of("BYWEEKNO=5;FREQ=DAILY;BYYEARDAY=1") == not_allowed("BYWEEKNO")
    assert error_of("FREQ=WEEKLY;COUNT=2;UNTIL=20240101;BYWEEKNO=1") == COUNT_AND_UNTIL
    assert error_of("FREQ=WEEKLY;BYWEEKNO=1;BYDAY=1MO") == not_allowed("BYWEEKNO")
    assert error_of("FREQ=YEARLY;BYWEEKNO=1;BYDAY=MO,-1FR") == ordinal("-1FR")
    assert error_of("FREQ=YEARLY;BYYEARDAY=1;BYDAY=1MO") is None


# ---------------------------------------------------------------------------
# Properties
# ---------------------------------------------------------------------------


def test_between_agrees_with_occurrences():
    rng = random.Random(41)
    cases = [(0, 1990, 1, 1), (17, 2039, 12, 28), (7, 2039, 12, 28), (11, 1990, 1, 1), (16, 1990, 1, 1)]
    cases += [
        (rng.randrange(len(RULES)), rng.randrange(1990, 2040), rng.randint(1, 12), rng.randint(1, 28))
        for _ in range(95)
    ]
    for i, y, m, dd in cases:
        r = rule(RULES[i])
        start = date(y, m, dd)
        all_ = occurrences(r, start=start, limit=30)
        for k, x in enumerate(all_):
            assert x >= start
            if k > 0:
                assert all_[k - 1] < x
        assert occurrences(r, start=start, limit=10) == all_[:10]
        last = all_[29] if len(all_) == 30 else date(9999, 12, 31)
        assert between(r, start=start, first=start, last=last) == all_
        if len(all_) >= 20:
            assert between(r, start=start, first=all_[5], last=all_[14]) == all_[5:15]


def test_the_first_monday_and_the_last_sunday_of_every_year():
    rng = random.Random(42)
    years = [1, 9999, 1900, 2000, 2100] + [rng.randrange(1, 10000) for _ in range(95)]
    for year in years:
        y = year - 1
        jan1 = (y * 365 + y // 4 - y // 100 + y // 400) % 7
        monday = 1 + (7 - jan1) % 7
        start = date(year, 1, 1)
        assert occ("FREQ=YEARLY;BYDAY=1MO", start, 1) == [date(year, 1, monday)]
        assert occ("FREQ=MONTHLY;BYDAY=MO;BYSETPOS=1", start, 1) == [date(year, 1, monday)]
        size = 366 if is_leap(year) else 365
        dec31 = (jan1 + size - 1) % 7
        sunday = 31 - (dec31 + 1) % 7
        assert occ("FREQ=YEARLY;BYDAY=-1SU", start, 1) == [date(year, 12, sunday)]


def test_february_29_exists_exactly_in_leap_years():
    rng = random.Random(43)
    years = [1, 9999, 9996, 9997, 1900, 2000, 2100] + [rng.randrange(1, 10000) for _ in range(93)]
    for year in years:
        start = date(year, 2, 1)
        last = 29 if is_leap(year) else 28
        assert occ("FREQ=MONTHLY;BYMONTHDAY=-1", start, 1) == [date(year, 2, last)]
        nxt = year
        while not is_leap(nxt):
            nxt += 1
        expected = [] if nxt > 9999 else [date(nxt, 2, 29)]
        assert occ("FREQ=YEARLY;BYMONTH=2;BYMONTHDAY=29", start, 1) == expected
