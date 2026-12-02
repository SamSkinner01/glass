import random

from money import AmountError, convert, decimals_of, format_amount, parse_amount, parse_rate
from split import Expense, Ledger, LedgerError, Transfer, balances, parse_ledger, report, settle, split_amount

SAMPLE = """# Lisbon trip
members alice bob carol dave

2026-03-01 | alice | 120.00 EUR | equal | Dinner at Ramiro
2026-03-02 | bob   | 4,500 JPY  | weights alice:2 bob:1 | Taxi
2026-03-03 | carol | 30.000 KWD | percent alice:33.33 bob:33.33 carol:33.34 | Hotel deposit for the first night
2026-03-04 | dave  | 50.00 USD  | exact alice:20.00 dave:30.00 | Tickets | museum
2026-03-05 | alice | -20.00 EUR | equal alice bob | Refund
"""

SAMPLE_RATES = {"USD": "0.921053", "JPY": "0.006142", "KWD": "2.981234"}

EUR_RATES = {"USD": "0.921053", "GBP": "1.17284", "CHF": "1.046875", "JPY": "0.006142", "KWD": "2.981234"}


def amount_error(text, decimals):
    try:
        value = parse_amount(text, decimals)
    except AmountError as e:
        return (e.kind, e.allowed)
    raise AssertionError(f"parse_amount({text!r}, {decimals}) returned {value!r} instead of raising")


def ledger_error(text, rates=None, settlement="EUR"):
    try:
        value = parse_ledger(text, EUR_RATES if rates is None else rates, settlement)
    except LedgerError as e:
        return (e.line, e.message)
    raise AssertionError(f"parse_ledger({text!r}) returned {value!r} instead of raising")


def report_error(text, rates=None, settlement="EUR"):
    try:
        value = report(text, EUR_RATES if rates is None else rates, settlement)
    except LedgerError as e:
        return (e.line, e.message)
    raise AssertionError(f"report({text!r}) returned {value!r} instead of raising")


def line_error(line, rates=None, settlement="EUR"):
    """The error for one expense line after a fixed members line (so the line is line 2)."""
    return ledger_error("members ann ben cy\n" + line, rates, settlement)


def expenses(text, rates=None, settlement="EUR"):
    return parse_ledger(text, EUR_RATES if rates is None else rates, settlement).expenses


# --- money -------------------------------------------------------------------------------


def test_decimals_of_the_known_currencies():
    assert [decimals_of(c) for c in ["USD", "EUR", "GBP", "CHF", "JPY", "KWD"]] == [2, 2, 2, 2, 0, 3]
    assert decimals_of("usd") is None
    assert decimals_of("XYZ") is None
    assert decimals_of("") is None


def test_parse_amount_values():
    assert parse_amount("12.34", 2) == 1234
    assert parse_amount("12.5", 2) == 1250
    assert parse_amount("12", 2) == 1200
    assert parse_amount("0.05", 2) == 5
    assert parse_amount("0.29", 2) == 29
    assert parse_amount("4.35", 2) == 435
    assert parse_amount("+7", 0) == 7
    assert parse_amount("-1,234.5", 3) == -1234500
    assert parse_amount("1,234,567.89", 2) == 123456789
    assert parse_amount("0.5", 3) == 500
    assert parse_amount("-0.00", 2) == 0
    assert parse_amount("-0", 0) == 0
    assert parse_amount("999,999,999.999", 3) == 999999999999
    assert parse_amount("123456789", 0) == 123456789


def test_parse_amount_malformed():
    for text in ["", "-", "+", "--5", "+-5", " 5", "5 ", "1 000", "1e3", "1.2.3", ".5", "5.", "-.5",
                 "1.000,5", "abc", "12.3a", "1_000", "$5", "1,2.3.4"]:
        assert amount_error(text, 2) == ("malformed", None), text


def test_parse_amount_grouping():
    for text in ["1,23", ",123", "123,", "1,,234", "1234,567", "12,3456", "1,234,56", "-1,23.00"]:
        assert amount_error(text, 2) == ("grouping", None), text
    assert parse_amount("1,234", 2) == 123400
    assert parse_amount("12,345,678", 0) == 12345678
    assert parse_amount("-123,456.7", 2) == -12345670


def test_parse_amount_leading_zero_and_size():
    for text in ["007", "00.50", "0,123", "-01", "+00"]:
        assert amount_error(text, 2) == ("leading_zero", None), text
    assert parse_amount("0.50", 2) == 50
    assert amount_error("1234567890", 2) == ("too_large", None)
    assert amount_error("1,234,567,890", 3) == ("too_large", None)
    assert parse_amount("123,456,789", 2) == 12345678900


def test_parse_amount_decimals_depend_on_the_currency():
    assert amount_error("5.0", 0) == ("too_many_decimals", 0)
    assert amount_error("1.234", 2) == ("too_many_decimals", 2)
    assert amount_error("1.2345", 3) == ("too_many_decimals", 3)
    assert parse_amount("1.234", 3) == 1234
    assert amount_error("5.", 0) == ("malformed", None)


def test_parse_amount_checks_in_order():
    assert amount_error("1,23.456", 2) == ("grouping", None)
    assert amount_error("007.123", 2) == ("leading_zero", None)
    assert amount_error("0,123.5", 0) == ("leading_zero", None)
    assert amount_error("1234567890.123", 2) == ("too_many_decimals", 2)
    assert amount_error("1,23x", 2) == ("malformed", None)


def test_format_amount():
    assert format_amount(123456, 2) == "1,234.56"
    assert format_amount(-5, 2) == "-0.05"
    assert format_amount(0, 2) == "0.00"
    assert format_amount(100000000, 2) == "1,000,000.00"
    assert format_amount(-1234567, 0) == "-1,234,567"
    assert format_amount(999, 0) == "999"
    assert format_amount(1000, 0) == "1,000"
    assert format_amount(-1234, 3) == "-1.234"
    assert format_amount(1, 3) == "0.001"
    assert format_amount(-100000, 3) == "-100.000"
    assert format_amount(12345678901, 2) == "123,456,789.01"
    assert format_amount(0, 0) == "0"


