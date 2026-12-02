import random
import textwrap

from balancing import Draft, complete
from errors import JournalError, Problem, explain
from journal import Journal, Posting, Transaction
from ledger import balances, rollup
from main import run
from money import Money, format_amount, parse_amount
from parser import parse_journal
from report import balance_report, register_report


def block(text):
    return textwrap.dedent(text).strip("\n")


def usd(cents):
    return Money(cents=cents, currency="USD")


def eur(cents):
    return Money(cents=cents, currency="EUR")


def draft(account, amount):
    return Draft(account=account, amount=amount)


def posting(account, amount):
    return Posting(account=account, amount=amount)


def failure(line, kind, text=None, cents=None, currency=None):
    return (line, kind, text, cents, currency)


def problem(kind, text=None, cents=None, currency=None):
    return (kind, text, cents, currency)


def parse_error(text):
    try:
        value = parse_journal(text)
    except JournalError as e:
        p = e.problem
        return (e.line, p.kind, p.text, p.cents, p.currency)
    raise AssertionError(f"parse_journal({text!r}) returned {value!r} instead of raising")


def complete_error(drafts):
    try:
        value = complete(drafts)
    except Problem as p:
        return (p.kind, p.text, p.cents, p.currency)
    raise AssertionError(f"complete({drafts!r}) returned {value!r} instead of raising")


def run_error(args, text):
    try:
        value = run(args, text)
    except ValueError as e:
        return str(e)
    raise AssertionError(f"run({args!r}, ...) returned {value!r} instead of raising")


def sample():
    return block("""
        ; Household books
        account Assets:Bank:Checking
        account Assets:Bank:Savings
        account Assets:Cash
        account Equity:Opening
        account Expenses:Food
        account Expenses:Travel:Airfare
        account Income:Salary
        account Liabilities:Card
        currency EUR

        2026-01-01 Opening balances
            Assets:Bank:Checking   2500.00
            Assets:Cash             120.00
            Assets:Cash              80.00 USD
            Equity:Opening        -2620.00
            Equity:Opening          -80.00 USD

        2026-01-05 Market
            Expenses:Food            42.50
            Assets:Cash

        2026-01-20 Flight to Boston and back
            Expenses:Travel:Airfare 310.00 USD
            Liabilities:Card

        2026-01-22 Lunch in Boston
            ; paid in cash
            Expenses:Food            18.40 USD
            Assets:Cash

        2026-01-31 Salary
            Assets:Bank:Checking   3000.00
            Income:Salary
    """)


def sample_journal():
    return parse_journal(sample())


def zero_sums():
    return parse_journal(block("""
        account Assets:Bank
        account Assets:Cash
        account Equity:Opening
        currency GBP

        2026-04-01 Opening
            Assets:Bank      900.00
            Equity:Opening
        2026-04-02 Cash from the bank
            Assets:Cash       50.00 USD
            Assets:Bank      -50.00 USD
        2026-04-03 Pocket money
            Assets:Cash       10.00
            Assets:Bank      -10.00
        2026-04-04 Back to the bank
            Assets:Bank       10.00
            Assets:Cash      -10.00
    """))


def test_amounts_parse_and_format_as_before():
    assert parse_amount("12.50") == 1250
    assert parse_amount("-3") == -300
    assert parse_amount("0.7") == 70
    assert parse_amount("1000") == 100000
    for bad in ["+5", "1.", ".5", "1.234", "1,000", "", "-", "EUR", "1000000000000"]:
        assert parse_amount(bad) is None
    assert format_amount(-123456) == "-1,234.56"
    assert format_amount(5) == "0.05"
    assert format_amount(0) == "0.00"
    assert format_amount(100000000) == "1,000,000.00"


def test_a_journal_without_currency_lines_is_in_usd():
    text = block("""
        account Assets:Cash
        account Expenses:Food

        2026-03-01 Bakery
            Expenses:Food  4.20
            Assets:Cash
    """)
    expected = Journal(
        accounts=["Assets:Cash", "Expenses:Food"],
        transactions=[
            Transaction(
                line=4,
                date="2026-03-01",
                description="Bakery",
                postings=[posting("Expenses:Food", usd(420)), posting("Assets:Cash", usd(-420))],
            ),
        ],
    )
    assert parse_journal(text) == expected


