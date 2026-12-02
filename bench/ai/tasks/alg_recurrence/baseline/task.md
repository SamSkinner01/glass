# Expand recurrence rules

Write the Python module `recurrence.py`. It expands calendar recurrence rules such as `FREQ=MONTHLY;BYDAY=-1FR;COUNT=5` ("the last Friday of every month, five times") into dates. The rules are a self-contained simplification of iCalendar's RRULE (RFC 5545) for whole dates: there are no times and no time zones, and the extra dates and exceptions (RDATE and EXDATE) are written inside the rule. Where this spec and RFC 5545 differ, follow this spec.

Use only the standard library. In particular, don't use `dateutil.rrule`: its rules differ from these.

## What to implement

```python
from datetime import date


class RuleError(Exception):
    """Why a rule couldn't be parsed (see "Errors").

    kind is "malformed", "unknown_part", "duplicate_part", "bad_value", "missing_freq",
    "count_and_until", "part_not_allowed" or "ordinal_not_allowed".
    """

    def __init__(self, kind: str, index: int = 0, name: str = "", value: str = ""):
        super().__init__(kind, index, name, value)
        self.kind = kind
        self.index = index
        self.name = name
        self.value = value


def parse_date(text: str) -> date | None:
    """Parses a date written YYYY-MM-DD."""


def format_date(d: date) -> str:
    """Formats a date as YYYY-MM-DD."""


def parse_rule(text: str) -> Rule:
    """Parses a rule; raises RuleError."""


def occurrences(rule: Rule, start: date, limit: int) -> list[date]:
    """The first `limit` occurrences of `rule` from `start`, fewer if there are fewer."""


def between(rule: Rule, start: date, first: date, last: date) -> list[date]:
    """The occurrences of `rule` from `start` that fall from `first` to `last`, both included."""
```

Include the `RuleError` class exactly as shown. Also define a class `Rule`, with whatever fields you like; the tests only get rules from `parse_rule` and pass them back. Dates are `datetime.date` values. Every date the tests pass in is a real date from 0001-01-01 to 9999-12-31 (exactly the range of `datetime.date`), and `limit` is never negative.

## Dates