def test_parse_rate():
    assert parse_rate("1") == 1000000
    assert parse_rate("1.0843") == 1084300
    assert parse_rate("0.006142") == 6142
    assert parse_rate("162.84") == 162840000
    assert parse_rate("0012.5") == 12500000
    assert parse_rate("9999.999999") == 9999999999
    assert parse_rate("0.000001") == 1
    for text in ["", "1.", ".5", "-1", "+1.5", "1,5", "10000", "1.0000001", "0", "0.000000", " 1", "1.5 ",
                 "1e3", "1.2.3", "abc"]:
        assert parse_rate(text) is None, text


def test_convert_rounds_half_to_even():
    assert convert(minor=1007, from_decimals=2, to_decimals=2, rate=500000) == 504
    assert convert(minor=1005, from_decimals=2, to_decimals=2, rate=500000) == 502
    assert convert(minor=-1007, from_decimals=2, to_decimals=2, rate=500000) == -504
    assert convert(minor=-1005, from_decimals=2, to_decimals=2, rate=500000) == -502
    assert convert(minor=7, from_decimals=2, to_decimals=2, rate=1500000) == 10
    assert convert(minor=29, from_decimals=2, to_decimals=2, rate=1500000) == 44
    assert convert(minor=-29, from_decimals=2, to_decimals=2, rate=1500000) == -44
    assert convert(minor=1, from_decimals=2, to_decimals=2, rate=500000) == 0
    assert convert(minor=3, from_decimals=2, to_decimals=2, rate=500000) == 2
    assert convert(minor=-1, from_decimals=2, to_decimals=2, rate=500000) == 0
    assert convert(minor=-3, from_decimals=2, to_decimals=2, rate=500000) == -2


def test_convert_between_decimals():
    assert convert(minor=4500, from_decimals=0, to_decimals=2, rate=6142) == 2764
    assert convert(minor=1234, from_decimals=3, to_decimals=2, rate=2981234) == 368
    assert convert(minor=1234, from_decimals=2, to_decimals=0, rate=162840000) == 2009
    assert convert(minor=1005, from_decimals=3, to_decimals=2, rate=500000) == 50
    assert convert(minor=15, from_decimals=3, to_decimals=2, rate=1000000) == 2
    assert convert(minor=1, from_decimals=2, to_decimals=3, rate=1500000) == 15
    assert convert(minor=3, from_decimals=2, to_decimals=3, rate=50000) == 2
    assert convert(minor=250, from_decimals=2, to_decimals=0, rate=1000000) == 2
    assert convert(minor=350, from_decimals=2, to_decimals=0, rate=1000000) == 4
    assert convert(minor=-250, from_decimals=2, to_decimals=0, rate=1000000) == -2
    assert convert(minor=123456789, from_decimals=0, to_decimals=2, rate=6142) == 75827160
    assert convert(minor=1234567812, from_decimals=2, to_decimals=2, rate=921053) == 1137102387


# --- split_amount ------------------------------------------------------------------------


def test_split_amount_examples():
    assert split_amount(100, [("cy", 1), ("ann", 1), ("ben", 1)]) == [("cy", 33), ("ann", 34), ("ben", 33)]
    assert split_amount(-100, [("cy", 1), ("ann", 1), ("ben", 1)]) == [("cy", -33), ("ann", -34), ("ben", -33)]
    assert split_amount(7, [("ann", 2), ("ben", 1), ("cy", 1)]) == [("ann", 3), ("ben", 2), ("cy", 2)]
    assert split_amount(-7, [("ann", 2), ("ben", 1), ("cy", 1)]) == [("ann", -3), ("ben", -2), ("cy", -2)]
    assert split_amount(10, [("a", 1), ("b", 2), ("c", 2)]) == [("a", 2), ("b", 4), ("c", 4)]
    assert split_amount(0, [("a", 1), ("b", 2)]) == [("a", 0), ("b", 0)]
    assert split_amount(5, [("solo", 3)]) == [("solo", 5)]


def test_split_amount_remainders_and_ties():
    assert split_amount(1, [("a", 1), ("b", 1), ("c", 1)]) == [("a", 1), ("b", 0), ("c", 0)]
    assert split_amount(1, [("c", 1), ("b", 1), ("a", 1)]) == [("c", 0), ("b", 0), ("a", 1)]
    assert split_amount(2, [("zoe", 1), ("max", 1), ("ida", 1)]) == [("zoe", 0), ("max", 1), ("ida", 1)]
    assert split_amount(-1, [("b", 1), ("a", 1)]) == [("b", 0), ("a", -1)]
    assert split_amount(5, [("a", 1), ("b", 1), ("c", 1), ("d", 3)]) == [("a", 1), ("b", 1), ("c", 1), ("d", 2)]
    assert split_amount(4, [("d", 1), ("c", 1), ("b", 1), ("a", 3)]) == [("d", 0), ("c", 1), ("b", 1), ("a", 2)]
    assert split_amount(11, [("a", 3), ("b", 3), ("c", 3), ("d", 1)]) == [("a", 4), ("b", 3), ("c", 3), ("d", 1)]
    assert split_amount(-11, [("c", 3), ("b", 3), ("a", 3), ("d", 1)]) == [("c", -3), ("b", -3), ("a", -4), ("d", -1)]
    assert split_amount(2, [("bo", 2), ("cy", 1), ("al", 1)]) == [("bo", 1), ("cy", 0), ("al", 1)]
    assert split_amount(3, [("bo", 2), ("cy", 1), ("al", 1)]) == [("bo", 1), ("cy", 1), ("al", 1)]


def test_shares_of_an_amount_add_up_to_it():
    rng = random.Random(41)
    pool = ["ann", "ben", "cy", "dee", "eli", "fay", "gus", "hal"]
    cases = [(0, [("ann", 1)]), (1, [("ben", 1), ("ann", 1)]), (-1, [("cy", 5), ("ben", 5)]),
             (999999, [(n, 1000) for n in pool])]
    for _ in range(300):
        names = rng.sample(pool, rng.randrange(1, 9))
        cases.append((rng.randrange(-1000000, 1000001), [(n, rng.randrange(1, 1001)) for n in names]))
    for amount, weights in cases:
        shares = split_amount(amount, weights)
        assert [n for n, _ in shares] == [n for n, _ in weights]
        assert sum(s for _, s in shares) == amount
        total = sum(w for _, w in weights)
        for (_, share), (_, weight) in zip(shares, weights):
            low = abs(amount) * weight // total
            assert low <= abs(share) <= low + 1
            assert share == 0 or (share < 0) == (amount < 0)
        assert split_amount(-amount, weights) == [(n, -s) for n, s in shares]