def test_a_currency_line_sets_the_default_for_later_postings():
    text = block("""
        account Assets:Cash
        account Income:Gifts
        2026-01-01 Gift
            Assets:Cash  10.00
            Income:Gifts
        currency EUR
        2026-01-02 Another gift
            Assets:Cash  20.00
            Income:Gifts -20
        currency GBP
    """)
    journal = parse_journal(text)
    assert [t.postings for t in journal.transactions] == [
        [posting("Assets:Cash", usd(1000)), posting("Income:Gifts", usd(-1000))],
        [posting("Assets:Cash", eur(2000)), posting("Income:Gifts", eur(-2000))],
    ]


def test_amounts_can_name_their_currency():
    text = block("""
        currency EUR
        account Assets:Cash
        account Assets:Card
        account Expenses:Travel

        2026-02-01 Train
            Expenses:Travel   35.00 CHF
            Assets:Card      -35.00 CHF
            Expenses:Travel   12.00
            Assets:Cash      -12.00 EUR
        2026-02-02 Taxi
            Expenses:Travel   20.00 USD
            Assets:Cash
    """)
    journal = parse_journal(text)

    def chf(cents):
        return Money(cents=cents, currency="CHF")

    assert len(journal.transactions) == 2
    assert journal.transactions[0].postings == [
        posting("Expenses:Travel", chf(3500)),
        posting("Assets:Card", chf(-3500)),
        posting("Expenses:Travel", eur(1200)),
        posting("Assets:Cash", eur(-1200)),
    ]
    assert journal.transactions[1].postings == [
        posting("Expenses:Travel", usd(2000)),
        posting("Assets:Cash", usd(-2000)),
    ]


def test_unknown_currencies():
    header = "account Assets:Cash\naccount Income:Gifts\n"
    assert parse_error(f"{header}currency XYZ\n") == failure(3, "unknown_currency", currency="XYZ")
    assert parse_error(f"{header}currency eur\n") == failure(3, "unknown_currency", currency="eur")
    posted = parse_error(f"{header}2026-01-01 Gift\n  Assets:Cash 5.00 JPY\n  Income:Gifts\n")
    assert posted == failure(4, "unknown_currency", currency="JPY")


def test_malformed_currency_lines_and_postings():
    header = "account Assets:Cash\naccount Income:Gifts\n"
    assert parse_error(f"{header}currency\n") == failure(3, "unexpected", text="currency")
    assert parse_error(f"{header}currency EUR USD\n") == failure(3, "unexpected", text="currency EUR USD")
    gift = f"{header}2026-01-01 Gift\n"
    four = parse_error(f"{gift}  Assets:Cash   5.00 EUR now\n  Income:Gifts\n")
    assert four == failure(4, "unexpected", text="Assets:Cash   5.00 EUR now")
    code_only = parse_error(f"{gift}  Assets:Cash EUR\n  Income:Gifts\n")
    assert code_only == failure(4, "bad_amount", text="EUR")
    bad_account = parse_error(f"{gift}  assets:cash 5.00 XYZ\n  Income:Gifts\n")
    assert bad_account == failure(4, "bad_account", text="assets:cash")
    bad_amount = parse_error(f"{gift}  Assets:Cash 5.0.0 XYZ\n  Income:Gifts\n")
    assert bad_amount == failure(4, "bad_amount", text="5.0.0")


def test_a_currency_line_ends_the_transaction_before_it():
    text = "account Assets:Cash\naccount Income:Gifts\n2026-01-01 Gift\n  Assets:Cash 5.00\ncurrency EUR\n  Income:Gifts\n"
    assert parse_error(text) == failure(3, "too_few_postings")


def test_unbalanced_transactions_name_the_currency():
    header = "account Assets:Cash\naccount Income:Gifts\n\n"
    usd_text = f"{header}2026-01-01 Gift\n    Assets:Cash   10.00\n    Income:Gifts  -9.00\n"
    assert parse_error(usd_text) == failure(4, "unbalanced", cents=100, currency="USD")
    mixed = f"{header}2026-01-01 Gift\n  Assets:Cash 10.00 EUR\n  Income:Gifts -10.00\n"
    assert parse_error(mixed) == failure(4, "unbalanced", cents=1000, currency="EUR")
    elided = f"{header}2026-01-01 Gift\n  Assets:Cash 10.00 EUR\n  Assets:Cash 3 USD\n  Income:Gifts\n"
    assert parse_error(elided) == failure(4, "mixed_elision")