- The calendar is the proleptic Gregorian calendar for every year from 1 to 9999, as in `datetime.date`. A year is a leap year when it is divisible by 4, except that a year divisible by 100 is a leap year only if it is also divisible by 400 (2000 was, 2100 isn't). 0001-01-01 was a Monday, and so was 2024-01-01.
- `parse_date` accepts exactly ten characters: four ASCII digits, `-`, two ASCII digits, `-`, two ASCII digits, which must form a real date from 0001-01-01 to 9999-12-31. Anything else gives `None`, for example `2024-2-03`, `2024-02-30`, `0000-01-01`, `20240203` and ` 2024-02-03`. `date.fromisoformat` accepts some texts that must be rejected here, such as `20240203`, so check the text yourself.
- `format_date` writes the year with four digits and the month and day with two: `0005-03-09`.

## Rule text

A rule is a list of **parts** separated by `;`, numbered from 1. Each part is `NAME=VALUE`: the name is the text before the part's first `=`, and the value is everything after that `=`. Parts may come in any order. Nothing is trimmed, and names and keyword values are upper case and case-sensitive.

| Part | Value | When absent |
|---|---|---|
| `FREQ` | `DAILY`, `WEEKLY`, `MONTHLY` or `YEARLY` | required |
| `INTERVAL` | an unsigned integer from 1 to 1000 | 1 |
| `COUNT` | an unsigned integer from 1 to 100000 | no limit |
| `UNTIL` | a compact date (below) | no limit |
| `BYMONTH` | a list of unsigned integers from 1 to 12 | no filter |
| `BYWEEKNO` | a list of signed integers from 1 to 53 or from -53 to -1 | no filter |
| `BYYEARDAY` | a list of signed integers from 1 to 366 or from -366 to -1 | no filter |
| `BYMONTHDAY` | a list of signed integers from 1 to 31 or from -31 to -1 | no filter |
| `BYDAY` | a list of weekdays, each with an optional ordinal (below) | no filter |
| `BYSETPOS` | a list of signed integers from 1 to 366 or from -366 to -1 | none |
| `WKST` | a weekday code: `MO`, `TU`, `WE`, `TH`, `FR`, `SA` or `SU` | `MO` |
| `RDATE` | a list of compact dates | none |
| `EXDATE` | a list of compact dates | none |

- A **list** is one or more items separated by `,`. An empty item is invalid (`BYMONTH=`, `BYMONTH=1,,2`, `BYMONTH=1,`). An item may repeat, which changes nothing.
- An **unsigned integer** is one or more ASCII digits `0`-`9`; leading zeros are allowed (`03` is 3). A **signed integer** is an unsigned integer with an optional `+` or `-` in front. Nothing else is a number: no spaces, no `_`, no digits other than ASCII ones, and no sign on an unsigned integer (`INTERVAL=+2` is invalid). `int()` accepts surrounding whitespace, `_` between digits, non-ASCII digits and a leading `+` or `-`, so check the characters yourself.
- A **compact date** is written `YYYYMMDD`: exactly eight ASCII digits forming a real date from 0001-01-01 to 9999-12-31 (`20240229`).
- A **`BYDAY` item** ends with a weekday code. Whatever comes before the code, if anything, is the item's **ordinal**: a signed integer from 1 to 53 or from -53 to -1. So `FR`, `2MO`, `+2MO`, `-1SU` and `05TH` are valid items, and `+MO`, `0MO`, `54MO`, `mo`, `MON` and `1 MO` are not.

## Errors

`parse_rule` checks the parts one at a time from the first, each one completely before the next, and raises a `RuleError` for the first problem it finds. Each kind sets only the fields listed; the others keep their defaults (`0` and `""`).

1. `RuleError("malformed", index=...)`: the part has no `=`, or nothing before its first `=`. `index` is the part's number, counting from 1. The empty rule `""` is a single empty part, and a `;` at the end of a rule leaves an empty last part: both are malformed.
2. `RuleError("unknown_part", name=...)`: the name isn't one of the thirteen in the table, written exactly (`freq`, `BYHOUR` and ` COUNT` are unknown).
3. `RuleError("duplicate_part", name=...)`: the name already appeared in an earlier part.
4. `RuleError("bad_value", name=..., value=...)`: the value is invalid. For `FREQ`, `INTERVAL`, `COUNT`, `UNTIL` and `WKST`, `value` is the whole value: `FREQ=DAILY=2` gives `name="FREQ", value="DAILY=2"`. For a list part, it is the first invalid item from the left, or `""` for an empty item: `BYMONTH=1,13,0` gives `name="BYMONTH", value="13"`.

When every part is valid, it then checks the following, in this order:

5. `RuleError("missing_freq")`: there is no `FREQ` part.
6. `RuleError("count_and_until")`: the rule has both `COUNT` and `UNTIL`.
7. `RuleError("part_not_allowed", name=...)`: `FREQ` isn't `YEARLY` and the rule has `BYWEEKNO` or `BYYEARDAY`. `name` is whichever of the two comes first in the rule.
8. `RuleError("ordinal_not_allowed", value=...)`: a `BYDAY` item has an ordinal, and `FREQ` is `DAILY` or `WEEKLY` or the rule has `BYWEEKNO`. `value` is the first such item, as written: `FREQ=WEEKLY;BYDAY=MO,+1TU` gives `value="+1TU"`.

## Occurrences

A rule and a start date define one **sequence of occurrences**, in increasing date order and without repeats. `occurrences` returns the first `limit` dates of the sequence, or all of them if it has fewer. `between` returns the dates of the sequence from `first` to `last`, both included, in order, and `[]` when `first` is after `last`. Both see the same sequence: it always begins at `start`, so `COUNT` and the end rules below count from `start`, not from `first`.

Steps 1 to 4 build the **rule dates**; step 5 adds `RDATE` and removes `EXDATE` to give the sequence.

### 1. Defaults from the start date

When the rule has none of `BYDAY`, `BYMONTHDAY`, `BYYEARDAY` and `BYWEEKNO`, it takes defaults from `start`:

- `WEEKLY`: `BYDAY` is the weekday of `start`.
- `MONTHLY`: `BYMONTHDAY` is the day of the month of `start`.
- `YEARLY`: `BYMONTHDAY` is the day of the month of `start`, and if there is no `BYMONTH`, `BYMONTH` is the month of `start`.
- `DAILY`: no defaults.

So `FREQ=MONTHLY` from 2024-01-31 means "the 31st of every month that has one", and `FREQ=YEARLY;BYMONTHDAY=1` means "the 1st of every month".

### 2. Periods

The frequency divides the calendar into **periods**: single days for `DAILY`, weeks of seven days beginning on the `WKST` weekday for `WEEKLY`, calendar months for `MONTHLY` and calendar years for `YEARLY`. Period 0 is the period that contains `start`. Each next period visited is `INTERVAL` periods after the previous one, and the periods in between are skipped entirely: `INTERVAL` counts periods, not occurrences. `WKST` matters only for `WEEKLY` periods and for `BYWEEKNO`.

### 3. Each visited period, in order

1. **Candidates.** The candidates are the days of the period that pass every filter the rule has, defaults included, in date order. Days before 0001-01-01 or after 9999-12-31 are never candidates.
   - `BYMONTH`: the day's month is in the list.
   - `BYYEARDAY`: some item n matches the day. For n > 0 that is the n-th day of the year (1 is January 1); for n < 0 it is the (-n)-th day counting back from December 31 (`-1` is December 31). `366` and `-366` exist only in leap years.
   - `BYWEEKNO`: some item n matches the day's **week number** (below): its week is week n of its week-numbering year (n > 0), or the (-n)-th week counting back from the last week of that week-numbering year (n < 0, so `-1` is the last week).
   - `BYMONTHDAY`: some item n matches the day. For n > 0 that is the n-th day of the month; for n < 0 it is the (-n)-th day counting back from the end of the month, so `-1` is the last day. An item that doesn't exist in a month (`31` in April, `-30` in February) matches nothing in that month: dates are never moved or clamped.
   - `BYDAY`: some item matches the day. The day's weekday must be the item's weekday, and if the item has an ordinal n, the day must also be the n-th day with that weekday (n > 0), or the (-n)-th counting back from the end (n < 0), **within its month** for `MONTHLY` and for `YEARLY` with `BYMONTH`, and **within its year** for `YEARLY` without `BYMONTH`. An ordinal that doesn't exist, such as a fifth Friday in a month with four, matches nothing. Items with and without ordinals can be mixed: `BYDAY=1MO,FR` matches the first Monday and every Friday.

   A day must pass all the filters, so `FREQ=MONTHLY;BYDAY=FR;BYMONTHDAY=13` is every Friday the 13th. In RFC 5545's words, a part finer than the frequency expands each period and a coarser part limits it:

   | | `DAILY` | `WEEKLY` | `MONTHLY` | `YEARLY` |
   |---|---|---|---|---|
   | `BYMONTH` | limits | limits | limits | expands |
   | `BYWEEKNO` | not allowed | not allowed | not allowed | expands |
   | `BYYEARDAY` | not allowed | not allowed | not allowed | expands |
   | `BYMONTHDAY` | limits | limits | expands | expands |
   | `BYDAY` | limits | expands | expands | expands |

2. **`BYSETPOS`.** If the rule has `BYSETPOS`, only the candidates at the listed positions are kept: n > 0 is the n-th candidate of the period, and n < 0 the (-n)-th counting back from the last. A position past either end selects nothing, and a date selected twice is kept once, in date order.
3. **Start and `UNTIL`.** Dates before `start` are removed, and so are dates after `UNTIL` (a date equal to `UNTIL` stays). This happens after `BYSETPOS`: with `BYSETPOS=1`, if the first candidate of period 0 is before `start`, period 0 adds nothing.
4. **Append** the remaining dates to the rule dates, in order. With `COUNT`, the rule dates end as soon as there are `COUNT` of them.

**Week numbers.** Weeks begin on the `WKST` weekday. Week 1 of a year Y is the week that contains January 4 of Y, which is the first week with at least four days in Y. The weeks from week 1 of Y up to the week before week 1 of Y+1 make up the **week-numbering year** Y and are numbered 1, 2, … up to its last week, 52 or 53. Every day belongs to exactly one week-numbering year, which can differ from its calendar year: up to three days at the start of January can belong to the last week of the previous week-numbering year, and up to three days at the end of December to week 1 of the next one. A day's week number always refers to its own week-numbering year, even when that isn't the calendar year being expanded. With `WKST=MO`, these are the ISO 8601 weeks that `date.isocalendar()` returns; other `WKST` values shift them.

`start` itself is a rule date only if these steps put it there. Unlike RFC 5545's DTSTART, it is never added on its own.

### 4. Where the rule dates end

The rule dates end at the first of these:

- there are `COUNT` of them;
- the next period to visit begins after `UNTIL` or after 9999-12-31, since no later date can be a rule date;
- **1000 visited periods in a row**, counting from period 0, have added no rule date. The rule dates end after the 1000th of them. Skipped periods don't count; only visited ones do.

The last rule ends rules that never match, such as `FREQ=MONTHLY;BYMONTH=2;BYMONTHDAY=30`, which has no rule dates at all. It also ends a rule at its first gap of 1000 visited periods, even if dates would match later.

### 5. `RDATE` and `EXDATE`

The sequence of occurrences is the rule dates, plus every `RDATE` date that is not before `start`, minus every `EXDATE` date, in increasing order, each date once.

- An `RDATE` date is an occurrence even if the rule would never produce it, even if it is after `UNTIL`, and even after the rule dates have ended. `RDATE` dates are not rule dates: they don't count toward `COUNT` or the 1000-period rule.
- An `EXDATE` date is never an occurrence, even if it is also an `RDATE` date. Removing a rule date doesn't undo anything: it still counts toward `COUNT`, it still counts as added for the 1000-period rule, and `BYSETPOS` doesn't pick another date instead. With `FREQ=DAILY;COUNT=3;EXDATE=20240102` from 2024-01-01, the occurrences are 2024-01-01 and 2024-01-03.

### Examples

| Rule | Start | First occurrences |
|---|---|---|
| `FREQ=MONTHLY` | 2024-01-31 | 2024-01-31, 2024-03-31, 2024-05-31, 2024-07-31, 2024-08-31 |
| `FREQ=YEARLY;BYMONTHDAY=1` | 2024-03-15 | 2024-04-01, 2024-05-01, 2024-06-01 |
| `FREQ=MONTHLY;BYDAY=MO,TU,WE,TH,FR;BYSETPOS=-1` | 2024-01-01 | 2024-01-31, 2024-02-29, 2024-03-29, 2024-04-30 |
| `FREQ=MONTHLY;BYDAY=MO,TU,WE,TH,FR;BYSETPOS=1` | 2024-01-15 | 2024-02-01, 2024-03-01, 2024-04-01 |
| `FREQ=WEEKLY;INTERVAL=2;BYDAY=TU,SU;COUNT=4` | 1997-08-05 | 1997-08-05, 1997-08-10, 1997-08-19, 1997-08-24 (all four) |
| the same with `;WKST=SU` | 1997-08-05 | 1997-08-05, 1997-08-17, 1997-08-19, 1997-08-31 (all four) |
| `FREQ=YEARLY;BYWEEKNO=20;BYDAY=MO` | 2024-01-01 | 2024-05-13, 2025-05-12, 2026-05-11 |

Following the steps day by day is fast enough: no test makes a correct solution look at more than a few hundred thousand candidate days.