# --- parse_ledger ------------------------------------------------------------------------


def test_the_example_ledger():
    ledger = parse_ledger(SAMPLE, SAMPLE_RATES, "EUR")
    assert ledger == Ledger(
        members=["alice", "bob", "carol", "dave"],
        settlement="EUR",
        expenses=[
            Expense(line=4, date="2026-03-01", payer="alice", amount=12000, currency="EUR", converted=12000,
                    shares=[("alice", 3000), ("bob", 3000), ("carol", 3000), ("dave", 3000)],
                    description="Dinner at Ramiro"),
            Expense(line=5, date="2026-03-02", payer="bob", amount=4500, currency="JPY", converted=2764,
                    shares=[("alice", 1843), ("bob", 921)], description="Taxi"),
            Expense(line=6, date="2026-03-03", payer="carol", amount=30000, currency="KWD", converted=8944,
                    shares=[("alice", 2981), ("bob", 2981), ("carol", 2982)],
                    description="Hotel deposit for the first night"),
            Expense(line=7, date="2026-03-04", payer="dave", amount=5000, currency="USD", converted=4605,
                    shares=[("alice", 1842), ("dave", 2763)], description="Tickets | museum"),
            Expense(line=8, date="2026-03-05", payer="alice", amount=-2000, currency="EUR", converted=-2000,
                    shares=[("alice", -1000), ("bob", -1000)], description="Refund"),
        ],
    )
    assert balances(ledger) == [("alice", 1334), ("bob", -3138), ("carol", 2962), ("dave", -1158)]


def test_skipped_lines_count_and_fields_are_trimmed():
    text = "\r\n  # comment\r\n\t\r\n  members   ann\tben  \r\n# 2026-01-01 | ann | x | y | z\r\n" \
           "\t2026-01-02|ben|  1,000.10   GBP |equal|  Pizza  \r\n\r\n2026-01-02 | ann | 3 CHF | equal ben | \r\n"
    assert parse_ledger(text, EUR_RATES, "EUR") == Ledger(
        members=["ann", "ben"],
        settlement="EUR",
        expenses=[
            Expense(line=6, date="2026-01-02", payer="ben", amount=100010, currency="GBP", converted=117296,
                    shares=[("ann", 58648), ("ben", 58648)], description="Pizza"),
            Expense(line=8, date="2026-01-02", payer="ann", amount=300, currency="CHF", converted=314,
                    shares=[("ben", 314)], description=""),
        ],
    )


def test_equal_shares_follow_the_listed_order():
    text = "members zed amy bo\n" \
           "2026-02-01 | amy | 0.01 EUR | equal | Bare\n" \
           "2026-02-01 | amy | 0.02 EUR | equal bo zed | Listed\n" \
           "2026-02-02 | bo | 1.00 EUR | equal bo amy zed | Three\n"
    got = expenses(text)
    assert [e.shares for e in got] == [
        [("zed", 0), ("amy", 1), ("bo", 0)],
        [("bo", 1), ("zed", 1)],
        [("bo", 33), ("amy", 34), ("zed", 33)],
    ]


def test_weights():
    text = "members ann ben cy\n" \
           "2026-02-01 | ann | 7.00 EUR | weights ann:2 ben:1 cy:1 | A\n" \
           "2026-02-01 | ann | 0.07 EUR | weights ann:2 ben:1 cy:1 | B\n" \
           "2026-02-01 | ann | 10.00 EUR | weights cy:007 ann:999999 | C\n"
    got = expenses(text)
    assert [e.shares for e in got] == [
        [("ann", 350), ("ben", 175), ("cy", 175)],
        [("ann", 3), ("ben", 2), ("cy", 2)],
        [("cy", 0), ("ann", 1000)],
    ]


def test_percentages():
    text = "members ann ben cy\n" \
           "2026-02-01 | ann | 10.00 EUR | percent ann:33.33 ben:33.33 cy:33.34 | A\n" \
           "2026-02-01 | ann | 0.10 EUR | percent ann:33.33 ben:33.33 cy:33.34 | B\n" \
           "2026-02-01 | ann | 1.00 EUR | percent ben:100 | C\n" \
           "2026-02-01 | ann | 1.00 EUR | percent ben:0.5 ann:99.5 | D\n" \
           "2026-02-01 | ann | 10.01 EUR | percent ann:12.3 ben:45.6 cy:42.1 | E\n"
    got = expenses(text)
    assert [e.shares for e in got] == [
        [("ann", 333), ("ben", 333), ("cy", 334)],
        [("ann", 3), ("ben", 3), ("cy", 4)],
        [("ben", 100)],
        [("ben", 0), ("ann", 100)],
        [("ann", 123), ("ben", 457), ("cy", 421)],
    ]


def test_exact_shares_split_the_converted_amount():
    text = "members ann ben cy\n" \
           "2026-02-01 | ann | 50.00 EUR | exact ben:20.01 cy:29.99 | Same currency\n" \
           "2026-02-01 | ann | 50.00 USD | exact ann:20.00 ben:30.00 | Other currency\n" \
           "2026-02-01 | cy | 1,000 JPY | exact ann:1 ben:999 | Yen\n" \
           "2026-02-02 | ben | -12.00 GBP | exact ann:-2.50 cy:-9.5 | Refund\n"
    got = expenses(text)
    assert [(e.converted, e.shares) for e in got] == [
        (5000, [("ben", 2001), ("cy", 2999)]),
        (4605, [("ann", 1842), ("ben", 2763)]),
        (614, [("ann", 1), ("ben", 613)]),
        (-1407, [("ann", -293), ("cy", -1114)]),
    ]