def test_complete_balances_each_currency():
    balanced = [
        draft("Assets:Cash", usd(500)),
        draft("Assets:Bank", eur(300)),
        draft("Equity:Opening", usd(-500)),
        draft("Equity:Opening", eur(-300)),
    ]
    assert complete(balanced) == [
        posting("Assets:Cash", usd(500)),
        posting("Assets:Bank", eur(300)),
        posting("Equity:Opening", usd(-500)),
        posting("Equity:Opening", eur(-300)),
    ]
    both_off = [
        draft("Assets:Cash", usd(500)),
        draft("Assets:Bank", eur(300)),
        draft("Equity:Opening", usd(-400)),
        draft("Equity:Opening", eur(-200)),
    ]
    assert complete_error(both_off) == problem("unbalanced", cents=100, currency="USD")
    assert complete_error(list(reversed(both_off))) == problem("unbalanced", cents=100, currency="EUR")
    euro_off = [
        draft("Assets:Cash", usd(500)),
        draft("Assets:Bank", eur(300)),
        draft("Equity:Opening", usd(-500)),
        draft("Equity:Opening", eur(-350)),
    ]
    assert complete_error(euro_off) == problem("unbalanced", cents=-50, currency="EUR")


def test_complete_infers_an_omitted_amount_in_one_currency():
    one = [
        draft("Expenses:Food", eur(1250)),
        draft("Expenses:Food", eur(250)),
        draft("Assets:Cash", None),
    ]
    assert complete(one) == [
        posting("Expenses:Food", eur(1250)),
        posting("Expenses:Food", eur(250)),
        posting("Assets:Cash", eur(-1500)),
    ]
    first = [draft("Assets:Cash", None), draft("Income:Gifts", usd(0))]
    assert complete(first) == [posting("Assets:Cash", usd(0)), posting("Income:Gifts", usd(0))]
    two_currencies = [
        draft("Assets:Cash", usd(100)),
        draft("Assets:Bank", eur(100)),
        draft("Income:Gifts", None),
    ]
    assert complete_error(two_currencies) == problem("mixed_elision")
    balanced_but_mixed = [
        draft("Assets:Cash", usd(100)),
        draft("Assets:Bank", usd(-100)),
        draft("Assets:Bank", eur(0)),
        draft("Income:Gifts", None),
    ]
    assert complete_error(balanced_but_mixed) == problem("mixed_elision")
    assert complete_error([draft("Assets:Cash", usd(1))]) == problem("too_few_postings")
    two_missing = [
        draft("Assets:Cash", None),
        draft("Assets:Bank", None),
        draft("Income:Gifts", usd(5)),
    ]
    assert complete_error(two_missing) == problem("two_elided")


def test_existing_journal_errors():
    accounts = "account Assets:Cash\naccount Income:Gifts\n"
    gift = "2026-01-02 Gift\n  Assets:Cash 5\n  Income:Gifts\n"
    assert parse_error(f"{accounts}2026-02-30 Rent\n") == failure(3, "bad_date", text="2026-02-30")
    assert parse_error("account assets:cash\n") == failure(1, "bad_account", text="assets:cash")
    assert parse_error(f"{accounts}account Assets:Cash\n") == failure(3, "duplicate", text="Assets:Cash")
    assert parse_error(f"{accounts}include other.journal\n") == failure(3, "unexpected", text="include other.journal")
    undeclared = f"{accounts}2026-01-02 Gift\n  Assets:Wallet 5\n  Income:Gifts\n"
    assert parse_error(undeclared) == failure(4, "unknown_account", text="Assets:Wallet")
    assert parse_error(f"{accounts}  Assets:Cash 5\n") == failure(3, "orphan")
    orphan = f"{accounts}{gift}\n  Income:Gifts 1\n"
    assert parse_error(orphan) == failure(7, "orphan")
    lonely = f"{accounts}2026-01-02 Gift\n  Assets:Cash 5\n"
    assert parse_error(lonely) == failure(3, "too_few_postings")
    two = f"{accounts}2026-01-02 Gift\n  Assets:Cash\n  Income:Gifts\n"
    assert parse_error(two) == failure(3, "two_elided")
    order = f"{accounts}{gift}2026-01-01 Late\n  Assets:Cash 1\n  Income:Gifts\n"
    assert parse_error(order) == failure(6, "out_of_order", text="2026-01-01")
    amount = f"{accounts}2026-01-02 Gift\n  Assets:Cash 12.345\n  Income:Gifts\n"
    assert parse_error(amount) == failure(4, "bad_amount", text="12.345")


