import random

from display import label, mask
from fees import fee_cents
from methods import BankTransfer, Card, Wallet, decode_method, encode_method, method_name, validate
from receipt import Charge, dollars, receipt, receipt_line

CARD = Card(last4="4242", network="visa")
BANK = BankTransfer(iban="DE89370400440532013000")
PAYPAL = Wallet(provider="paypal", account="jane@example.com")
VENMO = Wallet(provider="venmo", account="+15551234567")


def decode_error(text):
    try:
        value = decode_method(text)
    except ValueError as e:
        return str(e)
    raise AssertionError(f"decode_method({text!r}) returned {value!r} instead of raising")


def validate_error(method):
    try:
        validate(method)
    except ValueError as e:
        return str(e)
    raise AssertionError(f"validate({method!r}) did not raise")


def wallet_json(provider, account):
    return '{"method": "wallet", "provider": "%s", "account": "%s"}' % (provider, account)


def test_existing_methods_unchanged():
    assert fee_cents(CARD, 1234) == 66
    assert fee_cents(Card(last4="0005", network="amex"), 10000) == 380
    assert fee_cents(BANK, 1000) == 8
    assert fee_cents(BANK, 250000) == 500
    assert label(CARD) == "VISA ****4242"
    assert label(BANK) == "bank DE89**************3000"
    assert method_name(CARD) == "card"
    assert method_name(BANK) == "bank_transfer"
    assert decode_method('{"method": "card", "last4": "4242", "network": "visa"}') == CARD
    assert decode_error('{"method": "card", "last4": "42", "network": "visa"}') == "card last4 must be 4 digits"
    assert decode_error('{"method": "bank_transfer", "iban": "de89"}') == "invalid IBAN"
    assert mask("abcdefgh", 2, 1) == "ab*****h"
    assert dollars(5) == "0.05"


def test_wallet_name_and_decode():
    assert method_name(PAYPAL) == "wallet"
    assert decode_method(wallet_json("paypal", "jane@example.com")) == PAYPAL
    assert decode_method('{"account":"+15551234567","provider":"venmo","method":"wallet"}') == VENMO


def test_wallet_validation():
    validate(PAYPAL)
    validate(VENMO)
    assert validate_error(Wallet(provider="PayPal", account="jane@example.com")) == "invalid wallet provider `PayPal`"
    assert validate_error(Wallet(provider="pay pal", account="jane@example.com")) == "invalid wallet provider `pay pal`"
    assert validate_error(Wallet(provider="", account="jane@example.com")) == "invalid wallet provider ``"
    assert validate_error(Wallet(provider="paypal2", account="x")) == "invalid wallet provider `paypal2`"
    assert validate_error(Wallet(provider="paypal", account="")) == "invalid wallet account"
    assert validate_error(Wallet(provider="paypal", account="jane doe")) == "invalid wallet account"
    assert validate_error(Wallet(provider="paypal", account="jane\t1")) == "invalid wallet account"
    assert validate_error(Wallet(provider="Bad", account="")) == "invalid wallet provider `Bad`"


def test_wallet_decode_errors():
    assert decode_error(wallet_json("PayPal", "jane@example.com")) == "invalid wallet provider `PayPal`"
    assert decode_error(wallet_json("paypal", "jane doe")) == "invalid wallet account"
    assert decode_error('{"method": "wallet", "provider": "paypal"}').startswith("invalid JSON: ")
    assert decode_error('{"method": "wallet", "provider": "paypal", "account": 7}').startswith("invalid JSON: ")
    assert decode_error('{"method": "crypto", "account": "x"}').startswith("invalid JSON: ")


def test_wallet_round_trip():
    text = encode_method(PAYPAL)
    assert '"method":"wallet"' in text
    assert '"provider":"paypal"' in text
    assert '"account":"jane@example.com"' in text
    assert decode_method(text) == PAYPAL
    for method in [CARD, BANK, VENMO]:
        assert decode_method(encode_method(method)) == method


def test_wallet_fees():
    expected = {0: 10, 100: 10, 666: 10, 700: 11, 1000: 15, 1100: 17, 1234: 19, 99999: 1500}
    for amount, fee in expected.items():
        assert fee_cents(PAYPAL, amount) == fee, amount


def test_wallet_fee_property():
    rng = random.Random(7)
    for _ in range(500):
        amount = rng.randrange(0, 10_000_000)
        fee = fee_cents(VENMO, amount)
        assert fee >= 10
        if fee > 10:
            # fee is amount * 1.5% rounded half up: fee - 0.5 <= amount * 0.015 < fee + 0.5
            assert 2 * fee * 10000 - 10000 <= 2 * amount * 150 < 2 * fee * 10000 + 10000, amount
        else:
            assert amount * 150 < 105000, amount


def test_wallet_labels():
    assert label(PAYPAL) == "paypal wallet j***@example.com"
    assert label(VENMO) == "venmo wallet ********4567"
    assert label(Wallet(provider="cash", account="abc")) == "cash wallet ***"
    assert label(Wallet(provider="cash", account="12345")) == "cash wallet *2345"
    assert label(Wallet(provider="x", account="@handle")) == "x wallet ***ndle"
    assert label(Wallet(provider="x", account="a@b.c")) == "x wallet *@b.c"
    assert label(Wallet(provider="x", account="ab@cd@ef")) == "x wallet a*@cd@ef"


def test_receipt_with_wallets():
    assert receipt_line(Charge(amount_cents=1000, paid_with=PAYPAL)) == "paypal wallet j***@example.com: 10.00 + fee 0.15 = 10.15"
    charges = [
        Charge(amount_cents=1234, paid_with=CARD),
        Charge(amount_cents=250000, paid_with=BANK),
        Charge(amount_cents=1000, paid_with=PAYPAL),
        Charge(amount_cents=500, paid_with=VENMO),
    ]
    assert receipt(charges) == "\n".join([
        "VISA ****4242: 12.34 + fee 0.66 = 13.00",
        "bank DE89**************3000: 2500.00 + fee 5.00 = 2505.00",
        "paypal wallet j***@example.com: 10.00 + fee 0.15 = 10.15",
        "venmo wallet ********4567: 5.00 + fee 0.10 = 5.10",
        "total fees: 5.91",
    ])