def test_refunds_are_negative_expenses():
    text = "members ann ben cy\n" \
           "2026-02-01 | ann | -1.00 EUR | equal | Refund\n" \
           "2026-02-01 | ben | -10.07 USD | weights ann:1 ben:1 | Refund\n"
    rates = {"USD": "0.5"}
    got = expenses(text, rates)
    assert [(e.amount, e.converted, e.shares) for e in got] == [
        (-100, -100, [("ann", -34), ("ben", -33), ("cy", -33)]),
        (-1007, -504, [("ann", -252), ("ben", -252)]),
    ]
    assert balances(parse_ledger(text, rates, "EUR")) == [("ann", 186), ("ben", -219), ("cy", 33)]


def test_each_expense_is_converted_on_its_own():
    text = "members ann ben\n" \
           "2026-01-10 | ann | 10.05 USD | equal | Bus\n" \
           "2026-01-11 | ann | 10.05 USD | equal | Bus back\n" \
           "2026-01-12 | ben | 10.07 USD | equal | Tram\n"
    got = expenses(text, {"USD": "0.5"})
    assert [e.converted for e in got] == [502, 502, 504]
    lines = report(text, {"USD": "0.5"}, "EUR").split("\n")
    assert lines[4] == "Total                                            15.08"


def test_the_settlement_currency_is_never_converted():
    text = "members ann ben\n2026-01-10 | ann | 10.00 EUR | equal | Lunch\n2026-01-10 | ann | 10.00 USD | equal | Cab\n"
    got = expenses(text, {"EUR": "2", "USD": "0.5"})
    assert [e.converted for e in got] == [1000, 500]
    got = expenses(text, {"USD": "2", "EUR": "0.5"}, "USD")
    assert [e.converted for e in got] == [500, 1000]


def test_settling_in_yen_and_in_dinars():
    text = "members ann ben\n" \
           "2026-01-10 | ann | 12.34 EUR | equal | A\n" \
           "2026-01-10 | ann | 2.50 EUR | equal | B\n" \
           "2026-01-10 | ann | 3.50 EUR | equal | C\n" \
           "2026-01-10 | ann | 1.001 KWD | equal | D\n"
    got = expenses(text, {"EUR": "162.84", "KWD": "489.5"}, "JPY")
    assert [e.converted for e in got] == [2009, 407, 570, 490]
    got = expenses(text, {"EUR": "0.33", "KWD": "1"}, "KWD")
    assert [e.converted for e in got] == [4072, 825, 1155, 1001]
    assert got[3].shares == [("ann", 501), ("ben", 500)]


def test_rate_lines_change_the_rate_from_there_on():
    text = "members ann ben\n" \
           "2026-01-01 | ann | 10.00 USD | equal | Before any rate line\n" \
           "rate USD 0.6\n" \
           "2026-01-02 | ann | 10.00 USD | equal | After the first\n" \
           "  rate   USD   0.7  \n" \
           "rate GBP 1.2\n" \
           "rate EUR 5\n" \
           "2026-01-03 | ann | 10.00 GBP | equal | Pounds\n" \
           "2026-01-03 | ann | 10.00 USD | equal | After the second\n" \
           "2026-01-04 | ann | 10.00 EUR | equal | Euros #2\n"
    got = expenses(text, {"USD": "0.5"})
    assert [(e.line, e.converted) for e in got] == [(2, 500), (4, 600), (8, 1200), (9, 700), (10, 1000)]
    assert got[-1].description == "Euros #2"
    late = "members ann\n2026-01-01 | ann | 1.00 GBP | equal | x\nrate GBP 1.2\n"
    assert ledger_error(late, {}) == (2, "no rate for GBP")


def test_rate_line_errors():
    base = "members ann\n2026-01-01 | ann | 1.00 EUR | equal | x\n"
    assert ledger_error(base + "rate USD\n") == (3, 'invalid rate line "rate USD"')
    assert ledger_error(base + "  rate USD 1 2 \n") == (3, 'invalid rate line "rate USD 1 2"')
    assert ledger_error(base + "rate\n") == (3, 'invalid rate line "rate"')
    assert ledger_error(base + "rate usd 1\n") == (3, 'unknown currency "usd"')
    assert ledger_error(base + "rate USD 1,5\n") == (3, 'invalid rate "1,5" for USD')
    assert ledger_error(base + "rate EUR 0\n") == (3, 'invalid rate "0" for EUR')
    assert ledger_error(base + "Rate USD 1\n") == (3, "expected 5 fields, found 1")
    assert ledger_error(base + "rate: USD 1\n") == (3, "expected 5 fields, found 1")
    assert ledger_error("rate USD 1\nmembers ann\n") == (1, "expected a members line")


# --- errors ------------------------------------------------------------------------------


def test_settlement_and_rate_errors_come_first():
    bad_line = "members ann\nnot an expense\n"
    assert ledger_error(bad_line, {}, "eur") == (0, 'unknown currency "eur"')
    assert ledger_error(bad_line, {"USD": "1", "ABC": "1"}) == (0, 'unknown currency "ABC"')
    assert ledger_error(bad_line, {"USD": "1", "GBP": "1,5"}) == (0, 'invalid rate "1,5" for GBP')
    assert ledger_error(bad_line, {"USD": "bad", "XYZ": "1"}) == (0, 'invalid rate "bad" for USD')
    assert ledger_error(bad_line, {"XYZ": "1", "USD": "bad"}) == (0, 'unknown currency "XYZ"')
    assert ledger_error(bad_line, {"EUR": "0"}) == (0, 'invalid rate "0" for EUR')
    assert ledger_error(bad_line, {"USD": "+1.5"}) == (0, 'invalid rate "+1.5" for USD')
    assert ledger_error(bad_line, {}) == (2, "expected 5 fields, found 1")


def test_members_line_errors():
    assert ledger_error("") == (0, "missing members line")
    assert ledger_error("# only\n\n   \n# comments\n") == (0, "missing members line")
    assert ledger_error("\n2026-01-01 | ann | 1 EUR | equal | x\n") == (2, "expected a members line")
    assert ledger_error("Members ann\n") == (1, "expected a members line")
    assert ledger_error("members: ann\n") == (1, "expected a members line")
    assert ledger_error("# trip\nmembers\n") == (2, "no members")
    assert ledger_error("members ann Bob\n") == (1, 'invalid name "Bob"')
    assert ledger_error("members ann 2pac\n") == (1, 'invalid name "2pac"')
    assert ledger_error("members ann al-ice\n") == (1, 'invalid name "al-ice"')
    assert ledger_error("members abcdefghijk\n") == (1, 'invalid name "abcdefghijk"')
    assert ledger_error("members ann ben ann Cy\n") == (1, 'duplicate member "ann"')
    assert parse_ledger("members abcdefghij r2d2\n", {}, "EUR").members == ["abcdefghij", "r2d2"]


