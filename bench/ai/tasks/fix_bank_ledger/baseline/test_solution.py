import random

from accounts import apply, apply_all
from ledger import Deposit, Interest, LedgerError, Transfer, Withdraw, describe, interest_cents
from report import StatementLine, Summary, statement, summarize

START = {"alice": 10000, "bob": 0}


def error_of(fn, *args):
    try:
        value = fn(*args)
    except LedgerError as e:
        return (e.kind, e.account, e.cents, e.basis_points, e.balance_cents, e.needed_cents)
    raise AssertionError(f"{fn.__name__}{args!r} returned {value!r} instead of raising")


def unknown(account):
    return ("unknown_account", account, None, None, None, None)


def overdraft(account, balance, needed):
    return ("overdraft", account, None, None, balance, needed)


def test_deposits_and_withdrawals():
    assert apply(START, Deposit(account="bob", cents=500)) == {"alice": 10000, "bob": 500}
    assert apply(START, Withdraw(account="alice", cents=2500)) == {"alice": 7500, "bob": 0}
    assert apply(START, Withdraw(account="alice", cents=10000)) == {"alice": 0, "bob": 0}
    assert error_of(apply, START, Withdraw(account="alice", cents=10001)) == overdraft("alice", 10000, 10001)
    assert error_of(apply, START, Withdraw(account="bob", cents=1)) == overdraft("bob", 0, 1)


def test_amounts_must_be_positive():
    assert error_of(apply, START, Deposit(account="bob", cents=0)) == ("invalid_amount", None, 0, None, None, None)
    assert error_of(apply, START, Withdraw(account="alice", cents=-5)) == ("invalid_amount", None, -5, None, None, None)
    assert error_of(apply, START, Transfer(source="alice", target="bob", cents=0)) == (
        "invalid_amount", None, 0, None, None, None)


def test_unknown_accounts():
    assert error_of(apply, START, Deposit(account="carol", cents=100)) == unknown("carol")
    assert error_of(apply, START, Transfer(source="carol", target="alice", cents=100)) == unknown("carol")
    assert error_of(apply, START, Transfer(source="alice", target="carol", cents=100)) == unknown("carol")
    assert error_of(apply, START, Interest(account="dave", basis_points=100)) == unknown("dave")


def test_a_transfer_moves_money_from_source_to_target():
    assert apply(START, Transfer(source="alice", target="bob", cents=2500)) == {"alice": 7500, "bob": 2500}
    assert apply(START, Transfer(source="alice", target="bob", cents=10000)) == {"alice": 0, "bob": 10000}
    assert error_of(apply, START, Transfer(source="bob", target="alice", cents=1)) == overdraft("bob", 0, 1)


def test_interest_rounds_half_up():
    assert interest_cents(balance_cents=1999, basis_points=125) == 25
    assert interest_cents(balance_cents=10000, basis_points=150) == 150
    assert interest_cents(balance_cents=0, basis_points=500) == 0
    assert interest_cents(balance_cents=1, basis_points=5000) == 1
    assert interest_cents(balance_cents=199, basis_points=25) == 0
    assert interest_cents(balance_cents=200, basis_points=25) == 1
    assert interest_cents(balance_cents=3, basis_points=1666) == 0


def test_interest_transactions():
    assert apply({"alice": 1999}, Interest(account="alice", basis_points=125)) == {"alice": 2024}
    assert apply({"alice": 1999}, Interest(account="alice", basis_points=0)) == {"alice": 1999}
    assert error_of(apply, {"alice": 1999}, Interest(account="alice", basis_points=-1)) == (
        "invalid_rate", None, None, -1, None, None)


def test_apply_all_stops_at_the_first_failure():
    txs = [Deposit(account="bob", cents=300), Transfer(source="bob", target="alice", cents=300)]
    assert apply_all(START, txs) == {"alice": 10300, "bob": 0}
    bad = [Deposit(account="bob", cents=300), Withdraw(account="bob", cents=400), Deposit(account="carol", cents=1)]
    assert error_of(apply_all, START, bad) == overdraft("bob", 300, 400)
    assert apply_all(START, []) == START


def test_describe():
    assert describe(Deposit(account="bob", cents=500)) == "deposit 500 to bob"
    assert describe(Withdraw(account="alice", cents=200)) == "withdraw 200 from alice"
    assert describe(Transfer(source="alice", target="bob", cents=75)) == "transfer 75 from alice to bob"
    assert describe(Interest(account="alice", basis_points=125)) == "interest 125bp on alice"


def test_statement_lists_the_accounts_transactions():
    txs = [
        Deposit(account="alice", cents=500),
        Deposit(account="bob", cents=900),
        Transfer(source="alice", target="bob", cents=200),
        Transfer(source="bob", target="alice", cents=1000),
        Interest(account="alice", basis_points=100),
    ]
    assert statement(START, "alice", txs) == [
        StatementLine(description="deposit 500 to alice", change_cents=500, balance_cents=10500),
        StatementLine(description="transfer 200 from alice to bob", change_cents=-200, balance_cents=10300),
        StatementLine(description="transfer 1000 from bob to alice", change_cents=1000, balance_cents=11300),
        StatementLine(description="interest 100bp on alice", change_cents=113, balance_cents=11413),
    ]
    assert error_of(statement, START, "zoe", txs) == unknown("zoe")


def test_summary_adds_up_every_line():
    lines = [
        StatementLine(description="deposit 500 to alice", change_cents=500, balance_cents=10500),
        StatementLine(description="withdraw 200 from alice", change_cents=-200, balance_cents=10300),
        StatementLine(description="deposit 1000 to alice", change_cents=1000, balance_cents=11300),
    ]
    assert summarize(opening_cents=10000, lines=lines) == Summary(credits_cents=1500, debits_cents=200,
                                                                 closing_cents=11300)
    assert summarize(opening_cents=42, lines=[]) == Summary(credits_cents=0, debits_cents=0, closing_cents=42)


def test_transfers_conserve_money():
    rng = random.Random(4)
    cases = [(0, 0, 1), (100000, 0, 100000), (5, 7, 6)]
    cases += [(rng.randrange(100000), rng.randrange(100000), rng.randrange(1, 100000)) for _ in range(97)]
    for a, b, x in cases:
        try:
            after = apply({"a": a, "b": b}, Transfer(source="a", target="b", cents=x))
        except LedgerError as e:
            assert x > a
            assert (e.kind, e.account, e.balance_cents, e.needed_cents) == ("overdraft", "a", a, x)
            continue
        assert x <= a
        assert after == {"a": a - x, "b": b + x}


def test_a_statement_adds_up():
    rng = random.Random(5)
    lists = [[], [3], [10000, 1]] + [[rng.randrange(-10**9, 10**9) for _ in range(rng.randrange(0, 40))]
                                     for _ in range(97)]
    opening = 1_000_000_000
    for amounts in lists:
        txs = []
        for i, x in enumerate(amounts):
            cents = (x % 10000 + 10000) % 10000 + 1
            txs.append(Deposit(account="acct", cents=cents) if i % 2 == 0 else Withdraw(account="acct", cents=cents))
        lines = statement({"acct": opening}, "acct", txs)
        summary = summarize(opening_cents=opening, lines=lines)
        closing = lines[-1].balance_cents if lines else opening
        assert summary.closing_cents == closing
        assert summary.credits_cents == sum(l.change_cents for l in lines if l.change_cents > 0)
        assert summary.credits_cents - summary.debits_cents == closing - opening