def test_explain():
    cases = [
        (Problem("bad_date", text="2026-13-01"), "line 7: invalid date `2026-13-01`"),
        (Problem("bad_amount", text="1.234"), "line 7: invalid amount `1.234`"),
        (Problem("bad_account", text="cash"), "line 7: invalid account name `cash`"),
        (Problem("unknown_account", text="Assets:X"), "line 7: unknown account `Assets:X`"),
        (Problem("duplicate", text="Assets:X"), "line 7: account `Assets:X` is declared twice"),
        (Problem("unexpected", text="foo bar"), "line 7: unexpected line `foo bar`"),
        (Problem("orphan"), "line 7: posting outside a transaction"),
        (Problem("too_few_postings"), "line 7: a transaction needs at least two postings"),
        (Problem("two_elided"), "line 7: only one posting may omit its amount"),
        (Problem("unbalanced", cents=-123456, currency="EUR"), "line 7: transaction is off by -1,234.56 EUR"),
        (Problem("out_of_order", text="2026-01-01"), "line 7: date 2026-01-01 is earlier than the previous transaction"),
        (Problem("unknown_currency", currency="XYZ"), "line 7: unknown currency `XYZ`"),
        (Problem("mixed_elision"), "line 7: can't infer an amount from more than one currency"),
    ]
    for p, message in cases:
        assert explain(JournalError(7, p)) == message


def test_balances_by_currency():
    expected = {
        "Assets:Bank:Checking": {"EUR": 550000},
        "Assets:Bank:Savings": {},
        "Assets:Cash": {"EUR": 7750, "USD": 6160},
        "Equity:Opening": {"EUR": -262000, "USD": -8000},
        "Expenses:Food": {"EUR": 4250, "USD": 1840},
        "Expenses:Travel:Airfare": {"USD": 31000},
        "Income:Salary": {"EUR": -300000},
        "Liabilities:Card": {"USD": -31000},
    }
    assert balances(sample_journal()) == expected
    zero = balances(zero_sums())
    assert zero["Assets:Cash"] == {"USD": 5000, "GBP": 0}
    assert zero["Assets:Bank"] == {"GBP": 90000, "USD": -5000}


def test_rollup_by_currency():
    given = {
        "Assets:Bank:Checking": {"EUR": 500},
        "Assets:Cash": {"EUR": -100, "USD": 300},
        "Expenses:Food": {},
    }
    expected = {
        "Assets": {"EUR": 400, "USD": 300},
        "Assets:Bank": {"EUR": 500},
        "Assets:Bank:Checking": {"EUR": 500},
        "Assets:Cash": {"EUR": -100, "USD": 300},
        "Expenses": {},
        "Expenses:Food": {},
    }
    assert rollup(given) == expected


def test_the_balance_report_has_a_row_per_currency():
    expected = block("""
        Assets                            5,577.50 EUR
                                             61.60 USD
          Bank                            5,500.00 EUR
            Checking                      5,500.00 EUR
          Cash                               77.50 EUR
                                             61.60 USD
        Equity                           -2,620.00 EUR
                                            -80.00 USD
          Opening                        -2,620.00 EUR
                                            -80.00 USD
        Expenses                             42.50 EUR
                                            328.40 USD
          Food                               42.50 EUR
                                             18.40 USD
          Travel                            310.00 USD
            Airfare                         310.00 USD
        Income                           -3,000.00 EUR
          Salary                         -3,000.00 EUR
        Liabilities                        -310.00 USD
          Card                             -310.00 USD
        ------------------------------------------
        Total                                 0.00 EUR
                                              0.00 USD
    """)
    assert balance_report(sample_journal(), "") == expected


def test_the_balance_report_for_one_account():
    expenses = block("""
        Expenses                             42.50 EUR
                                            328.40 USD
          Food                               42.50 EUR
                                             18.40 USD
          Travel                            310.00 USD
            Airfare                         310.00 USD
        ------------------------------------------
        Total                                42.50 EUR
                                            328.40 USD
    """)
    assert balance_report(sample_journal(), "Expenses") == expenses
    checking = "\n".join([
        "    Checking                      5,500.00 EUR",
        "------------------------------------------",
        "Total                             5,500.00 EUR",
    ])
    assert balance_report(sample_journal(), "Assets:Bank:Checking") == checking
    assert balance_report(sample_journal(), "Assets:Bank:Savings") == "no postings"


def test_balance_totals_keep_currencies_that_sum_to_zero():
    assets = block("""
        Assets                              900.00 GBP
          Bank                              900.00 GBP
                                            -50.00 USD
          Cash                               50.00 USD
        ------------------------------------------
        Total                               900.00 GBP
                                              0.00 USD
    """)
    assert balance_report(zero_sums(), "Assets") == assets
    cash = "\n".join([
        "  Cash                               50.00 USD",
        "------------------------------------------",
        "Total                                 0.00 GBP",
        "                                     50.00 USD",
    ])
    assert balance_report(zero_sums(), "Assets:Cash") == cash