def test_join_and_leave_change_the_current_members():
    text = (
        "members ann ben cy\n"
        "2026-01-01 | ann | 9.00 EUR | equal | a\n"
        "leave ben\n"
        "join dee\n"
        "2026-01-02 | cy | 10.00 EUR | equal | b\n"
        "join ben\n"
        "leave ann\n"
        "2026-01-03 | dee | 4.00 EUR | equal | c\n"
    )
    ledger = parse_ledger(text, {}, "EUR")
    assert ledger.members == ["ann", "ben", "cy", "dee"]
    assert [e.shares for e in ledger.expenses] == [
        [("ann", 300), ("ben", 300), ("cy", 300)],
        [("ann", 334), ("cy", 333), ("dee", 333)],
        [("ben", 134), ("cy", 133), ("dee", 133)],
    ]
    assert balances(ledger) == [("ann", 266), ("ben", -434), ("cy", 234), ("dee", -66)]
    assert report(text, {}, "EUR").split("\n")[7:17] == [
        "member            paid       share     balance",
        "ann               9.00        6.34       +2.66",
        "ben               0.00        4.34       -4.34",
        "cy               10.00        7.66       +2.34",
        "dee               4.00        4.66       -0.66",
        "",
        "Transfers in EUR",
        "ben pays ann 2.66",
        "ben pays cy 1.68",
        "dee pays cy 0.66",
    ]
    assert parse_ledger("members ann ben\nleave ann\n", {}, "EUR").members == ["ann", "ben"]


def test_membership_line_errors():
    assert ledger_error("members ann ben\njoin\n") == (2, 'invalid join line "join"')
    assert ledger_error("members ann ben\n  join  cy   dee \n") == (2, 'invalid join line "join  cy   dee"')
    assert ledger_error("members ann ben\nleave ann ben\n") == (2, 'invalid leave line "leave ann ben"')
    assert ledger_error("members ann ben\njoin ben x\n") == (2, 'invalid join line "join ben x"')
    assert ledger_error("members ann ben\njoin Cy\n") == (2, 'invalid name "Cy"')
    assert ledger_error("members ann ben\njoin ben\n") == (2, 'duplicate member "ben"')
    assert ledger_error("members ann ben\nleave cy\n") == (2, 'unknown member "cy"')
    assert ledger_error("members ann ben\nleave ben\n\nleave ben\n") == (4, 'member "ben" has left')
    assert ledger_error("members ann ben\nleave ben\njoin ben\njoin ben\n") == (4, 'duplicate member "ben"')
    assert ledger_error("members ann\nleave ann\n") == (2, "no members")
    assert ledger_error("members ann ben\nleave ben\nleave ann\n") == (3, "no members")
    assert ledger_error("members ann\nJoin ben\n") == (2, "expected 5 fields, found 1")
    assert ledger_error("join ann\nmembers ann\n") == (1, "expected a members line")


def test_members_who_left_cannot_pay_or_share():
    def err(line):
        return ledger_error("members ann ben cy\nleave ben\n" + line)

    assert err("2026-01-01 | ben | 1 EUR | equal | x") == (3, 'member "ben" has left')
    assert err("2026-01-01 | ben | 1EUR | equal | x") == (3, 'member "ben" has left')
    assert err("2026-01-01 | eve | 1 EUR | equal | x") == (3, 'unknown member "eve"')
    assert err("2026-01-01 | ann | 1 EUR | equal ann ben | x") == (3, 'member "ben" has left')
    assert err("2026-01-01 | ann | 1 EUR | equal ann ben ben | x") == (3, 'member "ben" has left')
    assert err("2026-01-01 | ann | 1 EUR | weights ann:1 ben:1 | x") == (3, 'member "ben" has left')
    assert err("2026-01-01 | ann | 1 EUR | exact ben:x | x") == (3, 'member "ben" has left')
    assert err("2026-01-01 | ann | 1 EUR | percent cy:50 eve:50 | x") == (3, 'unknown member "eve"')
    back = "members ann ben cy\nleave ben\njoin ben\n2026-01-01 | ben | 3.00 EUR | equal | x\n"
    assert expenses(back)[0].shares == [("ann", 100), ("ben", 100), ("cy", 100)]


def test_field_count_and_date_errors():
    assert line_error("2026-01-01 | ann | 1 EUR | equal") == (2, "expected 5 fields, found 4")
    assert line_error("2026-01-01, ann, 1 EUR") == (2, "expected 5 fields, found 1")
    for date in ["2026-02-29", "1900-02-29", "2026-04-31", "2026-13-01", "2026-00-10", "2026-01-00",
                 "0000-01-01", "2026-3-01", "2026/03/01", "20260301", "2026-03-1", "26-03-01", "2026-03-01x",
                 "2026-W09-1", "2026-03-01T00:00"]:
        assert line_error(f"{date} | ann | 1 EUR | equal | x") == (2, f'invalid date "{date}"'), date
    ok = "members ann\n2000-02-29 | ann | 1 EUR | equal | x\n2024-02-29 | ann | 1 EUR | equal | x\n" \
         "2024-02-29 | ann | 1 EUR | equal | x\n2024-12-31 | ann | 1 EUR | equal | x\n"
    assert [e.date for e in expenses(ok)] == ["2000-02-29", "2024-02-29", "2024-02-29", "2024-12-31"]
    backwards = ok + "\n2024-12-30 | ann | 1 EUR | equal | x\n"
    assert ledger_error(backwards) == (7, "date 2024-12-30 is before 2024-12-31")


def test_payer_and_amount_errors():
    def err(field, payer="ann", rates=None):
        return line_error(f"2026-01-01 | {payer} | {field} | equal | x", rates)

    assert err("1 EUR", payer="eve") == (2, 'unknown member "eve"')
    assert err("1 EUR", payer="Ann") == (2, 'unknown member "Ann"')
    assert err("120.00EUR") == (2, 'invalid amount field "120.00EUR"')
    assert err("120.00  EUR  extra") == (2, 'invalid amount field "120.00  EUR  extra"')
    assert err("EUR") == (2, 'invalid amount field "EUR"')
    assert err("1.00 usd") == (2, 'unknown currency "usd"')
    assert err("EUR 1.00") == (2, 'unknown currency "1.00"')
    assert err("1,23.00 EUR") == (2, 'invalid amount "1,23.00": misplaced thousands separator')
    assert err("1.00.0 EUR") == (2, 'invalid amount "1.00.0": not a number')
    assert err("01.00 EUR") == (2, 'invalid amount "01.00": leading zero')
    assert err("1.001 EUR") == (2, 'invalid amount "1.001": at most 2 decimals')
    assert err("1.0 JPY") == (2, 'invalid amount "1.0": at most 0 decimals')
    assert err("1.0001 KWD") == (2, 'invalid amount "1.0001": at most 3 decimals')
    assert err("1000000000 JPY") == (2, 'invalid amount "1000000000": more than 9 digits before the decimal point')
    assert err("0.00 EUR") == (2, "amount must not be zero")
    assert err("-0 JPY") == (2, "amount must not be zero")
    assert err("1.00 GBP", rates={"USD": "1"}) == (2, "no rate for GBP")


def test_sharing_errors():
    def err(sharing, amount="10.00 EUR"):
        return line_error(f"2026-01-01 | ann | {amount} | {sharing} | x")

    assert err("even") == (2, 'unknown split mode "even"')
    assert err("") == (2, 'unknown split mode ""')
    assert err("Equal") == (2, 'unknown split mode "Equal"')
    assert err("ann:1") == (2, 'unknown split mode "ann:1"')
    assert err("weights") == (2, "no participants")
    assert err("exact") == (2, "no participants")
    assert err("equal ann eve") == (2, 'unknown member "eve"')
    assert err("equal ann ben ann") == (2, 'duplicate participant "ann"')
    assert err("equal ann:1") == (2, 'unknown member "ann:1"')
    assert err("weights ann:1 ben") == (2, 'invalid share "ben"')
    assert err("weights ann:1 eve:0") == (2, 'unknown member "eve"')
    assert err("weights ann:1 ann:0") == (2, 'duplicate participant "ann"')
    assert err("weights :1") == (2, 'unknown member ""')
    for item in ["ann:0", "ann:", "ann:+2", "ann:-1", "ann:1.5", "ann:1234567", "ann:1:2", "ann:x"]:
        assert err(f"weights {item} ben:1") == (2, f'invalid share "{item}"'), item


def test_percent_and_exact_errors():
    def err(sharing, amount="10.00 EUR"):
        return line_error(f"2026-01-01 | ann | {amount} | {sharing} | x")

    for item in ["ann:0", "ann:0.00", "ann:100.01", "ann:33.333", "ann:1000", "ann:+50", "ann:.5", "ann:5.",
                 "ann:-5"]:
        assert err(f"percent {item} ben:50") == (2, f'invalid share "{item}"'), item
    assert err("percent ann:33.33 ben:33.33 cy:33.33") == (2, "percentages add up to 99.99, not 100")
    assert err("percent ann:50 ben:50.01") == (2, "percentages add up to 100.01, not 100")
    assert err("percent ann:100 ben:100 cy:100") == (2, "percentages add up to 300.00, not 100")
    assert err("percent ann:50 ben:x cy:50") == (2, 'invalid share "ben:x"')
    assert err("exact ann:4.99 ben:5.00") == (2, "exact shares add up to 9.99 EUR, not 10.00 EUR")
    assert err("exact ann:1,000.00", amount="1000 JPY") == (2, 'invalid share "ann:1,000.00"')
    assert err("exact ann:1,234", amount="1,234.56 USD") == (2, "exact shares add up to 1,234.00 USD, not 1,234.56 USD")
    assert err("exact ann:-2.50 ben:-7.48", amount="-9.99 GBP") == (2, "exact shares add up to -9.98 GBP, not -9.99 GBP")
    assert err("exact ann:12.50 ben:-2.50") == (2, 'invalid share "ben:-2.50"')
    assert err("exact ann:-1 ben:11", amount="-10 JPY") == (2, 'invalid share "ben:11"')
    assert err("exact ann:0 ben:10.00") == (2, 'invalid share "ann:0"')
    assert err("exact ann:5.001 ben:5") == (2, 'invalid share "ann:5.001"')


def test_checks_run_in_order():
    assert line_error("2026-02-30 | eve | 1.001 usd | even | x") == (2, 'invalid date "2026-02-30"')
    assert line_error("2026-02-03 | eve | 1.001 usd | even | x") == (2, 'unknown member "eve"')
    assert line_error("2026-02-03 | ann | 1.001 usd | even | x") == (2, 'unknown currency "usd"')
    assert line_error("2026-02-03 | ann | 0.001 USD | even | x") == (2, 'invalid amount "0.001": at most 2 decimals')
    assert line_error("2026-02-03 | ann | 0.00 GBP | even | x", {}) == (2, "amount must not be zero")
    assert line_error("2026-02-03 | ann | 1.00 GBP | even | x", {}) == (2, "no rate for GBP")
    assert line_error("2026-02-03 | ann | 1.00 GBP | even | x") == (2, 'unknown split mode "even"')
    text = "members ann\n2026-01-05 | ann | 1 EUR | equal | ok\n2026-01-04 | eve | 1 EUR | equal | x\n" \
           "2026-01-01 | ann | x | y\n"
    assert ledger_error(text) == (3, "date 2026-01-04 is before 2026-01-05")


# --- balances and settle -----------------------------------------------------------------


def test_balances_list_every_member():
    text = "members zoe ann max\n2026-01-01 | ann | 9.00 EUR | equal ann max | Lunch\n"
    assert balances(parse_ledger(text, {}, "EUR")) == [("zoe", 0), ("ann", 450), ("max", -450)]
    assert balances(parse_ledger("members ann ben\n", {}, "EUR")) == [("ann", 0), ("ben", 0)]