def test_a_single_currency_journal_reports_in_usd():
    text = block("""
        account Assets:Checking
        account Expenses:Rent
        account Income:Salary

        2026-05-01 Salary
            Assets:Checking  4000
            Income:Salary
        2026-05-02 Rent
            Expenses:Rent    1500
            Assets:Checking
    """)
    journal = parse_journal(text)
    balance = block("""
        Assets                            2,500.00 USD
          Checking                        2,500.00 USD
        Expenses                          1,500.00 USD
          Rent                            1,500.00 USD
        Income                           -4,000.00 USD
          Salary                         -4,000.00 USD
        ------------------------------------------
        Total                                 0.00 USD
    """)
    assert balance_report(journal, "") == balance
    register = block("""
        2026-05-01  Salary                Assets:Checking         4,000.00 USD    4,000.00 USD
        2026-05-02  Rent                  Assets:Checking        -1,500.00 USD    2,500.00 USD
    """)
    assert register_report(journal, "Assets") == register


def test_the_register_keeps_a_running_balance_per_currency():
    cash = block("""
        2026-01-01  Opening balances      Assets:Cash               120.00 EUR      120.00 EUR
        2026-01-01  Opening balances      Assets:Cash                80.00 USD       80.00 USD
        2026-01-05  Market                Assets:Cash               -42.50 EUR       77.50 EUR
        2026-01-22  Lunch in Boston       Assets:Cash               -18.40 USD       61.60 USD
    """)
    assert register_report(sample_journal(), "Assets:Cash") == cash
    expenses = block("""
        2026-01-05  Market                Expenses:Food              42.50 EUR       42.50 EUR
        2026-01-20  Flight to Boston a..  Expenses:Travel:Ai..      310.00 USD      310.00 USD
        2026-01-22  Lunch in Boston       Expenses:Food              18.40 USD      328.40 USD
    """)
    assert register_report(sample_journal(), "Expenses") == expenses
    assert register_report(sample_journal(), "Assets:Bank:Savings") == "no postings"


def test_run():
    usage = "usage: ledger balance [ACCOUNT] | register ACCOUNT | stats"
    assert run(["stats"], sample()) == "5 transactions, 13 postings, 8 accounts\nfrom 2026-01-01 to 2026-01-31"
    assert run(["stats"], "") == "0 transactions, 0 postings, 0 accounts"
    for args in [[], ["balance", "Assets", "Income"], ["register"], ["Balance"], ["stats", "all"]]:
        assert run_error(args, sample()) == usage
    assert run(["balance", "Assets:Bank:Savings"], sample()) == "no postings"
    assert run_error(["register", "Assets:Wallet"], sample()) == "unknown account `Assets:Wallet`"
    assert run(["balance", "Liabilities"], sample()) == (
        "Liabilities                        -310.00 USD\n  Card                             -310.00 USD\n"
        "------------------------------------------\nTotal                              -310.00 USD")
    bad = sample().replace("  42.50", "  42.50 XYZ")
    assert run_error(["stats"], bad) == "line 20: unknown currency `XYZ`"
    off = sample().replace("  18.40 USD", "  18.40 USD\n    Assets:Cash 1.00 EUR")
    assert run_error(["stats"], off) == "line 27: can't infer an amount from more than one currency"


def test_two_currency_transactions_balance_per_currency():
    rng = random.Random(11)
    cases = [(1, 1), (999999, 999999), (1, 999999), (999999, 1)]
    cases += [(rng.randrange(1, 1000000), rng.randrange(1, 1000000)) for _ in range(96)]
    for a, b in cases:
        balanced = [
            draft("Assets:Cash", usd(a)),
            draft("Assets:Bank", eur(b)),
            draft("Equity:Opening", usd(-a)),
            draft("Equity:Opening", eur(-b)),
        ]
        complete(balanced)
        off = [
            draft("Assets:Cash", usd(a)),
            draft("Assets:Bank", eur(b)),
            draft("Equity:Opening", usd(-a)),
            draft("Equity:Opening", eur(1 - b)),
        ]
        assert complete_error(off) == problem("unbalanced", cents=1, currency="EUR")
        mixed = [draft("Assets:Cash", usd(a)), draft("Assets:Bank", eur(b)), draft("Equity:Opening", None)]
        assert complete_error(mixed) == problem("mixed_elision")
        euros = [draft("Assets:Cash", eur(a)), draft("Assets:Bank", eur(b)), draft("Equity:Opening", None)]
        assert complete(euros)[2] == posting("Equity:Opening", eur(-a - b))