def test_settle_the_example():
    assert settle([("alice", 1334), ("bob", -3138), ("carol", 2962), ("dave", -1158)]) == [
        Transfer(debtor="bob", creditor="carol", amount=2962),
        Transfer(debtor="dave", creditor="alice", amount=1158),
        Transfer(debtor="bob", creditor="alice", amount=176),
    ]


def test_settle_picks_the_largest_again_after_every_transfer():
    assert settle([("a", -100), ("b", -55), ("x", 60), ("y", 50), ("z", 45)]) == [
        Transfer(debtor="a", creditor="x", amount=60),
        Transfer(debtor="b", creditor="y", amount=50),
        Transfer(debtor="a", creditor="z", amount=40),
        Transfer(debtor="b", creditor="z", amount=5),
    ]


def test_settle_breaks_ties_by_name():
    assert settle([("zoe", -500), ("adam", -500), ("mia", 1000)]) == [
        Transfer(debtor="adam", creditor="mia", amount=500),
        Transfer(debtor="zoe", creditor="mia", amount=500),
    ]
    assert settle([("zoe", 300), ("bob", -600), ("adam", 300)]) == [
        Transfer(debtor="bob", creditor="adam", amount=300),
        Transfer(debtor="bob", creditor="zoe", amount=300),
    ]
    assert settle([("b", -7), ("a", 0), ("c", 7)]) == [Transfer(debtor="b", creditor="c", amount=7)]
    assert settle([("a", 0), ("b", 0)]) == []
    assert settle([]) == []


def test_settle_prefers_an_exact_match():
    assert settle([("ann", -50), ("ben", -20), ("cy", 60), ("dee", 20), ("eli", -10)]) == [
        Transfer(debtor="ben", creditor="dee", amount=20),
        Transfer(debtor="ann", creditor="cy", amount=50),
        Transfer(debtor="eli", creditor="cy", amount=10),
    ]
    assert settle([("ann", 10), ("ben", -10), ("cy", -30), ("dee", 30)]) == [
        Transfer(debtor="cy", creditor="dee", amount=30),
        Transfer(debtor="ben", creditor="ann", amount=10),
    ]
    assert settle([("zed", -10), ("max", 10), ("bob", -10), ("kim", 10), ("amy", -15), ("lou", 15)]) == [
        Transfer(debtor="amy", creditor="lou", amount=15),
        Transfer(debtor="bob", creditor="kim", amount=10),
        Transfer(debtor="zed", creditor="max", amount=10),
    ]
    assert settle([("ann", -70), ("ben", -30), ("cy", 50), ("dee", 30), ("eli", 20)]) == [
        Transfer(debtor="ben", creditor="dee", amount=30),
        Transfer(debtor="ann", creditor="cy", amount=50),
        Transfer(debtor="ann", creditor="eli", amount=20),
    ]


def test_settle_looks_for_a_match_before_every_transfer():
    assert settle([("ann", 10), ("ben", -20), ("cy", 10), ("dee", -20), ("eli", 10), ("fay", 10)]) == [
        Transfer(debtor="ben", creditor="ann", amount=10),
        Transfer(debtor="ben", creditor="cy", amount=10),
        Transfer(debtor="dee", creditor="eli", amount=10),
        Transfer(debtor="dee", creditor="fay", amount=10),
    ]


def test_settling_zeroes_every_balance():
    rng = random.Random(43)
    names = ["ann", "ben", "cy", "dee", "eli", "fay", "gus", "hal"]
    for _ in range(300):
        people = rng.sample(names, rng.randrange(1, 9))
        values = [rng.choice([0, rng.randrange(-5000, 5001), rng.randrange(-3, 4) * 100]) for _ in people[1:]]
        values.insert(0, -sum(values))
        given = list(zip(people, values))
        transfers = settle(given)
        left = dict(given)
        for t in transfers:
            assert t.amount > 0
            assert left[t.debtor] < 0 < left[t.creditor]
            left[t.debtor] += t.amount
            left[t.creditor] -= t.amount
        assert all(v == 0 for v in left.values())
        assert len(transfers) <= max(0, sum(1 for v in values if v != 0) - 1)


def random_ledger(rng):
    """A valid random ledger, its rates and its settlement currency."""
    codes = ["USD", "EUR", "GBP", "CHF", "JPY", "KWD"]
    decimals = {"USD": 2, "EUR": 2, "GBP": 2, "CHF": 2, "JPY": 0, "KWD": 3}
    pool = ["ann", "ben", "cy", "dee", "eli", "fay", "gus"]
    members = rng.sample(pool, rng.randrange(1, 8))
    settlement = rng.choice(codes)
    rates = {}
    for code in codes:
        if code != settlement and rng.randrange(4) > 0:
            rates[code] = f"{rng.randrange(0, 20)}.{rng.randrange(1, 1000000):06d}"
    lines = ["# random", "members " + " ".join(members)]
    everyone = list(members)
    usable = [settlement] + list(rates)
    for day in range(1, rng.randrange(1, 15)):
        if rng.randrange(4) == 0:
            spare = [p for p in pool if p not in members]
            if len(members) > 1 and (not spare or rng.randrange(2) == 0):
                gone = rng.choice(members)
                lines.append(f"leave {gone}")
                members = [m for m in members if m != gone]
            else:
                new = rng.choice(spare)
                lines.append(f"join {new}")
                if new not in everyone:
                    everyone.append(new)
                members = [m for m in everyone if m in members or m == new]
        if rng.randrange(4) == 0:
            new = rng.choice(codes)
            lines.append(f"rate {new} {rng.randrange(0, 20)}.{rng.randrange(1, 1000000):06d}")
            usable.append(new)
        code = rng.choice(usable)
        d = decimals[code]
        size = rng.choice([1, 9, 100, 1000, 10000])
        amount = rng.randrange(1, size * 10**d + 1) * rng.choice([1, 1, 1, -1])
        payer = rng.choice(members)
        people = rng.sample(members, rng.randrange(1, len(members) + 1))
        mode = rng.choice(["equal", "bare", "weights", "percent", "exact"])
        if mode == "bare":
            sharing = "equal"
        elif mode == "equal":
            sharing = "equal " + " ".join(people)
        elif mode == "weights":
            sharing = "weights " + " ".join(f"{p}:{rng.randrange(1, 1000)}" for p in people)
        elif mode == "percent":
            cuts = sorted(rng.sample(range(1, 10000), len(people) - 1))
            points = [b - a for a, b in zip([0] + cuts, cuts + [10000])]
            sharing = "percent " + " ".join(f"{p}:{format_amount(x, 2).rstrip('0').rstrip('.')}"
                                           for p, x in zip(people, points))
        else:
            people = people[: min(len(people), abs(amount))]
            cuts = sorted(rng.sample(range(1, abs(amount)), len(people) - 1))
            parts = [b - a for a, b in zip([0] + cuts, cuts + [abs(amount)])]
            sign = -1 if amount < 0 else 1
            sharing = "exact " + " ".join(f"{p}:{format_amount(sign * x, d)}" for p, x in zip(people, parts))
        lines.append(f"2026-01-{day:02d} | {payer} | {format_amount(amount, d)} {code} | {sharing} | item {day}")
    return "\n".join(lines) + "\n", rates, settlement


def test_balances_always_add_up_to_zero():
    rng = random.Random(44)
    for _ in range(200):
        text, rates, settlement = random_ledger(rng)
        ledger = parse_ledger(text, rates, settlement)
        for e in ledger.expenses:
            assert sum(share for _, share in e.shares) == e.converted
        result = balances(ledger)
        assert [name for name, _ in result] == ledger.members
        assert sum(b for _, b in result) == 0
        left = dict(result)
        for t in settle(result):
            left[t.debtor] += t.amount
            left[t.creditor] -= t.amount
        assert all(v == 0 for v in left.values())


# --- report ------------------------------------------------------------------------------


def test_report_of_the_example():
    assert report(SAMPLE, SAMPLE_RATES, "EUR") == (
        "Expenses in EUR\n"
        "2026-03-01  alice             120.00 EUR        120.00  Dinner at Ramiro\n"
        "2026-03-02  bob                4,500 JPY         27.64  Taxi\n"
        "2026-03-03  carol             30.000 KWD         89.44  Hotel deposit for the...\n"
        "2026-03-04  dave               50.00 USD         46.05  Tickets | museum\n"
        "2026-03-05  alice             -20.00 EUR        -20.00  Refund\n"
        "Total                                           263.13\n"
        "\n"
        "Balances in EUR\n"
        "member            paid       share     balance\n"
        "alice           100.00       86.66      +13.34\n"
        "bob              27.64       59.02      -31.38\n"
        "carol            89.44       59.82      +29.62\n"
        "dave             46.05       57.63      -11.58\n"
        "\n"
        "Transfers in EUR\n"
        "bob pays carol 29.62\n"
        "dave pays alice 11.58\n"
        "bob pays alice 1.76\n"
    )


def test_report_in_yen():
    text = "members kenji amy li\n" \
           "2026-07-01 | amy | 3,000 JPY | equal |\n" \
           "2026-07-01 | kenji | 25.00 USD | weights amy:1 kenji:1 li:2 | Exactly twenty-four char\n" \
           "2026-07-02 | li | 12.345 KWD | exact amy:2.345 li:10 | Twenty-five characters ok\n" \
           "2026-07-03 | amy | -500 JPY | equal li amy | Déjeuner à la brasserie du port\n"
    rates = {"USD": "150.25", "KWD": "489.123456"}
    assert report(text, rates, "JPY") == (
        "Expenses in JPY\n"
        "2026-07-01  amy                3,000 JPY         3,000\n"
        "2026-07-01  kenji              25.00 USD         3,756  Exactly twenty-four char\n"
        "2026-07-02  li                12.345 KWD         6,038  Twenty-five character...\n"
        "2026-07-03  amy                 -500 JPY          -500  Déjeuner à la brasser...\n"
        "Total                                           12,294\n"
        "\n"
        "Balances in JPY\n"
        "member            paid       share     balance\n"
        "kenji            3,756       1,939      +1,817\n"
        "amy              2,500       2,836        -336\n"
        "li               6,038       7,519      -1,481\n"
        "\n"
        "Transfers in JPY\n"
        "li pays kenji 1,481\n"
        "amy pays kenji 336\n"
    )


def test_report_with_nothing_to_settle():
    text = "members omar sara\n" \
           "2026-08-01 | omar | 12.50 USD | equal | Museum\n" \
           "2026-08-01 | sara | 12.50 USD | equal | Museum again\n"
    assert report(text, {"USD": "0.307"}, "KWD") == (
        "Expenses in KWD\n"
        "2026-08-01  omar               12.50 USD         3.838  Museum\n"
        "2026-08-01  sara               12.50 USD         3.838  Museum again\n"
        "Total                                            7.676\n"
        "\n"
        "Balances in KWD\n"
        "member            paid       share     balance\n"
        "omar             3.838       3.838       0.000\n"
        "sara             3.838       3.838       0.000\n"
        "\n"
        "Transfers in KWD\n"
        "nothing to settle\n"
    )


def test_report_padding_never_cuts():
    text = "members ann ben\n2026-01-01 | ann | -12,345,678.12 USD | equal | Big refund\n"
    assert report(text, EUR_RATES, "EUR") == (
        "Expenses in EUR\n"
        "2026-01-01  ann         -12,345,678.12 USD  -11,371,023.87  Big refund\n"
        "Total                                     -11,371,023.87\n"
        "\n"
        "Balances in EUR\n"
        "member            paid       share     balance\n"
        "ann       -11,371,023.87-5,685,511.94-5,685,511.93\n"
        "ben               0.00-5,685,511.93+5,685,511.93\n"
        "\n"
        "Transfers in EUR\n"
        "ann pays ben 5,685,511.93\n"
    )


def test_report_errors_match_parse_ledger():
    assert report_error("members ann\n2026-01-01 | ann | 1.00 EUR | equal\n") == (2, "expected 5 fields, found 4")
    assert report_error("", {}, "XXX") == (0, 'unknown currency "XXX"')
    assert report_error("members ann\n\n2026-01-01 | ann | 1.00 GBP | equal | x\n", {}) == (3, "no rate for GBP")
